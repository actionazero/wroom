//! Headless Chromium automation for the agent over the Chrome DevTools Protocol (CDP).
//! A persistent isolated profile lives in `<data_dir>/browser-profile`.
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::process::Child;
use tokio_tungstenite::tungstenite::Message;

pub const DEFAULT_PORT: u16 = 9333;

struct BrowserState {
    child: Option<Child>,
    port: u16,
}

fn state() -> &'static tokio::sync::Mutex<BrowserState> {
    static STATE: OnceLock<tokio::sync::Mutex<BrowserState>> = OnceLock::new();
    STATE.get_or_init(|| tokio::sync::Mutex::new(BrowserState { child: None, port: DEFAULT_PORT }))
}

pub fn chromium_binary() -> Option<&'static str> {
    for b in ["chromium", "chromium-browser", "google-chrome-stable", "google-chrome"] {
        if crate::sandbox::binary_available(b) {
            return Some(b);
        }
    }
    None
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder().timeout(Duration::from_secs(4)).build().unwrap_or_else(|_| reqwest::Client::new())
}

async fn version_info(port: u16) -> Option<Value> {
    let url = format!("http://127.0.0.1:{port}/json/version");
    let resp = http_client().get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<Value>().await.ok()
}

async fn pages(port: u16) -> Vec<Value> {
    let url = format!("http://127.0.0.1:{port}/json/list");
    match http_client().get(&url).send().await {
        Ok(r) => r.json::<Value>().await.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

async fn page_target(port: u16) -> Result<Value, String> {
    if let Some(p) = pages(port).await.into_iter().find(|p| p.get("type").and_then(|t| t.as_str()) == Some("page") && p.get("webSocketDebuggerUrl").is_some()) {
        return Ok(p);
    }
    let url = format!("http://127.0.0.1:{port}/json/new?about:blank");
    let resp = http_client().put(&url).send().await.map_err(|e| format!("Création d'onglet impossible : {e}"))?;
    let v: Value = resp.json().await.map_err(|e| format!("Création d'onglet invalide : {e}"))?;
    if v.get("webSocketDebuggerUrl").is_some() {
        Ok(v)
    } else {
        Err("Aucun onglet Chromium disponible.".into())
    }
}

async fn cdp_call(port: u16, method: &str, params: Value, timeout_s: u64) -> Result<Value, String> {
    let target = page_target(port).await?;
    let ws_url = target.get("webSocketDebuggerUrl").and_then(|v| v.as_str()).ok_or("Onglet sans WebSocket CDP")?.to_string();
    let (stream, _) = tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(ws_url))
        .await
        .map_err(|_| "Connexion CDP expirée (timeout).".to_string())?
        .map_err(|e| format!("Connexion CDP impossible : {e}"))?;
    let (mut write, mut read) = stream.split();
    write.send(Message::Text(json!({"id": 1, "method": method, "params": params}).to_string().into())).await.map_err(|e| e.to_string())?;
    let fut = async {
        loop {
            match read.next().await {
                Some(Ok(Message::Text(text))) => {
                    let v: Value = serde_json::from_str(&text.to_string()).unwrap_or(Value::Null);
                    if v.get("id").and_then(|i| i.as_i64()) == Some(1) {
                        if let Some(err) = v.get("error") {
                            return Err(format!("CDP erreur : {}", err.get("message").and_then(|m| m.as_str()).unwrap_or("inconnue")));
                        }
                        return Ok(v.get("result").cloned().unwrap_or(Value::Null));
                    }
                }
                Some(Ok(Message::Close(_))) => return Err("Connexion CDP fermée.".into()),
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(format!("Erreur CDP : {e}")),
                None => return Err("Connexion CDP terminée.".into()),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(timeout_s), fut).await.map_err(|_| format!("Commande CDP {method} expirée."))?
}

async fn eval_js(port: u16, expression: &str) -> Result<Value, String> {
    let res = cdp_call(port, "Runtime.evaluate", json!({"expression": expression, "returnByValue": true, "awaitPromise": true}), 20).await?;
    if let Some(ex) = res.pointer("/exceptionDetails") {
        return Err(format!("Erreur JavaScript : {}", ex.get("text").and_then(|t| t.as_str()).unwrap_or("inconnue")));
    }
    Ok(res.pointer("/result/value").cloned().unwrap_or(Value::Null))
}

pub async fn start(data_dir: &Path, port: Option<u16>) -> Result<Value, String> {
    let port = port.unwrap_or(DEFAULT_PORT);
    if let Some(v) = version_info(port).await {
        let mut st = state().lock().await;
        st.port = port;
        return Ok(json!({"running": true, "port": port, "browser": v.get("Browser").cloned().unwrap_or(Value::Null)}));
    }
    let bin = chromium_binary().ok_or_else(|| "Chromium introuvable : installez chromium (pacman -S chromium).".to_string())?;
    let profile: PathBuf = data_dir.join("browser-profile");
    std::fs::create_dir_all(&profile).map_err(|e| format!("Profil navigateur : {e}"))?;
    let child = tokio::process::Command::new(bin)
        .args([
            "--headless=new",
            &format!("--remote-debugging-port={port}"),
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-dev-shm-usage",
            "--disable-gpu",
            "--window-size=1440,1000",
            "--disable-background-networking",
            "--disable-sync",
            "--disable-default-apps",
            "--disable-extensions",
        ])
        .arg(format!("--user-data-dir={}", profile.to_string_lossy()))
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Lancement de Chromium impossible : {e}"))?;
    {
        let mut st = state().lock().await;
        st.child = Some(child);
        st.port = port;
    }
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if let Some(v) = version_info(port).await {
            let _ = page_target(port).await;
            return Ok(json!({"running": true, "port": port, "browser": v.get("Browser").cloned().unwrap_or(Value::Null)}));
        }
    }
    Err("Chromium n'a pas démarré à temps (port CDP indisponible).".into())
}

pub async fn ensure_started(data_dir: &Path) -> Result<u16, String> {
    let port = { state().lock().await.port };
    if version_info(port).await.is_some() {
        return Ok(port);
    }
    let _ = start(data_dir, Some(port)).await?;
    Ok(port)
}

pub async fn stop() {
    let mut st = state().lock().await;
    if let Some(mut child) = st.child.take() {
        let _ = child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
    }
}

/// Synchronous cleanup called on application exit.
pub fn stop_now() {
    if let Ok(mut st) = state().try_lock() {
        if let Some(mut child) = st.child.take() {
            let _ = child.start_kill();
        }
    }
}

pub async fn status(data_dir: &Path) -> Value {
    let port = { state().lock().await.port };
    if let Some(v) = version_info(port).await {
        let page = page_target(port).await.ok();
        let (title, url) = if page.is_some() {
            match eval_js(port, "({title: document.title, url: location.href})").await {
                Ok(v) => (v.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string(), v.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string()),
                Err(_) => (String::new(), String::new()),
            }
        } else {
            (String::new(), String::new())
        };
        json!({
            "running": true, "port": port, "browser": v.get("Browser").cloned().unwrap_or(Value::Null),
            "profileDir": data_dir.join("browser-profile").to_string_lossy().to_string(),
            "title": title, "url": url,
            "binary": chromium_binary(),
        })
    } else {
        json!({
            "running": false, "port": port, "browser": Value::Null,
            "profileDir": data_dir.join("browser-profile").to_string_lossy().to_string(),
            "binary": chromium_binary(),
        })
    }
}

fn valid_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") || trimmed == "about:blank" {
        Ok(trimmed.to_string())
    } else {
        Err("URL refusée : seuls http:// et https:// sont autorisés.".into())
    }
}

