#![recursion_limit = "512"]
mod agent;
mod agent_db;
mod agent_llm;
mod agent_tools;
mod api_server;
mod browser;
mod commands;
mod computer;
mod connections_vault;
mod connectors;
mod documents;
mod egress;
mod engine;
mod gateway;
mod health;
mod jobs;
mod mcp_client;
mod media;
mod models;
mod net_guard;
mod provenance;
mod publish;
mod push;
mod rag;
mod recovery;
mod sandbox;
mod secrets;
mod sentinel;
mod staff;
mod store;
mod stream;
mod tunnel;
mod update;
mod vault;
mod voice;
mod worker;
mod workspace;

/// Entry point for the isolated connector/secrets worker (`wroom --connector-worker`).
pub fn run_connector_worker() {
    worker::run_worker();
}

use models::{CommandResult, EventItem};
use serde_json::Value;
use std::borrow::Cow;
use std::time::Duration;
use store::{AppPaths, AppState};
use tauri::http::{Request, Response};
use tauri::{Emitter, Manager, UriSchemeContext};

#[tauri::command]
async fn muse_cmd(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    command: String,
    input: Option<Value>,
) -> Result<CommandResult, String> {
    let result = commands::dispatch(
        app,
        &state,
        &command,
        input.unwrap_or_else(|| serde_json::json!({})),
    )
    .await;
    Ok(result)
}

fn mime_of(name: &str, stored: Option<&str>) -> String {
    if let Some(m) = stored {
        if !m.is_empty() && m != "application/octet-stream" {
            return m.to_string();
        }
    }
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
    .to_string()
}

fn not_found() -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(404)
        .body(Cow::Borrowed(&b"not found"[..]))
        .unwrap()
}

fn serve_bytes(bytes: Vec<u8>, mime: String, range: Option<&str>) -> Response<Cow<'static, [u8]>> {
    let total = bytes.len();
    if let Some(rest) = range.and_then(|r| r.strip_prefix("bytes=")) {
        let (s, e) = rest.split_once('-').unwrap_or((rest, ""));
        if let Ok(start) = s.trim().parse::<usize>() {
            let end = if e.trim().is_empty() {
                total.saturating_sub(1)
            } else {
                e.trim()
                    .parse::<usize>()
                    .unwrap_or(total.saturating_sub(1))
                    .min(total.saturating_sub(1))
            };
            if start < total && start <= end {
                let slice = bytes[start..=end].to_vec();
                return Response::builder()
                    .status(206)
                    .header("Content-Type", mime)
                    .header("Accept-Ranges", "bytes")
                    .header(
                        "Content-Range",
                        format!("bytes {}-{}/{}", start, end, total),
                    )
                    .header("Content-Length", slice.len().to_string())
                    .header("Access-Control-Allow-Origin", "*")
                    .body(Cow::Owned(slice))
                    .unwrap_or_else(|_| not_found());
            }
        }
    }
    Response::builder()
        .status(200)
        .header("Content-Type", mime)
        .header("Accept-Ranges", "bytes")
        .header("Content-Length", total.to_string())
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "private, max-age=86400")
        .body(Cow::Owned(bytes))
        .unwrap_or_else(|_| not_found())
}

