//! Isolated connector worker.
//!
//! Connector execution and connector secret access (OS keyring / fallback file) happen in a
//! dedicated child process (`wroom --connector-worker`). The main process only references
//! secret ids and asks the worker for metadata / operations; connector secrets never leave
//! the worker except transiently inside operations it performs itself (OAuth token exchange,
//! webhook signature verification, connector HTTP calls).
//!
//! Protocol: one JSON object per line on stdin/stdout, multiplexed by `id`.
use crate::agent_db::AgentStore;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::process::ChildStdin;
use tokio::sync::{oneshot, Mutex};

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

struct WorkerHandle {
    child: Mutex<tokio::process::Child>,
    stdin: Mutex<ChildStdin>,
    pending: PendingMap,
    next_id: AtomicU64,
    #[allow(dead_code)]
    pid: u32,
}

static WORKER: OnceLock<Mutex<Option<Arc<WorkerHandle>>>> = OnceLock::new();
static WORKER_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// True only inside the dedicated worker process (or during unit tests). Connector execution
/// and connector secret reads refuse to run in the main application process outside this context.
pub fn is_worker_context() -> bool {
    cfg!(test) || WORKER_ACTIVE.load(Ordering::SeqCst)
}

fn worker_slot() -> &'static Mutex<Option<Arc<WorkerHandle>>> {
    WORKER.get_or_init(|| Mutex::new(None))
}

fn req_str<'a>(req: &'a Value, key: &str) -> Result<&'a str, String> {
    req.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("Champ worker manquant : {key}"))
}

async fn spawn_worker() -> Result<Arc<WorkerHandle>, String> {
    use std::process::Stdio;
    use tokio::process::Command;
    let exe = std::env::current_exe()
        .map_err(|e| format!("Worker connecteurs : chemin du binaire indisponible ({e})"))?;
    let mut cmd = Command::new(&exe);
    cmd.arg("--connector-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Worker connecteurs : démarrage impossible ({e})"))?;
    let pid = child.id().unwrap_or(0);
    let stdin = child
        .stdin
        .take()
        .ok_or("Worker connecteurs : entrée standard indisponible")?;
    let stdout = child
        .stdout
        .take()
        .ok_or("Worker connecteurs : sortie standard indisponible")?;
    let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
    let pending_reader = pending.clone();
    tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let Some(id) = v.get("id").and_then(|x| x.as_u64()) else {
                continue;
            };
            let sender = pending_reader.lock().await.remove(&id);
            if let Some(tx) = sender {
                let res = if v.get("ok").and_then(|x| x.as_bool()) == Some(true) {
                    Ok(v.get("result").cloned().unwrap_or(Value::Null))
                } else {
                    Err(v
                        .get("error")
                        .and_then(|x| x.as_str())
                        .unwrap_or("Erreur worker connecteurs")
                        .to_string())
                };
                let _ = tx.send(res);
            }
        }
        // Worker disappeared: fail all in-flight requests.
        let mut map = pending_reader.lock().await;
        for (_, tx) in map.drain() {
            let _ = tx.send(Err("Worker connecteurs arrêté de façon inattendue.".into()));
        }
    });
    Ok(Arc::new(WorkerHandle {
        child: Mutex::new(child),
        stdin: Mutex::new(stdin),
        pending,
        next_id: AtomicU64::new(1),
        pid,
    }))
}

async fn get_worker() -> Result<Arc<WorkerHandle>, String> {
    let mut slot = worker_slot().lock().await;
    if let Some(handle) = slot.as_ref() {
        return Ok(handle.clone());
    }
    let handle = spawn_worker().await?;
    *slot = Some(handle.clone());
    Ok(handle)
}