pub async fn open(data_dir: &Path, url: &str) -> Result<Value, String> {
    let url = valid_url(url)?;
    let port = ensure_started(data_dir).await?;
    let _ = cdp_call(port, "Page.enable", json!({}), 10).await;
    let res = cdp_call(port, "Page.navigate", json!({"url": url}), 30).await?;
    if let Some(err) = res.get("errorText").and_then(|e| e.as_str()) {
        if !err.is_empty() {
            return Err(format!("Navigation impossible : {err}"));
        }
    }
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(300)).await;
        if let Ok(v) = eval_js(port, "({state: document.readyState, url: location.href, title: document.title})").await {
            if v.get("state").and_then(|s| s.as_str()) == Some("complete") {
                return Ok(json!({"url": v.get("url"), "title": v.get("title")}));
            }
        }
    }
    Ok(json!({"url": url, "title": "", "note": "Délai de chargement dépassé, la page peut encore charger."}))
}

pub async fn read(data_dir: &Path, max_chars: usize) -> Result<Value, String> {
    let port = ensure_started(data_dir).await?;
    let expr = r#"(() => {
      const clean = (t) => (t || '').replace(/[ \t]+/g, ' ').replace(/\n{3,}/g, '\n\n').trim();
      const one = (t) => clean(t).replace(/\s+/g, ' ').slice(0, 140);
      const links = [...document.querySelectorAll('a[href]')].slice(0, 120).map(a => ({ text: one(a.innerText), href: a.href })).filter(l => l.text || l.href);
      const interactive = [...document.querySelectorAll('button, a, input, textarea, select, [role="button"], [contenteditable="true"]')].slice(0, 160).map((el, i) => ({
        i, tag: el.tagName.toLowerCase(), type: el.getAttribute('type') || '',
        text: one(el.innerText || el.getAttribute('aria-label') || el.getAttribute('placeholder') || el.getAttribute('name') || ''),
        id: el.id || '', name: el.getAttribute('name') || ''
      }));
      return { title: document.title, url: location.href, text: clean(document.body ? document.body.innerText : ''), links, interactive };
    })()"#;
    let v = eval_js(port, expr).await?;
    let text = v.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string();
    let max_chars = max_chars.clamp(500, 40000);
    let truncated = crate::sandbox::truncate_chars(&text, max_chars);
    Ok(json!({
        "title": v.get("title"), "url": v.get("url"), "text": truncated,
        "links": v.get("links"), "interactive": v.get("interactive")
    }))
}

