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
            "page": v.get("page").cloned().unwrap_or(Value::Null)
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
        "page": v.get("html_url").cloned().unwrap_or(Value::Null)
    }))
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

fn config(store: &AgentStore) -> Value {
    json!({
        "manifestUrl": store.kv_get("updateManifestUrl").unwrap_or_default(),
        "hasToken": crate::secrets::get_secret("update:token").map(|s| !s.is_empty()).unwrap_or(false),
    })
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
            s["latest"] = latest;
            s["available"] = json!(available);
            s["error"] = Value::Null;
            s["installable"] = json!(s["latest"]["url"]
                .as_str()
                .map(|u| u.ends_with(".pkg.tar.zst"))
                .unwrap_or(false));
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
    let u = crate::net_guard::validate_url_syntax(url)?;
    if u.scheme() != "https" {
        return Err("Téléchargement de mise à jour refusé : https requis.".into());
    }
    let file_name = u
        .path_segments()
        .and_then(|p| p.last())
        .filter(|n| !n.is_empty())
        .unwrap_or("wroom-update.bin")
        .to_string();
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
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Téléchargement interrompu : {e}"))?;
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
    match command {
        "update.status" => ok(Ok(status_value(current))),
        "update.config" => ok(Ok(config(&store))),
        "update.saveConfig" => ok((|| {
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
        })()),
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
        "update.cancel" | "update.rollback" | "update.dismissJustUpdated" => {
            ok(Ok(status_value(current)))
        }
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
}
