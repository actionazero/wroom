//! Update checks against GitHub Releases API or a generic JSON manifest, download with SHA-256 verification,
//! and Arch package installation (pkexec pacman -U). Automatic check every 12 h when enabled.
use crate::agent_db::AgentStore;
use crate::models::{now_ms, CommandResult};
use crate::store::AppState;
use serde_json::{json, Value};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

fn cache() -> &'static tokio::sync::Mutex<Option<Value>> {
    static CACHE: OnceLock<tokio::sync::Mutex<Option<Value>>> = OnceLock::new();
    CACHE.get_or_init(|| tokio::sync::Mutex::new(None))
}

pub fn status_value(current: &str) -> Value {
    if let Ok(guard) = cache().try_lock() {
        if let Some(v) = guard.as_ref() {
            let mut v = v.clone();
            v["current"] = json!(current);
            return v;
        }
    }
    json!({
        "current": current,
        "autoCheck": true,
        "checking": false,
        "checkedAt": null,
        "error": null,
        "latest": null,
        "available": false,
        "installable": false,
        "download": {"state": "idle", "received": 0, "total": 0, "error": null, "path": null},
        "rollback": {"ok": false, "version": null, "reason": "none"},
        "justUpdated": null,
        "config": {"manifestUrl": "", "hasToken": false, "downloadPath": null}
    })
}

fn parse_ver(v: &str) -> Option<(u64, u64, u64, String)> {
    let trimmed = v.trim().trim_start_matches('v');
    let (core, pre) = trimmed.split_once('-').unwrap_or((trimmed, ""));
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts
        .next()
        .unwrap_or("0")
        .split('+')
        .next()
        .unwrap_or("0")
        .parse()
        .ok()?;
    Some((major, minor, patch, pre.to_string()))
}

/// True when `latest` is a newer semver than `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (Some(l), Some(c)) = (parse_ver(latest), parse_ver(current)) else {
        return false;
    };
    if (l.0, l.1, l.2) != (c.0, c.1, c.2) {
        return (l.0, l.1, l.2) > (c.0, c.1, c.2);
    }
    match (l.3.is_empty(), c.3.is_empty()) {
        (true, true) => false,
        (true, false) => true,
        (false, true) => false,
        (false, false) => l.3 > c.3,
    }
}

fn asset_for_arch(assets: &[Value]) -> Option<Value> {
    let arch = std::env::consts::ARCH;
    let candidates = if arch == "x86_64" || arch == "aarch64" {
        vec![
            "pkg.tar.zst",
            ".deb",
            "AppImage",
            "linux-x64.tar.gz",
            "linux-arm64.tar.gz",
        ]
    } else {
        vec!["linux-x64.tar.gz", "AppImage"]
    };
    for suffix in candidates {
        if let Some(a) = assets.iter().find(|a| {
            a["name"]
                .as_str()
                .map(|n| n.ends_with(suffix))
                .unwrap_or(false)
        }) {
            return Some(a.clone());
        }
    }
    None
}

