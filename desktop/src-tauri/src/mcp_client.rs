//! Minimal MCP client (HTTP JSON-RPC and stdio) used by the agent to plug external tool servers.
use crate::agent_db::AgentStore;
use serde_json::{json, Value};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub fn headers_secret_id(id: &str) -> String {
    format!("mcp:{id}:headers")
}

pub fn env_secret_id(id: &str) -> String {
    format!("mcp:{id}:env")
}

fn is_sensitive_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    ["token", "key", "secret", "password", "passwd", "auth", "credential"].iter().any(|p| k.contains(p))
}

/// Splits env vars into non-sensitive (safe for SQLite) and sensitive (stored in the OS keyring).
pub fn split_env(env: &Value) -> (Value, Value) {
    let mut normal = serde_json::Map::new();
    let mut secret = serde_json::Map::new();
    if let Some(map) = env.as_object() {
        for (k, v) in map {
            if is_sensitive_key(k) {
                secret.insert(k.clone(), v.clone());
            } else {
                normal.insert(k.clone(), v.clone());
            }
        }
    }
    (Value::Object(normal), Value::Object(secret))
}

pub fn hydrate_env(server: &Value) -> Value {
    let mut merged = server.get("env").and_then(|e| e.as_object()).cloned().unwrap_or_default();
    let id = server.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if let Some(raw) = crate::secrets::get_secret(&env_secret_id(id)) {
        if let Ok(Value::Object(secret)) = serde_json::from_str::<Value>(&raw) {
            for (k, v) in secret {
                merged.insert(k, v);
            }
        }
    }
    Value::Object(merged)
}

pub fn save_env(id: &str, env: &Value, existing: Option<&Value>) -> Result<Value, String> {
    let has_input = env.as_object().map(|m| !m.is_empty()).unwrap_or(false);
    if !has_input {
        return Ok(existing.cloned().unwrap_or_else(|| json!({})));
    }
    let (normal, secret) = split_env(env);
    let mut merged_secret = crate::secrets::get_secret(&env_secret_id(id)).and_then(|raw| serde_json::from_str::<Value>(&raw).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    if let Some(map) = secret.as_object() {
        for (k, v) in map {
            merged_secret.insert(k.clone(), v.clone());
        }
    }
    if merged_secret.is_empty() {
        crate::secrets::delete_secret(&env_secret_id(id));
    } else {
        crate::secrets::set_secret(&env_secret_id(id), &Value::Object(merged_secret).to_string())?;
    }
    Ok(normal)
}

fn parse_headers(raw: Option<String>) -> serde_json::Map<String, Value> {
    raw.and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn client_with_headers(timeout_s: u64, headers: &serde_json::Map<String, Value>) -> reqwest::Client {
    let mut map = reqwest::header::HeaderMap::new();
    for (k, v) in headers {
        if let Some(s) = v.as_str() {
            if let (Ok(name), Ok(val)) = (reqwest::header::HeaderName::from_bytes(k.as_bytes()), reqwest::header::HeaderValue::from_str(s)) {
                map.insert(name, val);
            }
        }
    }
    reqwest::Client::builder().timeout(Duration::from_secs(timeout_s)).default_headers(map).build().unwrap_or_else(|_| reqwest::Client::new())
}

async fn parse_rpc_response(resp: reqwest::Response) -> Result<(Value, Option<String>), String> {
    let session = resp.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    let ct = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_lowercase();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if ct.contains("text/event-stream") {
        // Events are separated by blank lines; each event may span several `data:` lines.
        for block in text.replace("\r\n", "\n").split("\n\n").collect::<Vec<_>>().into_iter().rev() {
            let data_lines: Vec<&str> = block.lines().filter_map(|l| l.trim().strip_prefix("data:")).map(|s| s.trim()).collect();
            if data_lines.is_empty() {
                continue;
            }
            let joined = data_lines.join("\n");
            if let Ok(v) = serde_json::from_str::<Value>(&joined) {
                if v.get("result").is_some() || v.get("error").is_some() || v.get("id").is_some() {
                    return Ok((v, session));
                }
            }
        }
        return Err(format!("Réponse SSE MCP illisible : {}", crate::sandbox::truncate_chars(&text, 200)));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| format!("Réponse MCP invalide : {}", crate::sandbox::truncate_chars(&text, 200)))?;
    Ok((v, session))
}

async fn http_rpc(client: &reqwest::Client, url: &str, session: &mut Option<String>, body: Value) -> Result<Value, String> {
    let mut rb = client.post(url).header("Accept", "application/json, text/event-stream").json(&body);
    if let Some(s) = session.as_ref() {
        rb = rb.header("Mcp-Session-Id", s);
    }
    let resp = rb.send().await.map_err(|e| format!("MCP HTTP : {e}"))?;
    let status = resp.status();
    let (v, sess) = parse_rpc_response(resp).await?;
    if let Some(s) = sess {
        *session = Some(s);
    }
    if !status.is_success() {
        return Err(format!("MCP HTTP {} : {}", status.as_u16(), crate::sandbox::truncate_chars(&v.to_string(), 200)));
    }
    if let Some(err) = v.get("error") {
        return Err(format!("MCP erreur : {}", err.get("message").and_then(|m| m.as_str()).unwrap_or("inconnue")));
    }
    Ok(v.get("result").cloned().unwrap_or(Value::Null))
}

fn http_initialize_body() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "wroom", "version": env!("CARGO_PKG_VERSION")}}})
}

