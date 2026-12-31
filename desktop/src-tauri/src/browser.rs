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
    data_dir: Option<PathBuf>,
    visible: bool,
}

fn state() -> &'static tokio::sync::Mutex<BrowserState> {
    static STATE: OnceLock<tokio::sync::Mutex<BrowserState>> = OnceLock::new();
    STATE.get_or_init(|| {
        tokio::sync::Mutex::new(BrowserState {
            child: None,
            port: DEFAULT_PORT,
            data_dir: None,
            visible: false,
        })
    })
}

fn pid_marker(data_dir: &Path) -> PathBuf {
    data_dir.join("browser.pid")
}

fn pid_alive(pid: i32) -> bool {
    pid > 1 && unsafe { libc::kill(pid, 0) } == 0
}

fn cmdline_has_profile(pid: i32, profile: &Path) -> bool {
    let Ok(raw) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let text = String::from_utf8_lossy(&raw).replace('\0', " ");
    text.contains(&format!("--user-data-dir={}", profile.to_string_lossy()))
}

fn read_marker(data_dir: &Path) -> Option<(i32, u16, bool)> {
    let raw = std::fs::read_to_string(pid_marker(data_dir)).ok()?;
    let mut parts = raw.trim().split(':');
    let pid: i32 = parts.next()?.parse().ok()?;
    let port: u16 = parts.next()?.parse().ok()?;
    let visible = parts
        .next()
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false);
    Some((pid, port, visible))
}

fn write_marker(data_dir: &Path, pid: u32, port: u16, visible: bool) {
    let _ = std::fs::write(
        pid_marker(data_dir),
        format!("{pid}:{port}:{}", if visible { 1 } else { 0 }),
    );
}

fn free_local_port() -> Option<u16> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .ok()
        .and_then(|l| l.local_addr().ok().map(|a| a.port()))
}

fn kill_pid(pid: i32, sig: i32) {
    if pid > 1 {
        unsafe {
            libc::kill(pid, sig);
        }
    }
}

/// Key used to encrypt the persistent Chromium profile at rest (cookies, sessions, cache).
fn profile_key() -> Option<String> {
    match crate::secrets::get_secret_checked("browserProfileKey") {
        Ok(Some(k)) if !k.trim().is_empty() => Some(k),
        Ok(_) => {
            use rand::RngCore;
            let mut raw = [0u8; 32];
            rand::thread_rng().fill_bytes(&mut raw);
            let key = hex::encode(raw);
            if crate::secrets::set_secret("browserProfileKey", &key).is_ok() {
                Some(key)
            } else {
                None
            }
        }
        Err(_) => None,
    }
}

fn collect_profile_files(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>, depth: usize) {
    if depth > 8 || out.len() > 4000 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("Singleton") {
            continue;
        }
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            collect_profile_files(&path, base, out, depth + 1);
        } else if ft.is_file() {
            let rel = path
                .strip_prefix(base)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or(name);
            out.push((rel, path));
        }
    }
}

fn run_openssl_encrypt(
    input: &Path,
    output: &Path,
    key: &str,
    decrypt: bool,
) -> Result<(), String> {
    use std::io::Write;
    let mut args: Vec<String> = vec!["enc".into()];
    if decrypt {
        args.push("-d".into());
    }
    args.extend([
        "-aes-256-cbc".into(),
        "-salt".into(),
        "-pbkdf2".into(),
        "-pass".into(),
        "stdin".into(),
        "-in".into(),
        input.to_string_lossy().to_string(),
        "-out".into(),
        output.to_string_lossy().to_string(),
    ]);
    let mut child = std::process::Command::new("openssl")
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("openssl indisponible : {e}"))?;
    if let Some(mut si) = child.stdin.take() {
        let _ = si.write_all(key.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(crate::sandbox::truncate_chars(
            &String::from_utf8_lossy(&out.stderr),
            200,
        ));
    }
    Ok(())
}