/// Accepts either a generic manifest `{version,url,sha256,bytes,notes,page}` or a GitHub Releases API payload.
pub fn parse_manifest(v: &Value) -> Result<Value, String> {
    if let Some(version) = v.get("version").and_then(|x| x.as_str()) {
        let notes = match v.get("notes") {
            Some(Value::String(s)) => json!([{"en": s, "vi": s}]),
            Some(Value::Array(a)) => json!(a),
            _ => json!([]),
        };
        return Ok(json!({
            "version": version.trim().trim_start_matches('v'),
            "url": v.get("url").cloned().unwrap_or(Value::Null),
            "sha256": v.get("sha256").cloned().unwrap_or(Value::Null),
            "bytes": v.get("bytes").cloned().unwrap_or(Value::Null),
            "notes": notes,
            "page": v.get("page").cloned().unwrap_or(Value::Null),
            "signature": v.get("signature").cloned().unwrap_or(Value::Null)
        }));
    }
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or("Manifeste invalide : ni « version » ni « tag_name ».")?;
    let assets = v
        .get("assets")
        .and_then(|a| a.as_array())
        .cloned()
        .unwrap_or_default();
    let asset = asset_for_arch(&assets);
    let body = v.get("body").and_then(|b| b.as_str()).unwrap_or("");
    let sha = asset.as_ref().and_then(|a| {
        a.get("digest")
            .and_then(|d| d.as_str())
            .map(|d| d.trim_start_matches("sha256:").to_string())
            .or_else(|| {
                a.get("sha256")
                    .and_then(|s| s.as_str())
                    .map(|s| s.to_string())
            })
    });
    Ok(json!({
        "version": tag.trim().trim_start_matches('v'),
        "url": asset.as_ref().map(|a| a["browser_download_url"].clone()).unwrap_or(Value::Null),
        "sha256": sha,
        "bytes": asset.as_ref().and_then(|a| a.get("size")).cloned().unwrap_or(Value::Null),
        "notes": [{"en": body, "vi": body}],
        "page": v.get("html_url").cloned().unwrap_or(Value::Null),
        "signature": v.get("signature").cloned().unwrap_or(Value::Null)
    }))
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

fn config(store: &AgentStore) -> Value {
    let public_key = store.kv_get("updatePublicKey").unwrap_or_default();
    json!({
        "manifestUrl": store.kv_get("updateManifestUrl").unwrap_or_default(),
        "hasToken": crate::secrets::get_secret("update:token").map(|s| !s.is_empty()).unwrap_or(false),
        "publicKey": public_key,
        "hasPublicKey": !public_key.trim().is_empty(),
    })
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.is_empty() || clean.len() % 2 != 0 {
        return None;
    }
    (0..clean.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).ok())
        .collect()
}

/// Message signed by the local release key: `version\nsha256`.
pub fn manifest_signing_payload(version: &str, sha256: &str) -> Vec<u8> {
    format!("{}\n{}", version.trim(), sha256.trim()).into_bytes()
}

/// Verifies an Ed25519 manifest signature (hex) with a raw 32-byte public key (hex), using openssl.
pub fn verify_manifest_signature(
    public_hex: &str,
    version: &str,
    sha256: &str,
    signature_hex: &str,
) -> bool {
    if !crate::sandbox::binary_available("openssl") {
        return false;
    }
    let Some(pub_raw) = hex_decode(public_hex).filter(|v| v.len() == 32) else {
        return false;
    };
    let Some(sig) = hex_decode(signature_hex).filter(|v| v.len() == 64) else {
        return false;
    };
    let mut der = hex_decode("302a300506032b6570032100").unwrap_or_default();
    der.extend_from_slice(&pub_raw);
    let dir = std::env::temp_dir().join(format!(
        "wroom-update-verify-{}",
        uuid::Uuid::new_v4().simple()
    ));
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let pub_file = dir.join("pub.der");
    let sig_file = dir.join("sig.bin");
    let msg_file = dir.join("msg.bin");
    let _ = std::fs::write(&pub_file, &der);
    let _ = std::fs::write(&sig_file, &sig);
    let _ = std::fs::write(&msg_file, manifest_signing_payload(version, sha256));
    let ok = std::process::Command::new("openssl")
        .args(["pkeyutl", "-verify", "-pubin", "-inkey"])
        .arg(&pub_file)
        .args(["-keyform", "DER", "-rawin", "-in"])
        .arg(&msg_file)
        .arg("-sigfile")
        .arg(&sig_file)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    let _ = std::fs::remove_dir_all(&dir);
    ok
}

/// Enforces the pinned public key when configured: a manifest must carry a valid signature.
fn verify_manifest_with_store(store: &AgentStore, latest: &Value) -> Result<bool, String> {
    let key = store.kv_get("updatePublicKey").unwrap_or_default();
    let key = key.trim();
    if key.is_empty() {
        return Ok(false);
    }
    let version = latest["version"].as_str().unwrap_or("");
    let sha = latest["sha256"].as_str().unwrap_or("");
    let sig = latest["signature"].as_str().unwrap_or("");
    if sig.trim().is_empty() {
        return Err(
            "Manifeste non signé alors qu'une clé publique de mise à jour est épinglée.".into(),
        );
    }
    if !verify_manifest_signature(key, version, sha, sig) {
        return Err("Signature Ed25519 du manifeste invalide.".into());
    }
    Ok(true)
}