fn parse_content_result(result: &Value) -> Value {
    if let Some(content) = result.get("content").and_then(|c| c.as_array()) {
        let texts: Vec<String> = content.iter().filter_map(|c| c.get("text").and_then(|t| t.as_str()).map(|s| s.to_string())).collect();
        if !texts.is_empty() {
            return json!({"text": texts.join("\n"), "isError": result.get("isError").and_then(|b| b.as_bool()).unwrap_or(false)});
        }
    }
    result.clone()
}

pub async fn http_list_tools(url: &str, headers: &serde_json::Map<String, Value>) -> Result<Vec<(String, String, Value)>, String> {
    let client = client_with_headers(20, headers);
    let mut session = None;
    let _ = http_rpc(&client, url, &mut session, http_initialize_body()).await?;
    let _ = http_rpc(&client, url, &mut session, json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).await.ok();
    let res = http_rpc(&client, url, &mut session, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})).await?;
    let tools = res.get("tools").and_then(|t| t.as_array()).cloned().unwrap_or_default();
    Ok(tools
        .iter()
        .filter_map(|t| {
            let name = t.get("name").and_then(|n| n.as_str())?.to_string();
            let desc = t.get("description").and_then(|d| d.as_str()).unwrap_or("").to_string();
            let schema = t.get("inputSchema").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}}));
            Some((name, desc, schema))
        })
        .collect())
}

