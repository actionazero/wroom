//! Persistent Slack Socket Mode and Discord Gateway listeners, running inside the isolated
//! connector worker (where connector tokens live). Events are queued and drained by the main
//! process through the `gateway_poll` worker RPC, which starts the agent runs.
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

fn events() -> &'static Mutex<Vec<Value>> {
    static EVENTS: OnceLock<Mutex<Vec<Value>>> = OnceLock::new();
    EVENTS.get_or_init(|| Mutex::new(Vec::new()))
}

fn started() -> &'static Mutex<HashSet<String>> {
    static STARTED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    STARTED.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn drain_events() -> Vec<Value> {
    events()
        .lock()
        .map(|mut q| q.drain(..).collect())
        .unwrap_or_default()
}

fn push_event(ev: Value) {
    if let Ok(mut q) = events().lock() {
        if q.len() < 500 {
            q.push(ev);
        }
    }
}

fn spawn_once(key: &str, fut: impl std::future::Future<Output = ()> + Send + 'static) {
    let mut guard = started().lock().unwrap_or_else(|e| e.into_inner());
    if !guard.insert(key.to_string()) {
        return;
    }
    tokio::spawn(fut);
}

/// Extracts a Slack message event from a Socket Mode payload.
pub fn parse_slack_socket_event(payload: &Value, connector_id: &str) -> Option<Value> {
    if payload.get("type").and_then(|v| v.as_str()) != Some("events_api") {
        return None;
    }
    let event = &payload["event"];
    if event.get("type").and_then(|v| v.as_str()) != Some("message")
        || event.get("bot_id").is_some()
        || event.get("subtype").and_then(|v| v.as_str()) == Some("bot_message")
    {
        return None;
    }
    let text = event
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if text.is_empty() {
        return None;
    }
    Some(json!({
        "prompt": text,
        "source": "slack",
        "replyTo": {
            "kind": "slack",
            "connectorId": connector_id,
            "channel": event.get("channel").cloned().unwrap_or(Value::Null),
            "user": event.get("user").cloned().unwrap_or(Value::Null)
        }
    }))
}

/// Extracts a Discord MESSAGE_CREATE event (ignoring bots and self).
pub fn parse_discord_message(d: &Value, connector_id: &str, self_id: &str) -> Option<Value> {
    let author = &d["author"];
    if author.get("bot").and_then(|v| v.as_bool()) == Some(true) {
        return None;
    }
    let author_id = author.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if !self_id.is_empty() && author_id == self_id {
        return None;
    }
    let text = d
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if text.is_empty() {
        return None;
    }
    Some(json!({
        "prompt": text,
        "source": "discord",
        "replyTo": {
            "kind": "discord",
            "connectorId": connector_id,
            "channelId": d.get("channel_id").cloned().unwrap_or(Value::Null),
            "user": author.get("username").cloned().unwrap_or(Value::Null)
        }
    }))
}