async fn fetch_latest(store: &AgentStore) -> Result<Value, String> {
    let url = store
        .kv_get("updateManifestUrl")
        .unwrap_or_default()
        .trim()
        .to_string();
    if url.is_empty() {
        return Err(
            "Aucune URL de manifeste configurée (Réglages › À propos › Mises à jour).".into(),
        );
    }
    // Local-first: allow a file path or file:// URL for offline/local release manifests.
    let local_path = url
        .strip_prefix("file://")
        .map(|p| p.to_string())
        .or_else(|| {
            if url.starts_with('/') {
                Some(url.clone())
            } else {
                None
            }
        });
    if let Some(path) = local_path {
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| format!("Lecture du manifeste local : {e}"))?;
        let body: Value = serde_json::from_str(&raw)
            .map_err(|_| "Réponse de mise à jour invalide.".to_string())?;
        return parse_manifest(&body);
    }
    let u = crate::net_guard::validate_url_syntax(&url)?;
    if u.scheme() != "https"
        && !u
            .host_str()
            .map(|h| h == "127.0.0.1" || h == "localhost")
            .unwrap_or(false)
    {
        return Err("L'URL de mise à jour doit être en https://.".into());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("Wroom-Updater/0.7")
        .build()
        .map_err(|e| e.to_string())?;
    let mut rb = client
        .get(url)
        .header("Accept", "application/vnd.github+json, application/json");
    if let Some(token) = crate::secrets::get_secret("update:token").filter(|s| !s.is_empty()) {
        rb = rb.bearer_auth(token);
    }
    let resp = rb
        .send()
        .await
        .map_err(|e| format!("Vérification des mises à jour : {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "Manifeste HTTP {} : {}",
            status.as_u16(),
            crate::sandbox::truncate_chars(&text, 160)
        ));
    }
    let body: Value =
        serde_json::from_str(&text).map_err(|_| "Réponse de mise à jour invalide.".to_string())?;
    parse_manifest(&body)
}

async fn check(app: &AppHandle, store: &AgentStore, current: &str) -> Result<Value, String> {
    {
        let mut s = cache()
            .lock()
            .await
            .clone()
            .unwrap_or_else(|| status_value(current));
        s["checking"] = json!(true);
        s["config"] = config(store);
        *cache().lock().await = Some(s.clone());
        let _ = app.emit(
            "muse:events",
            &vec![crate::models::EventItem {
                kind: "update".into(),
                payload: s,
                rev: 0,
            }],
        );
    }
    let result = fetch_latest(store).await;
    let mut s = cache()
        .lock()
        .await
        .clone()
        .unwrap_or_else(|| status_value(current));
    s["checking"] = json!(false);
    s["checkedAt"] = json!(now_ms());
    s["config"] = config(store);
    match result {
        Ok(latest) => {
            let available = latest["version"]
                .as_str()
                .map(|v| is_newer(v, current))
                .unwrap_or(false);
            match verify_manifest_with_store(store, &latest) {
                Ok(verified) => {
                    s["latest"] = latest;
                    s["available"] = json!(available);
                    s["signatureVerified"] = json!(verified);
                    s["error"] = Value::Null;
                    s["installable"] = json!(s["latest"]["url"]
                        .as_str()
                        .map(|u| u.ends_with(".pkg.tar.zst"))
                        .unwrap_or(false));
                }
                Err(e) => {
                    s["latest"] = latest;
                    s["available"] = json!(false);
                    s["signatureVerified"] = json!(false);
                    s["error"] = json!(e);
                    s["installable"] = json!(false);
                }
            }
        }
        Err(e) => {
            s["error"] = json!(e);
            s["available"] = json!(false);
        }
    }
    *cache().lock().await = Some(s.clone());
    let _ = app.emit(
        "muse:events",
        &vec![crate::models::EventItem {
            kind: "update".into(),
            payload: s.clone(),
            rev: 0,
        }],
    );
    Ok(s)
}