fn media_protocol<R: tauri::Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
) -> Response<Cow<'static, [u8]>> {
    let range = request
        .headers()
        .get("range")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let is_head = request.method() == tauri::http::Method::HEAD;
    let uri = request.uri();
    let host = uri.host().unwrap_or("").to_string();
    let id = uri.path().trim_start_matches('/').to_string();
    let id = id.split('?').next().unwrap_or("").to_string();
    if id.is_empty() {
        return not_found();
    }
    let state = ctx.app_handle().state::<AppState>();
    let mut tries = 0;
    loop {
        match state.db.try_lock() {
            Ok(db) => {
                let result: Option<(Vec<u8>, String)> = match host.as_str() {
                    "asset" => db.assets.iter().find(|a| a.id == id).and_then(|a| {
                        std::fs::read(&a.path)
                            .ok()
                            .map(|b| (b, mime_of(&a.path, Some(&a.mime))))
                    }),
                    "thumb" => {
                        let thumb_dir = &state.paths.thumbs_dir;
                        let mut found = None;
                        for ext in ["webp", "png", "jpg"] {
                            let p = thumb_dir.join(format!("{}.{}", id, ext));
                            if let Ok(b) = std::fs::read(&p) {
                                found = Some((b, mime_of(&p.to_string_lossy(), None)));
                                break;
                            }
                        }
                        if found.is_none() {
                            found = db.assets.iter().find(|a| a.id == id).and_then(|a| {
                                if a.kind == "image" {
                                    let dest = thumb_dir.join(format!("{}.webp", id));
                                    if let Some(bytes) = crate::media::ensure_image_thumb(
                                        std::path::Path::new(&a.path),
                                        &dest,
                                        480,
                                    ) {
                                        return Some((bytes, "image/webp".to_string()));
                                    }
                                    std::fs::read(&a.path)
                                        .ok()
                                        .map(|b| (b, mime_of(&a.path, Some(&a.mime))))
                                } else {
                                    None
                                }
                            });
                        }
                        found
                    }
                    "ref" => db.refs.iter().find(|r| r.id == id).and_then(|r| {
                        std::fs::read(&r.path)
                            .ok()
                            .map(|b| (b, mime_of(&r.path, Some(&r.mime))))
                    }),
                    _ => None,
                };
                drop(db);
                return match result {
                    Some((bytes, mime)) => {
                        if is_head {
                            let total = bytes.len();
                            Response::builder()
                                .status(200)
                                .header("Content-Type", mime)
                                .header("Accept-Ranges", "bytes")
                                .header("Content-Length", total.to_string())
                                .header("Access-Control-Allow-Origin", "*")
                                .body(Cow::Borrowed(&b""[..]))
                                .unwrap_or_else(|_| not_found())
                        } else {
                            serve_bytes(bytes, mime, range.as_deref())
                        }
                    }
                    None => not_found(),
                };
            }
            Err(_) => {
                tries += 1;
                if tries > 200 {
                    return not_found();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

fn print_help() {
    println!(
        "Wroom {} — studio IA local-first (Tauri 2 + Rust + React)\n\nUSAGE:\n    wroom [OPTIONS]\n\nOPTIONS:\n    -V, --version    Affiche la version et quitte\n    -h, --help       Affiche cette aide et quitte\n        --quit       Arrête l'instance Wroom en cours d'exécution\n        --background Démarre Wroom en arrière-plan (fenêtre masquée, service 24/7)\n        --service-install   Installe et active le service systemd utilisateur Wroom 24/7\n        --service-uninstall Désactive et supprime le service systemd utilisateur\n        --service-status    Affiche l'état du service 24/7\n\nSans option, lance Wroom ou ramène la fenêtre existante au premier plan.",
        env!("CARGO_PKG_VERSION")
    );
}

#[cfg(unix)]
fn ipc_socket_path() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let name = if cfg!(debug_assertions) {
        format!(
            "wroom-{}-dev.sock",
            std::env::var("USER").unwrap_or_else(|_| "user".into())
        )
    } else {
        "wroom.sock".to_string()
    };
    base.join(name)
}

#[cfg(unix)]
fn ipc_send(message: &str) -> bool {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    let Ok(mut stream) = UnixStream::connect(ipc_socket_path()) else {
        return false;
    };
    if stream.write_all(message.as_bytes()).is_err() {
        return false;
    }
    stream.write_all(b"\n").is_ok()
}

#[cfg(unix)]
fn spawn_ipc_listener(handle: tauri::AppHandle) {
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixListener;
    let path = ipc_socket_path();
    // A leftover file from an earlier crash is stale: we already know no live instance answered ipc_send().
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else {
        return;
    };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let Ok(read_stream) = stream.try_clone() else {
                continue;
            };
            let mut reader = BufReader::new(read_stream);
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            match line.trim() {
                "quit" => {
                    let _ = std::fs::remove_file(&path);
                    handle.exit(0);
                    break;
                }
                "show" => {
                    if let Some(window) = handle.get_webview_window("main") {
                        let _ = window.unminimize();
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
                _ => {}
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let boot_started = std::time::Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("Wroom {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }
    let background = args.iter().any(|a| a == "--background");
    if args.iter().any(|a| a == "--service-install") {
        match crate::agent::service_install() {
            Ok(v) => println!("{}", v["message"].as_str().unwrap_or("Service installé.")),
            Err(e) => {
                eprintln!("Erreur service : {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--service-uninstall") {
        match crate::agent::service_uninstall() {
            Ok(v) => println!("{}", v["message"].as_str().unwrap_or("Service désactivé.")),
            Err(e) => {
                eprintln!("Erreur service : {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--service-status") {
        println!("{}", crate::agent::service_status_value());
        return;
    }
    #[cfg(unix)]
    {
        if args.iter().any(|a| a == "--quit") {
            if ipc_send("quit") {
                println!("Wroom arrêté.");
            } else {
                println!("Wroom n'est pas en cours d'exécution.");
            }
            return;
        }
        // Single instance: a second launch brings the existing window to the front and exits.
        if ipc_send("show") {
            return;
        }
    }
    #[cfg(not(unix))]
    if args.iter().any(|a| a == "--quit") {
        println!("L'option --quit est disponible uniquement sous Linux.");
        return;
    }
    tauri::Builder::default()
        .register_uri_scheme_protocol("wroom-media", media_protocol)
        .invoke_handler(tauri::generate_handler![muse_cmd])
        .setup(move |app| {
            #[cfg(unix)]
            spawn_ipc_listener(app.handle().clone());
            let paths = AppPaths::detect();
            if let Err(e) = vault::unlock(&paths.data_dir) {
                eprintln!("Coffre au repos : {e}");
            }
            let state = AppState::load(paths);
            state.startup_ms.store(
                boot_started.elapsed().as_millis() as u64,
                std::sync::atomic::Ordering::Relaxed,
            );
            {
                // Migrate legacy OS keyring entries into the encrypted connections vault once.
                let mut ids: Vec<String> = [
                    "agentDbKey",
                    "workspaceDbKey",
                    "auditHmacKey",
                    "browserProfileKey",
                    "backupPassphrase",
                    "atRestPassphrase",
                    "update:token",
                    "webPushVapidPrivate",
                    "googlePlacesApiKey",
                    "provenanceCertPem",
                    "provenanceKeyPem",
                ]
                .iter()
                .map(|s| s.to_string())
                .collect();
                if let Ok(db) = state.db.try_lock() {
                    ids.extend(db.providers.iter().map(|p| p.id.clone()));
                }
                for row in state.agent.connectors_list(false).unwrap_or_default() {
                    let cid = row["id"].as_str().unwrap_or("");
                    let kind = row["kind"].as_str().unwrap_or("");
                    for field in crate::connectors::secret_fields(kind) {
                        ids.push(crate::connectors::secret_id(cid, field));
                    }
                }
                for server in state.agent.mcp_list().unwrap_or_default() {
                    let sid = server["id"].as_str().unwrap_or("");
                    if !sid.is_empty() {
                        ids.push(crate::mcp_client::headers_secret_id(sid));
                        ids.push(crate::mcp_client::env_secret_id(sid));
                    }
                }
                crate::secrets::migrate_legacy_ids(&ids);
            }
            app.manage(state);
            let dd = app.state::<AppState>().paths.data_dir.clone();
            browser::cleanup_orphan(&dd);
            if let Err(e) = egress::start(&dd) {
                eprintln!("Proxy egress local indisponible : {e}");
            }
            // Initialize the continuous encrypted workspace at startup (migrates legacy workspace/).
            let _ = workspace::workspace_dir(&dd);
            let _ = workspace::sync(&dd);
            workspace::start_watcher(&dd);
            {
                let gw_handle = app.handle().clone();
                let gw_dd = dd.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        let has = {
                            let state = gw_handle.state::<AppState>();
                            state
                                .agent
                                .connectors_list(true)
                                .map(|rows| {
                                    rows.iter().any(|r| {
                                        matches!(r["kind"].as_str(), Some("slack" | "discord"))
                                    })
                                })
                                .unwrap_or(false)
                        };
                        if !has {
                            continue;
                        }
                        if let Ok(v) = crate::worker::gateway_poll(&gw_dd).await {
                            if let Some(arr) = v["events"].as_array() {
                                for ev in arr {
                                    let _ = crate::agent::start_run(&gw_handle, ev).await;
                                }
                            }
                        }
                    }
                });
            }
            {
                let sync_dd = dd.clone();
                std::thread::Builder::new()
                    .name("wroom-ws-sync".into())
                    .spawn(move || loop {
                        std::thread::sleep(Duration::from_millis(1500));
                        if workspace::runtime_dir(&sync_dd).is_dir() {
                            workspace::sync_periodic(&sync_dd);
                        }
                    })
                    .ok();
            }
            engine::spawn_worker(app.handle().clone());
            {
                tauri::async_runtime::spawn(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        crate::worker::supervise_once().await;
                        if crate::connections_vault::tick_auto_lock() {
                            let _ = crate::worker::vault_lock().await;
                        }
                    }
                });
            }
            agent::spawn_scheduler(app.handle().clone());
            update::spawn_checker(app.handle().clone());
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let state = handle.state::<AppState>();
                let (enabled, port, access) = {
                    let db = state.db.lock().await;
                    (
                        db.settings.api_enabled,
                        db.settings.api_port,
                        db.settings.api_access.clone(),
                    )
                };
                api_server::sync_api_server(&handle, &state, enabled, port, &access).await;
            });
            if background {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
            // Heartbeat: the renderer treats a gap > 1.5 s as a lost connection (AC-APP-05).
            let hb = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    let batch = vec![EventItem {
                        kind: "heartbeat".into(),
                        payload: Value::Null,
                        rev: 0,
                    }];
                    let _ = hb.emit("muse:events", &batch);
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Wroom")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                browser::stop_now();
                tunnel::stop_now();
                voice::stop_now();
                let data_dir = app.state::<AppState>().paths.data_dir.clone();
                let _ = workspace::sync(&data_dir);
                workspace::unmount(&data_dir);
                if let Err(e) = vault::lock(&data_dir) {
                    eprintln!("Coffre au repos : {e}");
                }
            }
        });
}