async fn slack_socket_loop(data_dir: PathBuf, connector_id: String, app_token: String) {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
    loop {
        // Stop if the connector disappeared or its token changed.
        let store = crate::agent_db::AgentStore::new(&data_dir);
        let exists = store
            .connector_get(&connector_id)
            .map(|c| c.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false))
            .unwrap_or(false);
        let current =
            crate::secrets::get_secret(&crate::connectors::secret_id(&connector_id, "appToken"));
        if !exists || current.as_deref() != Some(app_token.as_str()) {
            if let Ok(mut g) = started().lock() {
                g.remove(&format!("slack:{connector_id}"));
            }
            return;
        }
        let open = match client
            .post("https://slack.com/api/apps.connections.open")
            .bearer_auth(&app_token)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .send()
            .await
        {
            Ok(r) => r.json::<Value>().await.unwrap_or(Value::Null),
            Err(_) => Value::Null,
        };
        let url = open.get("url").and_then(|v| v.as_str()).unwrap_or("");
        if !open.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) || url.is_empty() {
            tokio::time::sleep(Duration::from_secs(15)).await;
            continue;
        }
        if let Ok((ws, _)) = tokio_tungstenite::connect_async(url).await {
            let (mut write, mut read) = ws.split();
            while let Some(Ok(msg)) = read.next().await {
                let text = match msg {
                    Message::Text(t) => t.to_string(),
                    Message::Binary(b) => String::from_utf8_lossy(&b).to_string(),
                    Message::Close(_) => break,
                    _ => continue,
                };
                let Ok(v) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                if let Some(id) = v.get("envelope_id").and_then(|x| x.as_str()) {
                    let ack = json!({"envelope_id": id}).to_string();
                    let _ = write.send(Message::Text(ack.into())).await;
                }
                let payload = v.get("payload").cloned().unwrap_or(Value::Null);
                if let Some(ev) = parse_slack_socket_event(&payload, &connector_id) {
                    push_event(ev);
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

async fn discord_gateway_loop(data_dir: PathBuf, connector_id: String, bot_token: String) {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    loop {
        let store = crate::agent_db::AgentStore::new(&data_dir);
        let exists = store
            .connector_get(&connector_id)
            .map(|c| c.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false))
            .unwrap_or(false);
        let current =
            crate::secrets::get_secret(&crate::connectors::secret_id(&connector_id, "botToken"));
        if !exists || current.as_deref() != Some(bot_token.as_str()) {
            if let Ok(mut g) = started().lock() {
                g.remove(&format!("discord:{connector_id}"));
            }
            return;
        }
        let Ok((ws, _)) =
            tokio_tungstenite::connect_async("wss://gateway.discord.gg/?v=10&encoding=json").await
        else {
            tokio::time::sleep(Duration::from_secs(10)).await;
            continue;
        };
        let (mut write, mut read) = ws.split();
        let mut heartbeat = tokio::time::interval(Duration::from_secs(30));
        heartbeat.tick().await;
        let mut self_id = String::new();
        let mut seq: Option<u64> = None;
        let mut identified = false;
        loop {
            tokio::select! {
                _ = heartbeat.tick() => {
                    if identified {
                        let payload = json!({"op": 1, "d": seq});
                        if write.send(Message::Text(payload.to_string().into())).await.is_err() { break; }
                    }
                }
                msg = read.next() => {
                    let Some(Ok(msg)) = msg else { break };
                    let text = match msg {
                        Message::Text(t) => t.to_string(),
                        Message::Binary(b) => String::from_utf8_lossy(&b).to_string(),
                        Message::Close(_) => break,
                        _ => continue,
                    };
                    let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                    if let Some(s) = v.get("s").and_then(|x| x.as_u64()) { seq = Some(s); }
                    match v.get("op").and_then(|x| x.as_u64()).unwrap_or(99) {
                        10 => {
                            let interval_ms = v.pointer("/d/heartbeat_interval").and_then(|x| x.as_u64()).unwrap_or(30000);
                            heartbeat = tokio::time::interval(Duration::from_millis(interval_ms.max(5000)));
                            heartbeat.tick().await;
                            if !identified {
                                let identify = json!({
                                    "op": 2,
                                    "d": {
                                        "token": bot_token,
                                        "intents": 1 | 512 | 4096 | 32768,
                                        "properties": {"os": "linux", "browser": "wroom", "device": "wroom"}
                                    }
                                });
                                if write.send(Message::Text(identify.to_string().into())).await.is_err() { break; }
                                identified = true;
                            }
                        }
                        1 => {
                            let payload = json!({"op": 1, "d": seq});
                            if write.send(Message::Text(payload.to_string().into())).await.is_err() { break; }
                        }
                        0 => {
                            let t = v.get("t").and_then(|x| x.as_str()).unwrap_or("");
                            if t == "READY" {
                                self_id = v.pointer("/d/user/id").and_then(|x| x.as_str()).unwrap_or("").to_string();
                            } else if t == "MESSAGE_CREATE" {
                                if let Some(ev) = parse_discord_message(&v["d"], &connector_id, &self_id) {
                                    push_event(ev);
                                }
                            }
                        }
                        7 => break,
                        9 => break,
                        _ => {}
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// Discovers connectors with Socket Mode/Gateway tokens and starts their listeners (idempotent).
pub fn ensure_gateways(data_dir: &Path) {
    let store = crate::agent_db::AgentStore::new(data_dir);
    let rows = store.connectors_list(true).unwrap_or_default();
    for row in rows {
        let id = row["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() {
            continue;
        }
        match row["kind"].as_str().unwrap_or("") {
            "slack" => {
                if let Some(token) =
                    crate::secrets::get_secret(&crate::connectors::secret_id(&id, "appToken"))
                        .filter(|s| !s.is_empty())
                {
                    let dir = data_dir.to_path_buf();
                    let cid = id.clone();
                    spawn_once(&format!("slack:{id}"), async move {
                        slack_socket_loop(dir, cid, token).await;
                    });
                }
            }
            "discord" => {
                if let Some(token) =
                    crate::secrets::get_secret(&crate::connectors::secret_id(&id, "botToken"))
                        .filter(|s| !s.is_empty())
                {
                    let dir = data_dir.to_path_buf();
                    let cid = id.clone();
                    spawn_once(&format!("discord:{id}"), async move {
                        discord_gateway_loop(dir, cid, token).await;
                    });
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_slack_socket_payloads() {
        let v = json!({"type":"events_api","event":{"type":"message","text":"Bonjour Wroom","channel":"C1","user":"U1"}});
        let out = parse_slack_socket_event(&v, "con_1").unwrap();
        assert_eq!(out["prompt"], "Bonjour Wroom");
        assert_eq!(out["source"], "slack");
        assert_eq!(out["replyTo"]["channel"], "C1");
        let bot =
            json!({"type":"events_api","event":{"type":"message","text":"bot","bot_id":"B1"}});
        assert!(parse_slack_socket_event(&bot, "con_1").is_none());
    }

    #[test]
    fn parses_discord_message_events() {
        let d = json!({"content":"Salut Discord","channel_id":"123","author":{"id":"u1","username":"alice","bot":false}});
        let out = parse_discord_message(&d, "con_1", "bot_self").unwrap();
        assert_eq!(out["prompt"], "Salut Discord");
        assert_eq!(out["replyTo"]["channelId"], "123");
        let bot = json!({"content":"x","channel_id":"1","author":{"id":"b","bot":true}});
        assert!(parse_discord_message(&bot, "con_1", "bot_self").is_none());
        let own = json!({"content":"x","channel_id":"1","author":{"id":"bot_self","bot":false}});
        assert!(parse_discord_message(&own, "con_1", "bot_self").is_none());
    }
}