async fn reset_worker() {
    let handle = { worker_slot().lock().await.take() };
    if let Some(handle) = handle {
        let mut child = handle.child.lock().await;
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

async fn send_once(req: &Value, timeout_s: u64) -> Result<Value, String> {
    let handle = get_worker().await?;
    let id = handle.next_id.fetch_add(1, Ordering::SeqCst);
    let mut full = req.clone();
    full["id"] = json!(id);
    let line = serde_json::to_string(&full).map_err(|e| format!("Worker connecteurs : {e}"))?;
    let (tx, rx) = oneshot::channel();
    handle.pending.lock().await.insert(id, tx);
    {
        use tokio::io::AsyncWriteExt;
        let mut stdin = handle.stdin.lock().await;
        let write_res = async {
            stdin.write_all(line.as_bytes()).await?;
            stdin.write_all(b"\n").await?;
            stdin.flush().await?;
            Ok::<(), std::io::Error>(())
        }
        .await;
        if let Err(e) = write_res {
            handle.pending.lock().await.remove(&id);
            return Err(format!("WRITE_FAILED:{e}"));
        }
    }
    match tokio::time::timeout(Duration::from_secs(timeout_s), rx).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("Worker connecteurs interrompu.".into()),
        Err(_) => {
            handle.pending.lock().await.remove(&id);
            Err(format!(
                "Worker connecteurs : délai dépassé ({} s).",
                timeout_s
            ))
        }
    }
}

/// Sends one request to the isolated connector worker. In unit tests the same handler runs
/// in-process so connector parsing/logic can be tested without spawning the application binary.
pub async fn request(op: &str, mut payload: Value, timeout_s: u64) -> Result<Value, String> {
    payload["op"] = json!(op);
    if let Some(proxy) = crate::egress::proxy_url() {
        payload["proxyUrl"] = json!(proxy);
    }
    if cfg!(test) {
        return handle_request(payload).await;
    }
    match send_once(&payload, timeout_s).await {
        Err(e) if e.starts_with("WRITE_FAILED:") => {
            reset_worker().await;
            send_once(&payload, timeout_s).await
        }
        other => other,
    }
}

// ---------------------------------------------------------------- client API

pub async fn call_tool(data_dir: &Path, name: &str, args: &Value) -> Result<Value, String> {
    request(
        "call_tool",
        json!({
            "dataDir": data_dir.to_string_lossy(),
            "name": name,
            "args": args
        }),
        240,
    )
    .await
}

pub async fn test_connector(data_dir: &Path, id: &str) -> Result<Value, String> {
    request(
        "test",
        json!({"dataDir": data_dir.to_string_lossy(), "id": id}),
        60,
    )
    .await
}

pub async fn telegram_poll(data_dir: &Path) -> Result<Vec<(String, String, String)>, String> {
    let v = request(
        "telegram_poll",
        json!({"dataDir": data_dir.to_string_lossy()}),
        60,
    )
    .await?;
    let mut out = Vec::new();
    if let Some(arr) = v.as_array() {
        for item in arr {
            let parts = item.as_array();
            if let Some(parts) = parts {
                if let (Some(a), Some(b), Some(c)) = (
                    parts.first().and_then(|x| x.as_str()),
                    parts.get(1).and_then(|x| x.as_str()),
                    parts.get(2).and_then(|x| x.as_str()),
                ) {
                    out.push((a.to_string(), b.to_string(), c.to_string()));
                }
            }
        }
    }
    Ok(out)
}

pub async fn secret_set(id: &str, value: &str) -> Result<(), String> {
    request("secret_set", json!({"id": id, "value": value}), 15)
        .await
        .map(|_| ())
}

pub async fn secret_delete(id: &str) -> Result<(), String> {
    request("secret_delete", json!({"id": id}), 15)
        .await
        .map(|_| ())
}

pub async fn secrets_present(ids: &[String]) -> Result<Vec<bool>, String> {
    let v = request("secrets_present", json!({"ids": ids}), 15).await?;
    Ok(v.get("present")
        .and_then(|x| x.as_array())
        .map(|a| a.iter().map(|x| x.as_bool().unwrap_or(false)).collect())
        .unwrap_or_default())
}

pub async fn secret_equals(id: &str, value: &str) -> Result<bool, String> {
    let v = request("secret_equals", json!({"id": id, "value": value}), 15).await?;
    Ok(v.get("matches").and_then(|x| x.as_bool()).unwrap_or(false))
}

pub async fn secret_hmac_check(
    id: &str,
    message: &str,
    signature: Option<&str>,
) -> Result<Value, String> {
    secret_hmac_check_prefix(id, message, signature, "sha256=").await
}

pub async fn secret_hmac_check_prefix(
    id: &str,
    message: &str,
    signature: Option<&str>,
    prefix: &str,
) -> Result<Value, String> {
    request(
        "secret_hmac",
        json!({"id": id, "message": message, "signature": signature, "prefix": prefix}),
        15,
    )
    .await
}

pub async fn gateway_poll(data_dir: &Path) -> Result<Value, String> {
    request(
        "gateway_poll",
        json!({"dataDir": data_dir.to_string_lossy()}),
        20,
    )
    .await
}

pub async fn oauth_exchange(
    connector_id: &str,
    provider: &str,
    client_id: &str,
    code: &str,
    redirect_uri: &str,
    scope: Option<&str>,
) -> Result<Value, String> {
    let mut payload = json!({
        "connectorId": connector_id,
        "provider": provider,
        "clientId": client_id,
        "code": code,
        "redirectUri": redirect_uri
    });
    if let Some(scope) = scope {
        payload["scope"] = json!(scope);
    }
    request("oauth_exchange", payload, 45).await
}

// ---------------------------------------------------------------- worker side

async fn oauth_exchange_request(req: &Value) -> Result<Value, String> {
    let id = req_str(req, "connectorId")?;
    let provider = req_str(req, "provider")?;
    let client_id = req_str(req, "clientId")?;
    let code = req_str(req, "code")?;
    let redirect = req_str(req, "redirectUri")?;
    let scope = req.get("scope").and_then(|v| v.as_str());
    let (endpoint, label, max_error) = match provider {
        "google" => ("https://oauth2.googleapis.com/token", "Google", 200),
        "microsoft" => (
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "Microsoft",
            250,
        ),
        other => return Err(format!("Fournisseur OAuth inconnu : {other}")),
    };
    let client_secret = crate::secrets::get_secret(&crate::connectors::secret_id(
        id,
        "oauthClientSecret",
    ))
    .filter(|s| !s.is_empty())
    .ok_or_else(|| {
        if provider == "microsoft" {
            "Client secret OAuth Microsoft manquant : enregistrez-le d'abord dans le connecteur."
                .to_string()
        } else {
            "Client secret OAuth manquant : enregistrez-le d'abord dans le connecteur.".to_string()
        }
    })?;
    let client =
        crate::egress::apply_proxy(reqwest::Client::builder().timeout(Duration::from_secs(20)))
            .build()
            .map_err(|e| e.to_string())?;
    let mut form: Vec<(&str, &str)> = vec![
        ("client_id", client_id),
        ("client_secret", client_secret.as_str()),
        ("code", code),
        ("redirect_uri", redirect),
        ("grant_type", "authorization_code"),
    ];
    if provider == "microsoft" {
        if let Some(scope) = scope {
            form.push(("scope", scope));
        }
    }
    let resp = client
        .post(endpoint)
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("Échange de jeton {label} : {e}"))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        return Err(format!(
            "{label} OAuth HTTP {} : {}",
            status.as_u16(),
            crate::sandbox::truncate_chars(&v.to_string(), max_error)
        ));
    }
    let Some(refresh) = v
        .get("refresh_token")
        .and_then(|r| r.as_str())
        .filter(|s| !s.is_empty())
    else {
        return Err(format!(
            "{label} n'a pas renvoyé de refresh_token (révoquez l'accès ou réessayez avec consentement)."
        ));
    };
    crate::secrets::set_secret(
        &crate::connectors::secret_id(id, "oauthRefreshToken"),
        refresh,
    )?;
    // Access tokens are deliberately discarded: only the refresh token is persisted, in the keyring.
    Ok(json!({"hasRefreshToken": true}))
}