pub async fn click(data_dir: &Path, selector: Option<&str>, text: Option<&str>) -> Result<Value, String> {
    let port = ensure_started(data_dir).await?;
    let sel_json = serde_json::to_string(selector.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let text_json = serde_json::to_string(text.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let expr = format!(
        r#"(() => {{
          const sel = {sel_json};
          const wanted = {text_json}.trim().toLowerCase();
          let el = sel ? document.querySelector(sel) : null;
          if (!el && wanted) {{
            const clickable = [...document.querySelectorAll('button, a, [role="button"], input[type="submit"], input[type="button"], label, summary, [onclick]')];
            const visible = clickable.filter(e => {{ const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0; }});
            const label = (e) => ((e.innerText || e.value || e.getAttribute('aria-label') || e.getAttribute('title') || '') + '').trim().toLowerCase();
            el = visible.find(e => label(e) === wanted) || visible.find(e => label(e).includes(wanted)) || null;
            if (!el) {{
              const all = [...document.querySelectorAll('li, div, span, td')].filter(e => {{ const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && label(e).includes(wanted); }});
              el = all.sort((a,b) => a.innerText.length - b.innerText.length)[0] || null;
            }}
          }}
          if (!el) return {{ error: 'Élément introuvable' }};
          el.scrollIntoView({{ block: 'center', inline: 'center' }});
          const r = el.getBoundingClientRect();
          return {{ x: r.left + r.width / 2, y: r.top + r.height / 2, width: r.width, height: r.height, tag: el.tagName.toLowerCase(), text: ((el.innerText || el.value || el.getAttribute('aria-label') || '') + '').trim().slice(0, 120) }};
        }})()"#
    );
    let v = eval_js(port, &expr).await?;
    if let Some(err) = v.get("error").and_then(|e| e.as_str()) {
        return Err(format!("{} (précisez un sélecteur CSS ou un texte visible).", err));
    }
    let x = v.get("x").and_then(|n| n.as_f64()).unwrap_or(0.0);
    let y = v.get("y").and_then(|n| n.as_f64()).unwrap_or(0.0);
    if x <= 0.0 || y <= 0.0 {
        return Err("Élément non visible / cliquable.".into());
    }
    cdp_call(port, "Input.dispatchMouseEvent", json!({"type": "mouseMoved", "x": x, "y": y}), 10).await?;
    cdp_call(port, "Input.dispatchMouseEvent", json!({"type": "mousePressed", "x": x, "y": y, "button": "left", "clickCount": 1}), 10).await?;
    cdp_call(port, "Input.dispatchMouseEvent", json!({"type": "mouseReleased", "x": x, "y": y, "button": "left", "clickCount": 1}), 10).await?;
    tokio::time::sleep(Duration::from_millis(350)).await;
    Ok(json!({"clicked": true, "tag": v.get("tag"), "text": v.get("text"), "x": x, "y": y}))
}

async fn focus_selector(port: u16, selector: Option<&str>) -> Result<(), String> {
    let Some(sel) = selector.filter(|s| !s.trim().is_empty()) else {
        return Ok(());
    };
    let sel_json = serde_json::to_string(sel).unwrap_or_else(|_| "\"\"".into());
    let expr = format!("(() => {{ const el = document.querySelector({sel_json}); if (!el) return false; el.scrollIntoView({{block:'center'}}); el.focus(); return true; }})()");
    let v = eval_js(port, &expr).await?;
    if v.as_bool() == Some(false) {
        return Err(format!("Sélecteur introuvable : {sel}"));
    }
    Ok(())
}