async fn download(app: &AppHandle, store: &AgentStore, current: &str) -> Result<Value, String> {
    let status = cache()
        .lock()
        .await
        .clone()
        .unwrap_or_else(|| status_value(current));
    let latest = status.get("latest").cloned().unwrap_or(Value::Null);
    let url = latest["url"]
        .as_str()
        .filter(|u| !u.is_empty())
        .ok_or("Aucune mise à jour téléchargeable (lancez d'abord une vérification).")?;
    verify_manifest_with_store(store, &latest)?;
    let local_path = url
        .strip_prefix("file://")
        .map(|p| p.to_string())
        .or_else(|| {
            if url.starts_with('/') {
                Some(url.to_string())
            } else {
                None
            }
        });
    let u = if local_path.is_some() {
        None
    } else {
        let parsed = crate::net_guard::validate_url_syntax(url)?;
        let local_http = parsed
            .host_str()
            .map(|h| h == "127.0.0.1" || h == "localhost")
            .unwrap_or(false);
        if parsed.scheme() != "https" && !local_http {
            return Err("Téléchargement de mise à jour refusé : https requis.".into());
        }
        Some(parsed)
    };
    let file_name = if let Some(p) = &local_path {
        std::path::Path::new(p)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("wroom-update.bin")
            .to_string()
    } else {
        u.as_ref()
            .and_then(|x| x.path_segments())
            .and_then(|p| p.last())
            .filter(|n| !n.is_empty())
            .unwrap_or("wroom-update.bin")
            .to_string()
    };
    let dir = store
        .path
        .parent()
        .map(|p| p.join("updates"))
        .unwrap_or_else(|| std::env::temp_dir());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(&file_name);
    {
        let mut s = status.clone();
        s["download"] = json!({"state": "downloading", "received": 0, "total": latest["bytes"].as_i64().unwrap_or(0), "error": null, "path": null});
        *cache().lock().await = Some(s.clone());
        let _ = app.emit(
            "muse:events",
            &vec![crate::models::EventItem {
                kind: "update".into(),
                payload: s,
                rev: 0,
            }],
        );
    }
    let bytes = if let Some(p) = &local_path {
        std::fs::read(p).map_err(|e| format!("Lecture du paquet local : {e}"))?
    } else {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(300))
            .user_agent("Wroom-Updater/0.7")
            .build()
            .map_err(|e| e.to_string())?;
        let mut rb = client.get(url);
        if let Some(token) = crate::secrets::get_secret("update:token").filter(|s| !s.is_empty()) {
            rb = rb.bearer_auth(token);
        }
        let resp = rb
            .send()
            .await
            .map_err(|e| format!("Téléchargement : {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Téléchargement HTTP {}", resp.status().as_u16()));
        }
        resp.bytes()
            .await
            .map_err(|e| format!("Téléchargement interrompu : {e}"))?
            .to_vec()
    };
    if bytes.len() > 1_000_000_000 {
        return Err("Archive de mise à jour trop volumineuse (> 1 Go).".into());
    }
    if let Some(expected) = latest["sha256"].as_str().filter(|s| !s.is_empty()) {
        let actual = sha256_hex(&bytes);
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!(
                "SHA-256 invalide (attendu {expected}, obtenu {actual})."
            ));
        }
    }
    std::fs::write(&dest, &bytes).map_err(|e| format!("Écriture archive : {e}"))?;
    let mut s = cache()
        .lock()
        .await
        .clone()
        .unwrap_or_else(|| status_value(current));
    s["download"] = json!({"state": "done", "received": bytes.len(), "total": bytes.len(), "error": null, "path": dest.to_string_lossy()});
    s["config"] = config(store);
    *cache().lock().await = Some(s.clone());
    let _ = app.emit(
        "muse:events",
        &vec![crate::models::EventItem {
            kind: "update".into(),
            payload: s.clone(),
            rev: 0,
        }],
    );
    Ok(json!({"path": dest.to_string_lossy(), "bytes": bytes.len()}))
}