/// Encrypts `<data_dir>/browser-profile` into `browser-profile.enc` (AES-256-CBC via openssl,
/// key in the OS keyring/fallback store) and removes the plaintext profile directory. Returns
/// true when a profile was encrypted.
pub fn encrypt_profile_dir(data_dir: &Path) -> Result<bool, String> {
    let profile = data_dir.join("browser-profile");
    let enc = data_dir.join("browser-profile.enc");
    if !profile.is_dir() {
        return Ok(false);
    }
    if enc.is_file() {
        // Both exist: plaintext is fresher (e.g. crash after writing the archive).
        let _ = std::fs::remove_file(&enc);
    }
    if !crate::sandbox::binary_available("openssl") {
        return Ok(false);
    }
    let Some(key) = profile_key() else {
        return Ok(false);
    };
    let mut files = Vec::new();
    collect_profile_files(&profile, &profile, &mut files, 0);
    if files.is_empty() {
        let _ = std::fs::remove_dir_all(&profile);
        return Ok(false);
    }
    let mut cursor = std::io::Cursor::new(Vec::<u8>::new());
    {
        let mut zw = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (rel, path) in &files {
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            if zw.start_file(rel.as_str(), opts).is_ok() {
                use std::io::Write;
                let _ = zw.write_all(&bytes);
            }
        }
        let _ = zw.finish();
    }
    let tmp_dir =
        std::env::temp_dir().join(format!("wroom-prof-{}", uuid::Uuid::new_v4().simple()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let zip_path = tmp_dir.join("profile.zip");
    let enc_tmp = tmp_dir.join("profile.enc");
    std::fs::write(&zip_path, cursor.into_inner()).map_err(|e| e.to_string())?;
    let res = run_openssl_encrypt(&zip_path, &enc_tmp, &key, false);
    let _ = std::fs::remove_file(&zip_path);
    if let Err(e) = res {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        return Err(format!("Chiffrement du profil navigateur : {e}"));
    }
    std::fs::copy(&enc_tmp, &enc).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&enc, std::fs::Permissions::from_mode(0o600));
    }
    let _ = std::fs::remove_file(&enc_tmp);
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::remove_dir_all(&profile).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Decrypts `browser-profile.enc` back into `browser-profile` before Chromium starts.
pub fn decrypt_profile_dir(data_dir: &Path) -> Result<bool, String> {
    let profile = data_dir.join("browser-profile");
    let enc = data_dir.join("browser-profile.enc");
    if !enc.is_file() {
        return Ok(false);
    }
    if profile.is_dir() {
        // A plaintext profile already exists (crash after partial decrypt); it wins.
        let _ = std::fs::remove_file(&enc);
        return Ok(false);
    }
    let key = profile_key()
        .ok_or("Profil navigateur chiffré : clé indisponible (trousseau verrouillé ?).")?;
    let tmp_dir =
        std::env::temp_dir().join(format!("wroom-prof-{}", uuid::Uuid::new_v4().simple()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let zip_path = tmp_dir.join("profile.zip");
    let res = run_openssl_encrypt(&enc, &zip_path, &key, true);
    if let Err(e) = res {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        return Err(format!("Déchiffrement du profil navigateur : {e}"));
    }
    let file = std::fs::File::open(&zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&profile).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let target = profile.join(rel);
        if entry.is_dir() {
            let _ = std::fs::create_dir_all(&target);
            continue;
        }
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut out = std::fs::File::create(&target).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    }
    let _ = std::fs::remove_file(&enc);
    let _ = std::fs::remove_dir_all(&tmp_dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&profile, std::fs::Permissions::from_mode(0o700));
    }
    Ok(true)
}

/// Kills a browser left over from a previous Wroom crash (marker file + matching profile command line).
pub fn cleanup_orphan(data_dir: &Path) {
    if let Some((pid, _port, _visible)) = read_marker(data_dir) {
        let profile = data_dir.join("browser-profile");
        if pid_alive(pid) && cmdline_has_profile(pid, &profile) {
            kill_pid(pid, libc::SIGTERM);
            std::thread::sleep(std::time::Duration::from_millis(200));
            if pid_alive(pid) {
                kill_pid(pid, libc::SIGKILL);
            }
        }
        let _ = std::fs::remove_file(pid_marker(data_dir));
    }
    let _ = encrypt_profile_dir(data_dir);
}

pub fn chromium_binary() -> Option<&'static str> {
    for b in [
        "chromium",
        "chromium-browser",
        "google-chrome-stable",
        "google-chrome",
    ] {
        if crate::sandbox::binary_available(b) {
            return Some(b);
        }
    }
    None
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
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
        Ok(r) => r
            .json::<Value>()
            .await
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

async fn page_target(port: u16) -> Result<Value, String> {
    if let Some(p) = pages(port).await.into_iter().find(|p| {
        p.get("type").and_then(|t| t.as_str()) == Some("page")
            && p.get("webSocketDebuggerUrl").is_some()
    }) {
        return Ok(p);
    }
    let url = format!("http://127.0.0.1:{port}/json/new?about:blank");
    let resp = http_client()
        .put(&url)
        .send()
        .await
        .map_err(|e| format!("Création d'onglet impossible : {e}"))?;
    let v: Value = resp
        .json()
        .await
        .map_err(|e| format!("Création d'onglet invalide : {e}"))?;
    if v.get("webSocketDebuggerUrl").is_some() {
        Ok(v)
    } else {
        Err("Aucun onglet Chromium disponible.".into())
    }
}

async fn cdp_call(port: u16, method: &str, params: Value, timeout_s: u64) -> Result<Value, String> {
    let target = page_target(port).await?;
    let ws_url = target
        .get("webSocketDebuggerUrl")
        .and_then(|v| v.as_str())
        .ok_or("Onglet sans WebSocket CDP")?
        .to_string();
    let (stream, _) = tokio::time::timeout(
        Duration::from_secs(10),
        tokio_tungstenite::connect_async(ws_url),
    )
    .await
    .map_err(|_| "Connexion CDP expirée (timeout).".to_string())?
    .map_err(|e| format!("Connexion CDP impossible : {e}"))?;
    let (mut write, mut read) = stream.split();
    write
        .send(Message::Text(
            json!({"id": 1, "method": method, "params": params})
                .to_string()
                .into(),
        ))
        .await
        .map_err(|e| e.to_string())?;
    let fut = async {
        loop {
            match read.next().await {
                Some(Ok(Message::Text(text))) => {
                    let v: Value = serde_json::from_str(&text.to_string()).unwrap_or(Value::Null);
                    if v.get("id").and_then(|i| i.as_i64()) == Some(1) {
                        if let Some(err) = v.get("error") {
                            return Err(format!(
                                "CDP erreur : {}",
                                err.get("message")
                                    .and_then(|m| m.as_str())
                                    .unwrap_or("inconnue")
                            ));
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
    tokio::time::timeout(Duration::from_secs(timeout_s), fut)
        .await
        .map_err(|_| format!("Commande CDP {method} expirée."))?
}

async fn eval_js(port: u16, expression: &str) -> Result<Value, String> {
    let res = cdp_call(
        port,
        "Runtime.evaluate",
        json!({"expression": expression, "returnByValue": true, "awaitPromise": true}),
        20,
    )
    .await?;
    if let Some(ex) = res.pointer("/exceptionDetails") {
        return Err(format!(
            "Erreur JavaScript : {}",
            ex.get("text")
                .and_then(|t| t.as_str())
                .unwrap_or("inconnue")
        ));
    }
    Ok(res.pointer("/result/value").cloned().unwrap_or(Value::Null))
}

fn egress_proxy_args(proxy: Option<&str>) -> Vec<String> {
    match proxy.map(str::trim).filter(|p| !p.is_empty()) {
        Some(proxy) => vec![
            format!("--proxy-server={proxy}"),
            "--proxy-bypass-list=<-loopback>".into(),
            "--disable-quic".into(),
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into(),
        ],
        None => Vec::new(),
    }
}

/// Starts (or switches) the driven browser. `visible: None` reuses any running mode; `Some(true)` opens a visible
/// Chromium window the user can take over while the agent keeps controlling it over CDP.
pub async fn start_full(
    data_dir: &Path,
    port: Option<u16>,
    visible: Option<bool>,
    url: Option<&str>,
) -> Result<Value, String> {
    decrypt_profile_dir(data_dir)?;
    let profile: PathBuf = data_dir.join("browser-profile");
    let wants_visible = visible.unwrap_or(false);
    let target_url = match url.map(str::trim).filter(|s| !s.is_empty()) {
        Some(u) => valid_url(u)?,
        None => "about:blank".to_string(),
    };
    // 1. Reuse our own running browser recorded in the marker file.
    if let Some((pid, marker_port, marker_visible)) = read_marker(data_dir) {
        if pid_alive(pid) && cmdline_has_profile(pid, &profile) {
            if let Some(v) = version_info(marker_port).await {
                let mode_matches = visible.is_none() || visible == Some(marker_visible);
                if mode_matches {
                    if let Some(u) = url.map(str::trim).filter(|s| !s.is_empty()) {
                        let safe = valid_url(u)?;
                        let _ =
                            cdp_call(marker_port, "Page.navigate", json!({"url": safe}), 30).await;
                    }
                    let mut st = state().lock().await;
                    st.port = marker_port;
                    st.data_dir = Some(data_dir.to_path_buf());
                    st.visible = marker_visible;
                    return Ok(
                        json!({"running": true, "port": marker_port, "visible": marker_visible, "browser": v.get("Browser").cloned().unwrap_or(Value::Null)}),
                    );
                }
                // Mode change requested: stop the current browser first.
                kill_pid(pid, libc::SIGTERM);
                tokio::time::sleep(Duration::from_millis(300)).await;
                if pid_alive(pid) {
                    kill_pid(pid, libc::SIGKILL);
                }
            }
        }
        // Stale marker or orphan: clean it up before starting.
        if pid_alive(pid) && cmdline_has_profile(pid, &profile) {
            kill_pid(pid, libc::SIGTERM);
            tokio::time::sleep(Duration::from_millis(250)).await;
            if pid_alive(pid) {
                kill_pid(pid, libc::SIGKILL);
            }
        }
        let _ = std::fs::remove_file(pid_marker(data_dir));
    }
    // 2. Never attach to a Chromium we did not launch.
    let requested = port.unwrap_or(DEFAULT_PORT);
    let use_port = if version_info(requested).await.is_some() {
        free_local_port()
            .ok_or_else(|| format!("Port CDP {requested} occupé et aucun port libre trouvé."))?
    } else {
        requested
    };
    let bin = chromium_binary().ok_or_else(|| {
        "Chromium introuvable : installez chromium (pacman -S chromium).".to_string()
    })?;
    std::fs::create_dir_all(&profile).map_err(|e| format!("Profil navigateur : {e}"))?;
    // Send browser downloads to a dedicated Wroom folder so they can be inspected/quarantined.
    let downloads_dir = data_dir.join("downloads");
    let _ = std::fs::create_dir_all(&downloads_dir);
    let prefs_dir = profile.join("Default");
    let _ = std::fs::create_dir_all(&prefs_dir);
    let prefs_path = prefs_dir.join("Preferences");
    let mut prefs: Value = std::fs::read_to_string(&prefs_path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_else(|| json!({}));
    if let Some(obj) = prefs.as_object_mut() {
        let dl = obj
            .entry("download".to_string())
            .or_insert_with(|| json!({}));
        if let Some(dlo) = dl.as_object_mut() {
            dlo.insert(
                "default_directory".into(),
                json!(downloads_dir.to_string_lossy()),
            );
            dlo.insert("prompt_for_download".into(), json!(false));
            dlo.insert("directory_upgrade".into(), json!(true));
        }
    }
    let _ = std::fs::write(
        &prefs_path,
        serde_json::to_string(&prefs).unwrap_or_default(),
    );
    let mut cmd = tokio::process::Command::new(bin);
    if !wants_visible {
        cmd.args([
            "--headless=new",
            "--disable-gpu",
            "--disable-background-networking",
        ]);
    }
    cmd.args([
        &format!("--remote-debugging-port={use_port}"),
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-dev-shm-usage",
        "--window-size=1440,1000",
        "--disable-sync",
        "--disable-default-apps",
        "--disable-extensions",
    ])
    .arg(format!("--user-data-dir={}", profile.to_string_lossy()))
    .arg(&target_url);
    // Force loopback and all agent navigation through the local egress proxy. Disable QUIC
    // and non-proxied WebRTC UDP so Chromium cannot bypass the proxy over UDP.
    cmd.args(egress_proxy_args(crate::egress::proxy_url().as_deref()));
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("Lancement de Chromium impossible : {e}"))?;
    let pid = child.id().unwrap_or(0);
    write_marker(data_dir, pid, use_port, wants_visible);
    {
        let mut st = state().lock().await;
        st.child = Some(child);
        st.port = use_port;
        st.data_dir = Some(data_dir.to_path_buf());
        st.visible = wants_visible;
    }
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if let Some(v) = version_info(use_port).await {
            let _ = page_target(use_port).await;
            return Ok(
                json!({"running": true, "port": use_port, "visible": wants_visible, "browser": v.get("Browser").cloned().unwrap_or(Value::Null)}),
            );
        }
    }
    // Startup failed: terminate the child and clear state so nothing is left behind.
    {
        let mut st = state().lock().await;
        if let Some(mut child) = st.child.take() {
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
        }
        st.port = 0;
    }
    let _ = std::fs::remove_file(pid_marker(data_dir));
    Err("Chromium n'a pas démarré à temps (port CDP indisponible).".into())
}

static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_paused(paused: bool) {
    PAUSED.store(paused, std::sync::atomic::Ordering::SeqCst);
}

pub fn is_paused() -> bool {
    PAUSED.load(std::sync::atomic::Ordering::SeqCst)
}

pub async fn ensure_started(data_dir: &Path) -> Result<u16, String> {
    if is_paused() {
        return Err("Navigateur en pause : prise en main utilisateur en cours. Reprenez l'agent depuis Connecteurs ou l'API (browser.resume).".into());
    }
    let port = { state().lock().await.port };
    let v = start_full(data_dir, Some(port), None, None).await?;
    Ok(v.get("port")
        .and_then(|p| p.as_u64())
        .unwrap_or(port as u64) as u16)
}

pub async fn stop() {
    let mut st = state().lock().await;
    if let Some(mut child) = st.child.take() {
        let _ = child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
    }
    if let Some(dir) = &st.data_dir {
        let _ = std::fs::remove_file(pid_marker(dir));
        let _ = encrypt_profile_dir(dir);
    }
}

/// Synchronous cleanup called on application exit.
pub fn stop_now() {
    if let Ok(mut st) = state().try_lock() {
        if let Some(mut child) = st.child.take() {
            let _ = child.start_kill();
        }
        if let Some(dir) = &st.data_dir {
            let _ = std::fs::remove_file(pid_marker(dir));
            let _ = encrypt_profile_dir(dir);
        }
    }
}

pub async fn status(data_dir: &Path) -> Value {
    let (port, state_visible) = {
        let st = state().lock().await;
        (st.port, st.visible)
    };
    if let Some(v) = version_info(port).await {
        let visible = read_marker(data_dir)
            .map(|(_, _, vis)| vis)
            .unwrap_or(state_visible);
        let page = page_target(port).await.ok();
        let (title, url) = if page.is_some() {
            match eval_js(port, "({title: document.title, url: location.href})").await {
                Ok(v) => (
                    v.get("title")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    v.get("url")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                ),
                Err(_) => (String::new(), String::new()),
            }
        } else {
            (String::new(), String::new())
        };
        json!({
            "running": true,
        "paused": is_paused(), "port": port, "visible": visible, "browser": v.get("Browser").cloned().unwrap_or(Value::Null),
            "profileDir": data_dir.join("browser-profile").to_string_lossy().to_string(),
            "title": title, "url": url,
            "binary": chromium_binary(),
        })
    } else {
        json!({
            "running": false, "port": port, "visible": false, "browser": Value::Null,
            "profileDir": data_dir.join("browser-profile").to_string_lossy().to_string(),
            "binary": chromium_binary(),
            "encryptedAtRest": data_dir.join("browser-profile.enc").is_file(),
        })
    }
}

fn valid_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") || trimmed == "about:blank"
    {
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
        if let Ok(v) = eval_js(
            port,
            "({state: document.readyState, url: location.href, title: document.title})",
        )
        .await
        {
            if v.get("state").and_then(|s| s.as_str()) == Some("complete") {
                return Ok(json!({"url": v.get("url"), "title": v.get("title")}));
            }
        }
    }
    Ok(
        json!({"url": url, "title": "", "note": "Délai de chargement dépassé, la page peut encore charger."}),
    )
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
    let text = v
        .get("text")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .to_string();
    let max_chars = max_chars.clamp(500, 40000);
    let truncated = crate::sandbox::truncate_chars(&text, max_chars);
    Ok(json!({
        "title": v.get("title"), "url": v.get("url"), "text": truncated,
        "links": v.get("links"), "interactive": v.get("interactive")
    }))
}

pub async fn click(
    data_dir: &Path,
    selector: Option<&str>,
    text: Option<&str>,
) -> Result<Value, String> {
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
        return Err(format!(
            "{} (précisez un sélecteur CSS ou un texte visible).",
            err
        ));
    }
    let x = v.get("x").and_then(|n| n.as_f64()).unwrap_or(0.0);
    let y = v.get("y").and_then(|n| n.as_f64()).unwrap_or(0.0);
    if x <= 0.0 || y <= 0.0 {
        return Err("Élément non visible / cliquable.".into());
    }
    cdp_call(
        port,
        "Input.dispatchMouseEvent",
        json!({"type": "mouseMoved", "x": x, "y": y}),
        10,
    )
    .await?;
    cdp_call(
        port,
        "Input.dispatchMouseEvent",
        json!({"type": "mousePressed", "x": x, "y": y, "button": "left", "clickCount": 1}),
        10,
    )
    .await?;
    cdp_call(
        port,
        "Input.dispatchMouseEvent",
        json!({"type": "mouseReleased", "x": x, "y": y, "button": "left", "clickCount": 1}),
        10,
    )
    .await?;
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

pub async fn type_text(
    data_dir: &Path,
    selector: Option<&str>,
    text: &str,
    submit: bool,
) -> Result<Value, String> {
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
    let (k, code, vk, text) =
        key_spec(key).ok_or_else(|| format!("Touche non prise en charge : {key}"))?;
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
                let name = joined
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("browser.png");
                let name = if name.ends_with(".png") {
                    name.to_string()
                } else {
                    format!("{name}.png")
                };
                Ok(dir.join(name))
            }
        }
    }
}

pub async fn screenshot(data_dir: &Path, requested: Option<&str>) -> Result<Value, String> {
    let port = ensure_started(data_dir).await?;
    let path = screenshot_path(data_dir, requested)?;
    let res = cdp_call(port, "Page.captureScreenshot", json!({"format": "png"}), 30).await?;
    let b64 = res
        .get("data")
        .and_then(|d| d.as_str())
        .ok_or("Capture CDP vide")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| format!("Décodage PNG : {e}"))?;
    std::fs::write(&path, bytes).map_err(|e| format!("Écriture capture : {e}"))?;
    Ok(
        json!({"path": path.to_string_lossy().to_string(), "message": format!("Capture navigateur enregistrée : {}", path.to_string_lossy())}),
    )
}

/// Lists browser downloads and moves potentially dangerous files to downloads/quarantine.
pub async fn downloads(data_dir: &Path) -> Result<Value, String> {
    let dir = data_dir.join("downloads");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Dossier téléchargements : {e}"))?;
    let quarantine = dir.join("quarantine");
    let mut items = Vec::new();
    let mut quarantined = 0usize;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if name.ends_with(".crdownload") || name.ends_with(".part") {
                continue;
            }
            let meta = e.metadata().ok();
            let ext = p
                .extension()
                .and_then(|x| x.to_str())
                .unwrap_or("")
                .to_lowercase();
            let dangerous = matches!(
                ext.as_str(),
                "exe"
                    | "bat"
                    | "cmd"
                    | "ps1"
                    | "sh"
                    | "run"
                    | "appimage"
                    | "jar"
                    | "desktop"
                    | "scr"
                    | "msi"
                    | "dll"
                    | "vbs"
                    | "js"
                    | "py"
            );
            let mut is_quarantined = false;
            if dangerous {
                let _ = std::fs::create_dir_all(&quarantine);
                if std::fs::rename(&p, quarantine.join(&name)).is_ok() {
                    is_quarantined = true;
                    quarantined += 1;
                }
            }
            items.push(json!({
                "name": name,
                "bytes": meta.as_ref().map(|m| m.len()).unwrap_or(0),
                "modifiedAt": meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0),
                "quarantined": is_quarantined,
                "dangerous": dangerous
            }));
        }
    }
    items.sort_by(|a, b| {
        b["modifiedAt"]
            .as_i64()
            .unwrap_or(0)
            .cmp(&a["modifiedAt"].as_i64().unwrap_or(0))
    });
    Ok(
        json!({"dir": dir.to_string_lossy(), "quarantineDir": quarantine.to_string_lossy(), "items": items, "quarantined": quarantined}),
    )
}