pub async fn type_text(data_dir: &Path, selector: Option<&str>, text: &str, submit: bool) -> Result<Value, String> {
    let port = ensure_started(data_dir).await?;
    focus_selector(port, selector).await?;
    cdp_call(port, "Input.insertText", json!({"text": text}), 15).await?;
    if submit {
        press_key_cdp(port, "enter").await?;
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    Ok(json!({"typed": text.chars().count(), "submitted": submit}))
}

fn key_spec(key: &str) -> Option<(&'static str, &'static str, i64, &'static str)> {
    Some(match key.trim().to_ascii_lowercase().as_str() {
        "enter" | "return" => ("Enter", "Enter", 13, "\r"),
        "tab" => ("Tab", "Tab", 9, ""),
        "esc" | "escape" => ("Escape", "Escape", 27, ""),
        "backspace" => ("Backspace", "Backspace", 8, ""),
        "delete" | "del" => ("Delete", "Delete", 46, ""),
        "space" => (" ", "Space", 32, " "),
        "arrowup" | "up" => ("ArrowUp", "ArrowUp", 38, ""),
        "arrowdown" | "down" => ("ArrowDown", "ArrowDown", 40, ""),
        "arrowleft" | "left" => ("ArrowLeft", "ArrowLeft", 37, ""),
        "arrowright" | "right" => ("ArrowRight", "ArrowRight", 39, ""),
        "home" => ("Home", "Home", 36, ""),
        "end" => ("End", "End", 35, ""),
        "pageup" => ("PageUp", "PageUp", 33, ""),
        "pagedown" => ("PageDown", "PageDown", 34, ""),
        _ => return None,
    })
}

async fn press_key_cdp(port: u16, key: &str) -> Result<(), String> {
    let (k, code, vk, text) = key_spec(key).ok_or_else(|| format!("Touche non prise en charge : {key}"))?;
    let down = json!({"type": "keyDown", "key": k, "code": code, "windowsVirtualKeyCode": vk, "nativeVirtualKeyCode": vk, "text": text});
    cdp_call(port, "Input.dispatchKeyEvent", down, 10).await?;
    let up = json!({"type": "keyUp", "key": k, "code": code, "windowsVirtualKeyCode": vk, "nativeVirtualKeyCode": vk});
    cdp_call(port, "Input.dispatchKeyEvent", up, 10).await?;
    Ok(())
}

pub async fn press_key(data_dir: &Path, key: &str) -> Result<Value, String> {
    let port = ensure_started(data_dir).await?;
    press_key_cdp(port, key).await?;
    Ok(json!({"pressed": key}))
}

pub fn screenshot_path(data_dir: &Path, requested: Option<&str>) -> Result<PathBuf, String> {
    let dir = data_dir.join("screenshots");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Dossier captures : {e}"))?;
    match requested.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(dir.join(format!("browser-{}.png", crate::models::now_ms()))),
        Some(raw) => {
            let p = Path::new(raw);
            if p.is_absolute() {
                Err("Chemin absolu refusé pour les captures navigateur.".into())
            } else {
                let joined = crate::sandbox::safe_join(&dir, raw)?;
                let name = joined.file_name().and_then(|n| n.to_str()).unwrap_or("browser.png");
                let name = if name.ends_with(".png") { name.to_string() } else { format!("{name}.png") };
                Ok(dir.join(name))
            }
        }
    }
}

pub async fn screenshot(data_dir: &Path, requested: Option<&str>) -> Result<Value, String> {
    let port = ensure_started(data_dir).await?;
    let path = screenshot_path(data_dir, requested)?;
    let res = cdp_call(port, "Page.captureScreenshot", json!({"format": "png"}), 30).await?;
    let b64 = res.get("data").and_then(|d| d.as_str()).ok_or("Capture CDP vide")?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|e| format!("Décodage PNG : {e}"))?;
    std::fs::write(&path, bytes).map_err(|e| format!("Écriture capture : {e}"))?;
    Ok(json!({"path": path.to_string_lossy().to_string(), "message": format!("Capture navigateur enregistrée : {}", path.to_string_lossy())}))
}

pub async fn tabs(data_dir: &Path) -> Result<Value, String> {
    let port = ensure_started(data_dir).await?;
    let list = pages(port).await;
    let mut out = Vec::new();
    for p in list {
        if p.get("type").and_then(|t| t.as_str()) == Some("page") {
            out.push(json!({"id": p.get("id"), "title": p.get("title"), "url": p.get("url")}));
        }
    }
    Ok(json!({"tabs": out}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_supported_keys() {
        assert_eq!(key_spec("enter").unwrap().0, "Enter");
        assert_eq!(key_spec("Escape").unwrap().2, 27);
        assert_eq!(key_spec("down").unwrap().1, "ArrowDown");
        assert!(key_spec("f13").is_none());
    }

    #[test]
    fn validates_urls_and_screenshot_paths() {
        assert!(valid_url("https://example.com").is_ok());
        assert!(valid_url("file:///etc/passwd").is_err());
        assert!(valid_url("javascript:alert(1)").is_err());
        let base = std::env::temp_dir().join(format!("wroom-browser-test-{}", std::process::id()));
        let p = screenshot_path(&base, Some("page.png")).unwrap();
        assert_eq!(p, base.join("screenshots").join("page.png"));
        assert!(screenshot_path(&base, Some("../x.png")).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