async fn install(_app: &AppHandle, store: &AgentStore, current: &str) -> Result<Value, String> {
    let status = cache()
        .lock()
        .await
        .clone()
        .unwrap_or_else(|| status_value(current));
    let path = status["download"]["path"]
        .as_str()
        .filter(|p| !p.is_empty())
        .ok_or("Téléchargez d'abord la mise à jour.")?
        .to_string();
    if !path.ends_with(".pkg.tar.zst") {
        return Err("Installation automatique disponible pour le paquet Arch (.pkg.tar.zst) ; utilisez le fichier téléchargé ou la page de publication pour les autres formats.".into());
    }
    if !std::path::Path::new(&path).is_file() {
        return Err("Archive téléchargée introuvable.".into());
    }
    verify_manifest_with_store(store, &status["latest"])?;
    // Back up the currently installed binary so a bad update can be rolled back locally.
    let updates_dir = store
        .path
        .parent()
        .map(|p| p.join("updates").join("rollback"))
        .unwrap_or_else(|| std::env::temp_dir().join("wroom-rollback"));
    if std::fs::create_dir_all(&updates_dir).is_ok() {
        let installed = std::path::Path::new("/usr/bin/wroom");
        if installed.is_file() {
            let backup = updates_dir.join(format!("wroom-{current}.bin"));
            if !backup.is_file() {
                if std::fs::copy(installed, &backup).is_ok() {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(
                            &backup,
                            std::fs::Permissions::from_mode(0o700),
                        );
                    }
                }
            }
            if backup.is_file() {
                let _ = store.kv_set("updateRollbackPath", &backup.to_string_lossy());
                let _ = store.kv_set("updateRollbackVersion", current);
            }
        }
    }
    let out = tokio::time::timeout(
        Duration::from_secs(180),
        tokio::process::Command::new("pkexec")
            .args(["pacman", "-U", "--noconfirm", &path])
            .stdin(Stdio::null())
            .output(),
    )
    .await
    .map_err(|_| "Installation interrompue (délai dépassé).".to_string())?
    .map_err(|e| format!("pkexec/pacman : {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Installation échouée : {}",
            crate::sandbox::truncate_chars(&String::from_utf8_lossy(&out.stderr), 300)
        ));
    }
    let _ = store.kv_set(
        "pendingRestartVersion",
        &status["latest"]["version"]
            .as_str()
            .unwrap_or("")
            .to_string(),
    );
    Ok(json!({"installed": true, "restartRequired": true}))
}

pub fn spawn_checker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            let (enabled, store, current) = {
                let state = app.state::<AppState>();
                let db = state.db.lock().await;
                (
                    db.settings.update_check,
                    state.agent.clone(),
                    env!("CARGO_PKG_VERSION").to_string(),
                )
            };
            if enabled
                && !store
                    .kv_get("updateManifestUrl")
                    .unwrap_or_default()
                    .trim()
                    .is_empty()
            {
                let _ = check(&app, &store, &current).await;
            }
            tokio::time::sleep(Duration::from_secs(12 * 3600)).await;
        }
    });
}

fn ok(v: Result<Value, String>) -> CommandResult {
    match v {
        Ok(v) => CommandResult::ok(v),
        Err(e) => CommandResult::err(e, "update"),
    }
}