/// Returns a compact accessibility tree snapshot (role + name) of the current page.
pub async fn snapshot(data_dir: &Path) -> Result<Value, String> {
    let port = ensure_started(data_dir).await?;
    let res = cdp_call(port, "Accessibility.getFullAXTree", json!({}), 20).await?;
    let mut nodes = Vec::new();
    if let Some(arr) = res.get("nodes").and_then(|v| v.as_array()) {
        for n in arr {
            if n.get("ignored").and_then(|v| v.as_bool()) == Some(true) {
                continue;
            }
            let role = n
                .pointer("/role/value")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let name = n
                .pointer("/name/value")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if name.is_empty() || matches!(role, "none" | "generic" | "InlineTextBox") {
                continue;
            }
            nodes.push(json!({"role": role, "name": crate::sandbox::truncate_chars(name, 180)}));
            if nodes.len() >= 200 {
                break;
            }
        }
    }
    Ok(json!({"nodes": nodes, "count": nodes.len()}))
}

/// Captures the current page as PNG only if our browser is already running (used by the PWA live view).
pub async fn live_png(data_dir: &Path) -> Result<Vec<u8>, String> {
    let st = status(data_dir).await;
    if st.get("running").and_then(|v| v.as_bool()) != Some(true) {
        return Err("Navigateur non démarré.".into());
    }
    let port = st.get("port").and_then(|v| v.as_u64()).unwrap_or(0) as u16;
    if port == 0 {
        return Err("Port CDP indisponible.".into());
    }
    let res = cdp_call(port, "Page.captureScreenshot", json!({"format": "png"}), 15).await?;
    let b64 = res
        .get("data")
        .and_then(|d| d.as_str())
        .ok_or("Capture CDP vide")?;
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| format!("Décodage PNG : {e}"))
}