/// Handles one protocol request. Shared by the worker process and unit-test direct mode.
pub async fn handle_request(req: Value) -> Result<Value, String> {
    if let Some(proxy) = req.get("proxyUrl").and_then(|v| v.as_str()) {
        if !proxy.trim().is_empty() {
            crate::egress::set_proxy_url(proxy);
        }
    }
    let op = req.get("op").and_then(|v| v.as_str()).unwrap_or("");
    match op {
        "ping" => Ok(json!({
            "pong": true,
            "pid": std::process::id(),
            "version": env!("CARGO_PKG_VERSION")
        })),
        "call_tool" => {
            let data_dir = req_str(&req, "dataDir")?;
            let name = req_str(&req, "name")?;
            let store = AgentStore::new(Path::new(data_dir));
            let args = req.get("args").cloned().unwrap_or_else(|| json!({}));
            let res =
                crate::connectors::call_tool_local(&store, Path::new(data_dir), name, &args).await;
            let _ = crate::workspace::sync(Path::new(data_dir));
            res
        }
        "test" => {
            let data_dir = req_str(&req, "dataDir")?;
            let id = req_str(&req, "id")?;
            let store = AgentStore::new(Path::new(data_dir));
            crate::connectors::test_local(id, &store).await
        }
        "telegram_poll" => {
            let data_dir = req_str(&req, "dataDir")?;
            let store = AgentStore::new(Path::new(data_dir));
            let messages = crate::connectors::telegram_poll_local(&store).await;
            Ok(json!(messages
                .iter()
                .map(|(a, b, c)| json!([a, b, c]))
                .collect::<Vec<_>>()))
        }
        "secret_set" => {
            let id = req_str(&req, "id")?;
            let value = req_str(&req, "value")?;
            crate::secrets::set_secret(id, value)?;
            Ok(json!({"ok": true}))
        }
        "secret_delete" => {
            let id = req_str(&req, "id")?;
            crate::secrets::delete_secret(id);
            Ok(json!({"ok": true}))
        }
        "secrets_present" => {
            let ids = req
                .get("ids")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let present: Vec<bool> = ids
                .iter()
                .map(|v| v.as_str().map(crate::secrets::has_secret).unwrap_or(false))
                .collect();
            Ok(json!({"present": present}))
        }
        "secret_equals" => {
            let id = req_str(&req, "id")?;
            let value = req_str(&req, "value")?;
            let matches = match crate::secrets::get_secret(id) {
                Some(secret) if !secret.is_empty() => {
                    crate::api_server::constant_time_eq(value, &secret)
                }
                _ => false,
            };
            Ok(json!({"matches": matches}))
        }
        "secret_hmac" => {
            let id = req_str(&req, "id")?;
            let message = req_str(&req, "message")?;
            let signature = req.get("signature").and_then(|v| v.as_str());
            let prefix = req
                .get("prefix")
                .and_then(|v| v.as_str())
                .filter(|s| matches!(*s, "sha256=" | "v0="))
                .unwrap_or("sha256=");
            match crate::secrets::get_secret(id).filter(|s| !s.is_empty()) {
                None => Ok(json!({"present": false, "valid": false})),
                Some(secret) => {
                    let expected = format!(
                        "{prefix}{}",
                        crate::api_server::hmac_sha256_hex(secret.as_bytes(), message.as_bytes())
                    );
                    let valid = signature
                        .map(|sig| crate::api_server::constant_time_eq(sig, &expected))
                        .unwrap_or(false);
                    Ok(json!({"present": true, "valid": valid}))
                }
            }
        }
        "gateway_poll" => {
            let data_dir = req_str(&req, "dataDir")?;
            crate::gateway::ensure_gateways(Path::new(data_dir));
            Ok(json!({"events": crate::gateway::drain_events()}))
        }
        "oauth_exchange" => oauth_exchange_request(&req).await,
        other => Err(format!("Opération worker inconnue : {other}")),
    }
}