pub async fn handle_command(
    app: AppHandle,
    state: &AppState,
    command: &str,
    input: &Value,
) -> CommandResult {
    let store = state.agent.clone();
    let current = env!("CARGO_PKG_VERSION");
    let status_for_store = || -> Value {
        let mut s = cache()
            .try_lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(|| status_value(current));
        s["current"] = json!(current);
        let pending = store.kv_get("pendingRestartVersion").unwrap_or_default();
        if !pending.trim().is_empty() && pending != current {
            s["justUpdated"] = json!({"from": current, "to": pending, "restartRequired": true});
        }
        let rb_path = store.kv_get("updateRollbackPath").unwrap_or_default();
        let rb_ver = store.kv_get("updateRollbackVersion").unwrap_or_default();
        if !rb_path.trim().is_empty() && std::path::Path::new(&rb_path).is_file() {
            s["rollback"] = json!({"ok": true, "version": rb_ver, "reason": null});
        }
        s["config"] = config(&store);
        s["signatureVerified"] = s.get("signatureVerified").cloned().unwrap_or(json!(false));
        s
    };
    match command {
        "update.status" => ok(Ok(status_for_store())),
        "update.config" => ok(Ok(config(&store))),
        "update.saveConfig" => {
            ok((|| {
                let url = input
                    .get("manifestUrl")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if !url.is_empty() {
                    let u = crate::net_guard::validate_url_syntax(&url)?;
                    if u.scheme() != "https"
                        && !u
                            .host_str()
                            .map(|h| h == "127.0.0.1" || h == "localhost")
                            .unwrap_or(false)
                    {
                        return Err("L'URL du manifeste doit être en https://.".into());
                    }
                }
                store.kv_set("updateManifestUrl", &url)?;
                if let Some(pk) = input.get("publicKey").and_then(|v| v.as_str()) {
                    let pk = pk.trim();
                    if !pk.is_empty() {
                        let clean: String = pk.chars().filter(|c| c.is_ascii_hexdigit()).collect();
                        if clean.len() != 64 {
                            return Err("Clé publique Ed25519 invalide (64 caractères hexadécimaux attendus).".into());
                        }
                        store.kv_set("updatePublicKey", &clean.to_lowercase())?;
                    } else if input
                        .get("clearPublicKey")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                    {
                        let _ = store.kv_set("updatePublicKey", "");
                    }
                }
                if let Some(token) = input.get("token").and_then(|v| v.as_str()) {
                    if !token.trim().is_empty() {
                        crate::secrets::set_secret("update:token", token.trim())?;
                    } else if input
                        .get("clearToken")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                    {
                        crate::secrets::delete_secret("update:token");
                    }
                }
                Ok(json!({"config": config(&store)}))
            })())
        }
        "update.check" => ok(check(&app, &store, current).await),
        "update.download" => ok(download(&app, &store, current).await),
        "update.install" => ok(install(&app, &store, current).await),
        "update.openPage" => ok((|| {
            let status = cache()
                .try_lock()
                .ok()
                .and_then(|g| g.clone())
                .unwrap_or_else(|| status_value(current));
            if let Some(url) = status["latest"]["page"]
                .as_str()
                .filter(|u| u.starts_with("http"))
            {
                let _ = open::that(url);
                Ok(json!({"opened": url}))
            } else {
                Err("Aucune page de publication disponible.".into())
            }
        })()),
        "update.cancel" => ok(Ok(status_for_store())),
        "update.dismissJustUpdated" => ok((|| {
            let _ = store.kv_set("pendingRestartVersion", "");
            Ok(status_for_store())
        })()),
        "update.rollback" => ok((|| {
            let path = store.kv_get("updateRollbackPath").unwrap_or_default();
            let ver = store.kv_get("updateRollbackVersion").unwrap_or_default();
            if path.trim().is_empty() || !std::path::Path::new(&path).is_file() {
                return Err("Aucun paquet de retour arrière disponible.".into());
            }
            let out = std::process::Command::new("pkexec")
                .args(["install", "-Dm755", &path, "/usr/bin/wroom"])
                .stdin(Stdio::null())
                .output()
                .map_err(|e| format!("pkexec/install : {e}"))?;
            if !out.status.success() {
                return Err(format!(
                    "Retour arrière échoué : {}",
                    crate::sandbox::truncate_chars(&String::from_utf8_lossy(&out.stderr), 300)
                ));
            }
            let _ = store.kv_set("pendingRestartVersion", "");
            let _ = store.kv_set("updateRollbackPath", "");
            let _ = store.kv_set("updateRollbackVersion", "");
            Ok(json!({"rolledBack": true, "version": ver, "restartRequired": true}))
        })()),
        _ => ok(Err("Commande de mise à jour inconnue.".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison() {
        assert!(is_newer("0.7.0", "0.6.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(!is_newer("0.6.0", "0.6.0"));
        assert!(!is_newer("0.6.0", "0.7.0"));
        assert!(is_newer("0.7.0", "0.7.0-rc1"));
        assert!(!is_newer("0.7.0-rc1", "0.7.0"));
    }

    #[test]
    fn parses_generic_and_github_manifests() {
        let generic = parse_manifest(&json!({"version":"0.7.0","url":"https://x/y.pkg.tar.zst","sha256":"abc","bytes":10,"notes":"hello","page":"https://x"})).unwrap();
        assert_eq!(generic["version"], "0.7.0");
        assert_eq!(generic["sha256"], "abc");
        let gh = parse_manifest(&json!({"tag_name":"v0.8.0","html_url":"https://github.com/actionazero/wroom/releases/tag/v0.8.0","body":"Notes","assets":[
            {"name":"wroom-0.8.0-1-x86_64.pkg.tar.zst","browser_download_url":"https://example.com/w.pkg.tar.zst","size":123,"digest":"sha256:deadbeef"},
            {"name":"Wroom_0.8.0_amd64.deb","browser_download_url":"https://example.com/w.deb","size":124}
        ]})).unwrap();
        assert_eq!(gh["version"], "0.8.0");
        assert!(gh["url"].as_str().unwrap().ends_with(".pkg.tar.zst"));
        assert_eq!(gh["sha256"], "deadbeef");
        assert_eq!(
            gh["page"],
            "https://github.com/actionazero/wroom/releases/tag/v0.8.0"
        );
    }
    #[test]
    fn ed25519_manifest_signature_verifies_and_rejects_tampering() {
        if !crate::sandbox::binary_available("openssl") {
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "wroom-update-sign-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let key = dir.join("key.pem");
        assert!(std::process::Command::new("openssl")
            .args(["genpkey", "-algorithm", "ED25519", "-out"])
            .arg(&key)
            .status()
            .map(|s| s.success())
            .unwrap_or(false));
        let pub_der = std::process::Command::new("openssl")
            .args(["pkey", "-in"])
            .arg(&key)
            .args(["-pubout", "-outform", "DER"])
            .output()
            .unwrap();
        let pub_raw = &pub_der.stdout[pub_der.stdout.len() - 32..];
        let pub_hex = hex::encode(pub_raw);
        let version = "9.9.9";
        let sha = "abcd1234";
        let msg = manifest_signing_payload(version, sha);
        let msg_path = dir.join("msg.bin");
        std::fs::write(&msg_path, &msg).unwrap();
        let sig = std::process::Command::new("openssl")
            .args(["pkeyutl", "-sign", "-inkey"])
            .arg(&key)
            .args(["-rawin", "-in"])
            .arg(&msg_path)
            .output()
            .unwrap();
        assert!(sig.status.success());
        let sig_hex = hex::encode(&sig.stdout);
        assert!(verify_manifest_signature(&pub_hex, version, sha, &sig_hex));
        assert!(!verify_manifest_signature(
            &pub_hex, version, "deadbeef", &sig_hex
        ));
        assert!(!verify_manifest_signature(&pub_hex, "1.0.0", sha, "00"));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[tokio::test]
    async fn local_manifest_file_is_parsed_and_signature_enforced() {
        let dir = std::env::temp_dir().join(format!(
            "wroom-update-local-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let store = AgentStore::new(&dir);
        store.init().unwrap();
        let manifest = dir.join("update-manifest.json");
        std::fs::write(
            &manifest,
            r#"{"version":"9.9.9","url":"file:///tmp/wroom.pkg.tar.zst","sha256":"abc","bytes":10,"notes":"local"}"#,
        )
        .unwrap();
        store
            .kv_set(
                "updateManifestUrl",
                &format!("file://{}", manifest.to_string_lossy()),
            )
            .unwrap();
        let v = fetch_latest(&store).await.unwrap();
        assert_eq!(v["version"], "9.9.9");
        assert_eq!(v["sha256"], "abc");
        // Pinning a key makes unsigned manifests fail verification.
        store.kv_set("updatePublicKey", &"ab".repeat(32)).unwrap();
        assert!(verify_manifest_with_store(&store, &v).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