pub async fn http_call_tool(url: &str, headers: &serde_json::Map<String, Value>, tool: &str, arguments: &Value) -> Result<Value, String> {
    let client = client_with_headers(60, headers);
    let mut session = None;
    let _ = http_rpc(&client, url, &mut session, http_initialize_body()).await?;
    let _ = http_rpc(&client, url, &mut session, json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).await.ok();
    let res = http_rpc(&client, url, &mut session, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": arguments}})).await?;
    Ok(parse_content_result(&res))
}

async fn stdio_session(server: &Value, requests: Vec<Value>) -> Result<Vec<Value>, String> {
    let command = server.get("command").and_then(|c| c.as_str()).unwrap_or("");
    if command.trim().is_empty() {
        return Err("Commande MCP stdio manquante.".into());
    }
    let args: Vec<String> = server.get("args").and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
    let mut cmd = tokio::process::Command::new(command);
    cmd.args(&args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    if let Some(env) = hydrate_env(server).as_object().cloned() {
        for (k, v) in &env {
            if let Some(s) = v.as_str() {
                cmd.env(k, s);
            }
        }
    }
    let mut child = cmd.spawn().map_err(|e| format!("Lancement MCP stdio impossible : {e}"))?;
    let mut stdin = child.stdin.take().ok_or("stdin MCP indisponible")?;
    let stdout = child.stdout.take().ok_or("stdout MCP indisponible")?;
    let mut reader = BufReader::new(stdout).lines();
    let mut responses = Vec::new();
    for req in requests {
        let needs_response = req.get("id").is_some();
        let line = serde_json::to_string(&req).map_err(|e| e.to_string())?;
        stdin.write_all(line.as_bytes()).await.map_err(|e| e.to_string())?;
        stdin.write_all(b"\n").await.map_err(|e| e.to_string())?;
        let _ = stdin.flush().await;
        if !needs_response {
            continue;
        }
        let wanted_id = req.get("id").cloned().unwrap_or(Value::Null);
        let read = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                match reader.next_line().await {
                    Ok(Some(l)) => {
                        if let Ok(v) = serde_json::from_str::<Value>(&l) {
                            if v.get("id") == Some(&wanted_id) {
                                return Ok(v);
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(e) => return Err(format!("Lecture MCP stdio : {e}")),
                }
            }
            Err("Le serveur MCP stdio s'est arrêté sans répondre.".to_string())
        })
        .await
        .map_err(|_| "MCP stdio : délai dépassé.".to_string())??;
        if let Some(err) = read.get("error") {
            let _ = child.start_kill();
            return Err(format!("MCP erreur : {}", err.get("message").and_then(|m| m.as_str()).unwrap_or("inconnue")));
        }
        responses.push(read);
    }
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    Ok(responses)
}

pub async fn list_tools(server: &Value) -> Result<Vec<(String, String, Value)>, String> {
    match server.get("transport").and_then(|t| t.as_str()).unwrap_or("http") {
        "stdio" => {
            let reqs = vec![
                http_initialize_body(),
                json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
                json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
            ];
            let responses = stdio_session(server, reqs).await?;
            let res = responses.last().and_then(|r| r.get("result")).cloned().unwrap_or(Value::Null);
            Ok(extract_tool_list(&res))
        }
        _ => {
            let id = server.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let url = server.get("url").and_then(|v| v.as_str()).unwrap_or("");
            if url.trim().is_empty() {
                return Err("URL MCP manquante.".into());
            }
            let headers = parse_headers(crate::secrets::get_secret(&headers_secret_id(id)));
            http_list_tools(url, &headers).await
        }
    }
}

fn extract_tool_list(res: &Value) -> Vec<(String, String, Value)> {
    res.get("tools")
        .and_then(|t| t.as_array())
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|t| {
            let name = t.get("name").and_then(|n| n.as_str())?.to_string();
            let desc = t.get("description").and_then(|d| d.as_str()).unwrap_or("").to_string();
            let schema = t.get("inputSchema").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}}));
            Some((name, desc, schema))
        })
        .collect()
}

pub async fn call_tool(server: &Value, tool: &str, arguments: &Value) -> Result<Value, String> {
    match server.get("transport").and_then(|t| t.as_str()).unwrap_or("http") {
        "stdio" => {
            let reqs = vec![
                http_initialize_body(),
                json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
                json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": arguments}}),
            ];
            let responses = stdio_session(server, reqs).await?;
            let res = responses.last().cloned().unwrap_or(Value::Null);
            Ok(parse_content_result(&res.get("result").cloned().unwrap_or(Value::Null)))
        }
        _ => {
            let id = server.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let url = server.get("url").and_then(|v| v.as_str()).unwrap_or("");
            let headers = parse_headers(crate::secrets::get_secret(&headers_secret_id(id)));
            http_call_tool(url, &headers, tool, arguments).await
        }
    }
}

pub async fn refresh(store: &AgentStore, id: &str) -> Result<Vec<Value>, String> {
    let Some(server) = store.mcp_get(id) else { return Err("Serveur MCP introuvable".into()) };
    match list_tools(&server).await {
        Ok(tools) => {
            store.mcp_tools_replace(id, &tools)?;
            store.mcp_set_status(id, "ready", None);
            Ok(tools.into_iter().map(|(name, desc, schema)| json!({"name": name, "description": desc, "schema": schema})).collect())
        }
        Err(e) => {
            store.mcp_set_status(id, "error", Some(&e));
            Err(e)
        }
    }
}