/// Entry point for `wroom --connector-worker`: JSON-lines RPC loop on stdin/stdout.
pub fn run_worker() {
    WORKER_ACTIVE.store(true, Ordering::SeqCst);
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("wroom-connector-worker : {e}");
            std::process::exit(1);
        }
    };
    runtime.block_on(async {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let writer = tokio::spawn(async move {
            let stdout = tokio::io::stdout();
            let mut out = tokio::io::BufWriter::new(stdout);
            while let Some(line) = rx.recv().await {
                if out.write_all(line.as_bytes()).await.is_err()
                    || out.write_all(b"\n").await.is_err()
                    || out.flush().await.is_err()
                {
                    break;
                }
            }
        });
        let mut lines = BufReader::new(tokio::io::stdin()).lines();
        loop {
            match lines.next_line().await {
                Ok(Some(line)) => {
                    let line = line.trim().to_string();
                    if line.is_empty() {
                        continue;
                    }
                    let tx = tx.clone();
                    if line.len() > 8 * 1024 * 1024 {
                        let resp = json!({
                            "id": Value::Null,
                            "ok": false,
                            "error": "Requête worker trop volumineuse."
                        });
                        let _ = tx.send(serde_json::to_string(&resp).unwrap_or_default());
                        continue;
                    }
                    tokio::spawn(async move {
                        let req: Value = match serde_json::from_str(&line) {
                            Ok(v) => v,
                            Err(e) => {
                                let resp = json!({
                                    "id": Value::Null,
                                    "ok": false,
                                    "error": format!("JSON invalide : {e}")
                                });
                                let _ = tx.send(serde_json::to_string(&resp).unwrap_or_default());
                                return;
                            }
                        };
                        let id = req.get("id").cloned().unwrap_or(Value::Null);
                        let resp = match handle_request(req).await {
                            Ok(result) => json!({"id": id, "ok": true, "result": result}),
                            Err(error) => json!({"id": id, "ok": false, "error": error}),
                        };
                        let _ = tx.send(serde_json::to_string(&resp).unwrap_or_default());
                    });
                }
                _ => break,
            }
        }
        drop(tx);
        let _ = writer.await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ping_reports_worker_metadata() {
        let res = handle_request(json!({"op": "ping"})).await.unwrap();
        assert_eq!(res["pong"], true);
        assert_eq!(res["version"], env!("CARGO_PKG_VERSION"));
        assert!(res["pid"].as_u64().unwrap_or(0) > 0);
    }

    #[tokio::test]
    async fn unknown_op_is_rejected() {
        let err = handle_request(json!({"op": "definitely_unknown"}))
            .await
            .unwrap_err();
        assert!(err.contains("inconnue"));
    }

    #[tokio::test]
    async fn missing_fields_are_rejected() {
        assert!(handle_request(json!({"op": "call_tool"})).await.is_err());
        assert!(handle_request(json!({"op": "secret_set", "id": "x"}))
            .await
            .is_err());
    }

    #[tokio::test]
    async fn missing_secret_is_reported_without_exposing_a_value() {
        let random_id = format!(
            "connector:test-{}:{}",
            uuid::Uuid::new_v4().simple(),
            "verifyToken"
        );
        let ids = vec![random_id.clone()];
        let res = request("secrets_present", json!({"ids": ids}), 5)
            .await
            .unwrap();
        assert_eq!(res["present"], json!([false]));
        let res = request(
            "secret_equals",
            json!({"id": random_id, "value": "guess"}),
            5,
        )
        .await
        .unwrap();
        assert_eq!(res["matches"], false);
        let res = request(
            "secret_hmac",
            json!({"id": random_id, "message": "hello", "signature": "sha256=00"}),
            5,
        )
        .await
        .unwrap();
        assert_eq!(res["present"], false);
        assert_eq!(res["valid"], false);
    }

    #[tokio::test]
    async fn oauth_exchange_rejects_unknown_provider() {
        let err = request(
            "oauth_exchange",
            json!({
                "connectorId": "con_test",
                "provider": "unknown",
                "clientId": "cid",
                "code": "code",
                "redirectUri": "http://127.0.0.1/cb"
            }),
            5,
        )
        .await
        .unwrap_err();
        assert!(err.contains("inconnu"));
    }

    #[tokio::test]
    async fn oauth_exchange_requires_stored_client_secret() {
        let cid = format!("con_test_{}", uuid::Uuid::new_v4().simple());
        let err = request(
            "oauth_exchange",
            json!({
                "connectorId": cid,
                "provider": "google",
                "clientId": "cid",
                "code": "code",
                "redirectUri": "http://127.0.0.1/cb"
            }),
            5,
        )
        .await
        .unwrap_err();
        assert!(err.contains("Client secret OAuth manquant"));
    }

    #[tokio::test]
    async fn telegram_poll_returns_an_array_without_connectors() {
        let base = std::env::temp_dir().join(format!(
            "wroom-worker-poll-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let store = AgentStore::new(&base);
        store.init().unwrap();
        let res = request(
            "telegram_poll",
            json!({"dataDir": base.to_string_lossy()}),
            5,
        )
        .await
        .unwrap();
        assert!(res.is_array());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn request_roundtrip_in_tests_uses_handler() {
        let res = request("ping", json!({}), 5).await.unwrap();
        assert_eq!(res["pong"], true);
    }
}