pub async fn scroll(data_dir: &Path, dy: i64) -> Result<Value, String> {
    let port = ensure_started(data_dir).await?;
    let expr = format!("(() => {{ window.scrollBy(0, {dy}); return {{ scrolled: true, y: Math.round(window.scrollY), height: document.body ? document.body.scrollHeight : 0 }}; }})()");
    eval_js(port, &expr).await
}

pub async fn wait_for(
    data_dir: &Path,
    selector: Option<&str>,
    text: Option<&str>,
    timeout_ms: u64,
) -> Result<Value, String> {
    let port = ensure_started(data_dir).await?;
    let timeout = timeout_ms.clamp(250, 30_000);
    let sel_json = serde_json::to_string(selector.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let txt_json = serde_json::to_string(text.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let expr = format!(
        "(() => {{ const sel = {sel_json}; const txt = {txt_json}; if (sel && document.querySelector(sel)) return true; if (txt && document.body && document.body.innerText.toLowerCase().includes(txt.toLowerCase())) return true; return false; }})()"
    );
    let started = std::time::Instant::now();
    loop {
        if eval_js(port, &expr)
            .await
            .unwrap_or(Value::Bool(false))
            .as_bool()
            == Some(true)
        {
            return Ok(json!({"found": true, "waitedMs": started.elapsed().as_millis() as i64}));
        }
        if started.elapsed().as_millis() as u64 >= timeout {
            return Ok(
                json!({"found": false, "timeout": true, "waitedMs": started.elapsed().as_millis() as i64}),
            );
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

pub async fn select_option(data_dir: &Path, selector: &str, value: &str) -> Result<Value, String> {
    let port = ensure_started(data_dir).await?;
    let sel_json = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".into());
    let val_json = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into());
    let expr = format!(
        "(() => {{ const el = document.querySelector({sel_json}); if (!el) return {{ error: 'Élément introuvable' }}; el.focus(); el.value = {val_json}; el.dispatchEvent(new Event('input', {{ bubbles: true }})); el.dispatchEvent(new Event('change', {{ bubbles: true }})); return {{ selected: true, value: el.value, tag: el.tagName.toLowerCase() }}; }})()"
    );
    let v = eval_js(port, &expr).await?;
    if v.get("error").is_some() {
        return Err("Sélecteur introuvable pour la sélection.".into());
    }
    Ok(v)
}

pub async fn new_tab(data_dir: &Path, url: Option<&str>) -> Result<Value, String> {
    let port = ensure_started(data_dir).await?;
    let target = match url.map(str::trim).filter(|s| !s.is_empty()) {
        Some(u) => valid_url(u)?,
        None => "about:blank".to_string(),
    };
    let api = format!(
        "http://127.0.0.1:{port}/json/new?{}",
        crate::connectors::urlencoding_public(&target)
    );
    let resp = http_client()
        .put(&api)
        .send()
        .await
        .map_err(|e| format!("Nouvel onglet : {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Nouvel onglet HTTP {}", resp.status().as_u16()));
    }
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    Ok(json!({"id": v["id"], "url": v["url"], "title": v["title"]}))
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

    #[tokio::test]
    async fn opens_and_reads_local_page_when_chromium_available() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        if chromium_binary().is_none() {
            return;
        }
        let base = std::env::temp_dir().join(format!(
            "wroom-browser-e2e-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            for _ in 0..8 {
                if let Ok((mut s, _)) = listener.accept().await {
                    let mut buf = vec![0u8; 2048];
                    let _ = s.read(&mut buf).await;
                    let body = "<html><head><title>Wroom Test</title></head><body><h1>Bonjour Wroom</h1></body></html>";
                    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
                    let _ = s.write_all(resp.as_bytes()).await;
                }
            }
        });
        // CI runners may ship a Chromium that cannot start headless (sandbox restrictions):
        // skip gracefully in that case, but always exercise the full flow when it starts.
        let Ok(res) = start_full(&base, None, Some(false), None).await else {
            stop().await;
            let _ = std::fs::remove_dir_all(&base);
            return;
        };
        assert_eq!(res["running"], true);
        let opened = open(&base, &format!("http://127.0.0.1:{port}/"))
            .await
            .unwrap();
        assert_eq!(opened["title"], "Wroom Test");
        let page = read(&base, 4000).await.unwrap();
        assert!(page["text"]
            .as_str()
            .unwrap_or("")
            .contains("Bonjour Wroom"));
        stop().await;
        let _ = std::fs::remove_dir_all(&base);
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
    #[test]
    fn egress_proxy_args_force_all_traffic_through_proxy() {
        let args = egress_proxy_args(Some("http://127.0.0.1:4567"));
        assert!(args.contains(&"--proxy-server=http://127.0.0.1:4567".to_string()));
        assert!(args.contains(&"--proxy-bypass-list=<-loopback>".to_string()));
        assert!(args.contains(&"--disable-quic".to_string()));
        assert!(
            args.contains(&"--force-webrtc-ip-handling-policy=disable_non_proxied_udp".to_string())
        );
        assert!(egress_proxy_args(None).is_empty());
        assert!(egress_proxy_args(Some("  ")).is_empty());
    }
    #[tokio::test]
    async fn downloads_quarantine_dangerous_extensions_and_list_safe_files() {
        let base = std::env::temp_dir().join(format!(
            "wroom-browser-downloads-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let dir = base.join("downloads");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("setup.exe"), b"mz").unwrap();
        std::fs::write(dir.join("photo.png"), b"png").unwrap();
        std::fs::write(dir.join("partial.crdownload"), b"x").unwrap();
        let res = downloads(&base).await.unwrap();
        assert_eq!(res["quarantined"], 1);
        let items = res["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert!(items
            .iter()
            .any(|i| i["name"] == "setup.exe" && i["quarantined"] == true));
        assert!(items
            .iter()
            .any(|i| i["name"] == "photo.png" && i["quarantined"] == false));
        assert!(dir.join("quarantine").join("setup.exe").is_file());
        assert!(dir.join("photo.png").is_file());
        assert!(!dir.join("setup.exe").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn browser_profile_is_encrypted_at_rest_and_restored() {
        if !crate::sandbox::binary_available("openssl") {
            return;
        }
        let base = std::env::temp_dir().join(format!(
            "wroom-prof-test-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let prof = base.join("browser-profile");
        std::fs::create_dir_all(prof.join("Default")).unwrap();
        std::fs::write(prof.join("Default/Cookies"), b"session-cookie-secret").unwrap();
        std::fs::write(prof.join("Local State"), b"{}").unwrap();
        // Ensure a key exists in the in-memory test secret store.
        let _ = profile_key().unwrap();
        assert!(encrypt_profile_dir(&base).unwrap());
        assert!(!prof.exists());
        assert!(base.join("browser-profile.enc").is_file());
        let raw = std::fs::read(base.join("browser-profile.enc")).unwrap();
        assert!(!raw.windows(12).any(|w| w == b"session-cook"));
        assert!(decrypt_profile_dir(&base).unwrap());
        assert_eq!(
            std::fs::read(prof.join("Default/Cookies")).unwrap(),
            b"session-cookie-secret"
        );
        assert!(!base.join("browser-profile.enc").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