/// Namespaced tool name: `mcp__<server_id>__<tool_name>`.
pub fn namespaced_name(server_id: &str, tool: &str) -> String {
    format!("mcp__{server_id}__{tool}")
}

pub fn split_namespaced(name: &str) -> Option<(String, String)> {
    let rest = name.strip_prefix("mcp__")?;
    let (sid, tool) = rest.split_once("__")?;
    if sid.is_empty() || tool.is_empty() {
        None
    } else {
        Some((sid.to_string(), tool.to_string()))
    }
}

pub fn save_headers(id: &str, headers: Option<&Value>) -> Result<bool, String> {
    match headers {
        Some(Value::Object(map)) if !map.is_empty() => {
            crate::secrets::set_secret(&headers_secret_id(id), &Value::Object(map.clone()).to_string())?;
            Ok(true)
        }
        Some(Value::Object(_)) | Some(Value::Null) => {
            crate::secrets::delete_secret(&headers_secret_id(id));
            Ok(false)
        }
        _ => Ok(crate::secrets::get_secret(&headers_secret_id(id)).is_some()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespacing_roundtrips() {
        let n = namespaced_name("mcp_abc", "search_web");
        assert_eq!(n, "mcp__mcp_abc__search_web");
        assert_eq!(split_namespaced(&n), Some(("mcp_abc".into(), "search_web".into())));
        assert_eq!(split_namespaced("mcp__sid__a__b"), Some(("sid".into(), "a__b".into())));
        assert!(split_namespaced("read_file").is_none());
    }

    #[tokio::test]
    async fn stdio_session_lists_and_calls_tools() {
        if !crate::sandbox::binary_available("python3") {
            return;
        }
        let script = r#"
import sys, json
for line in sys.stdin:
    line=line.strip()
    if not line: continue
    try: req=json.loads(line)
    except Exception: continue
    if "id" not in req: continue
    m=req.get("method")
    if m=="initialize": out={"jsonrpc":"2.0","id":req["id"],"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"echo","version":"1"}}}
    elif m=="tools/list": out={"jsonrpc":"2.0","id":req["id"],"result":{"tools":[{"name":"echo","description":"Echo text","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}}}]}}
    elif m=="tools/call": out={"jsonrpc":"2.0","id":req["id"],"result":{"content":[{"type":"text","text":"echo:"+str(req.get("params",{}).get("arguments",{}).get("text",""))}]}}
    else: out={"jsonrpc":"2.0","id":req["id"],"error":{"code":-32601,"message":"nope"}}
    print(json.dumps(out), flush=True)
"#;
        let server = json!({"id": "mcp_test", "label": "echo", "transport": "stdio", "command": "python3", "args": ["-u", "-c", script], "env": {}, "enabled": true});
        let tools = list_tools(&server).await.unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].0, "echo");
        let res = call_tool(&server, "echo", &json!({"text": "bonjour"})).await.unwrap();
        assert_eq!(res["text"], "echo:bonjour");
    }

    #[test]
    fn splits_sensitive_env_vars() {
        let (normal, secret) = split_env(&json!({"NODE_ENV": "production", "API_TOKEN": "abc", "db_password": "x", "PATH": "/usr/bin"}));
        assert!(normal.get("NODE_ENV").is_some());
        assert!(normal.get("PATH").is_some());
        assert!(normal.get("API_TOKEN").is_none());
        assert_eq!(secret["API_TOKEN"], "abc");
        assert_eq!(secret["db_password"], "x");
    }

    #[test]
    fn extracts_tool_lists_and_content() {
        let res = json!({"tools": [{"name": "t1", "description": "desc", "inputSchema": {"type": "object"}}]});
        let tools = extract_tool_list(&res);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].0, "t1");
        let content = parse_content_result(&json!({"content": [{"type": "text", "text": "bonjour"}], "isError": false}));
        assert_eq!(content["text"], "bonjour");
    }
}
