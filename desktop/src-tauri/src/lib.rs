mod api_server;
mod commands;
mod computer;
mod jobs;
mod engine;
mod models;
mod secrets;
mod staff;
mod store;

use models::{CommandResult, EventItem};
use serde_json::Value;
use std::borrow::Cow;
use std::time::Duration;
use store::{AppPaths, AppState};
use tauri::http::{Request, Response};
use tauri::{Emitter, Manager, UriSchemeContext};

#[tauri::command]
async fn muse_cmd(app: tauri::AppHandle, state: tauri::State<'_, AppState>, command: String, input: Option<Value>) -> Result<CommandResult, String> {
    let result = commands::dispatch(app, &state, &command, input.unwrap_or_else(|| serde_json::json!({}))).await;
    Ok(result)
}

fn mime_of(name: &str, stored: Option<&str>) -> String {
    if let Some(m) = stored {
        if !m.is_empty() && m != "application/octet-stream" {
            return m.to_string();
        }
    }
    let ext = std::path::Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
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
    Response::builder().status(404).body(Cow::Borrowed(&b"not found"[..])).unwrap()
}

fn serve_bytes(bytes: Vec<u8>, mime: String, range: Option<&str>) -> Response<Cow<'static, [u8]>> {
    let total = bytes.len();
    if let Some(rest) = range.and_then(|r| r.strip_prefix("bytes=")) {
        let (s, e) = rest.split_once('-').unwrap_or((rest, ""));
        if let Ok(start) = s.trim().parse::<usize>() {
            let end = if e.trim().is_empty() { total.saturating_sub(1) } else { e.trim().parse::<usize>().unwrap_or(total.saturating_sub(1)).min(total.saturating_sub(1)) };
            if start < total && start <= end {
                let slice = bytes[start..=end].to_vec();
                return Response::builder()
                    .status(206)
                    .header("Content-Type", mime)
                    .header("Accept-Ranges", "bytes")
                    .header("Content-Range", format!("bytes {}-{}/{}", start, end, total))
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
        .header("Cache-Control", "private, max-age=3600")
        .body(Cow::Owned(bytes))
        .unwrap_or_else(|_| not_found())
}

fn media_protocol<R: tauri::Runtime>(ctx: UriSchemeContext<'_, R>, request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let range = request.headers().get("range").and_then(|v| v.to_str().ok()).map(|s| s.to_string());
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
                    "asset" => db.assets.iter().find(|a| a.id == id).and_then(|a| std::fs::read(&a.path).ok().map(|b| (b, mime_of(&a.path, Some(&a.mime))))),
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
                                    std::fs::read(&a.path).ok().map(|b| (b, mime_of(&a.path, Some(&a.mime))))
                                } else {
                                    None
                                }
                            });
                        }
                        found
                    }
                    "ref" => db.refs.iter().find(|r| r.id == id).and_then(|r| std::fs::read(&r.path).ok().map(|b| (b, mime_of(&r.path, Some(&r.mime))))),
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .register_uri_scheme_protocol("wroom-media", media_protocol)
        .invoke_handler(tauri::generate_handler![muse_cmd])
        .setup(|app| {
            let paths = AppPaths::detect();
            let state = AppState::load(paths);
            app.manage(state);
            engine::spawn_worker(app.handle().clone());
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let state = handle.state::<AppState>();
                let (enabled, port, access) = {
                    let db = state.db.lock().await;
                    (db.settings.api_enabled, db.settings.api_port, db.settings.api_access.clone())
                };
                api_server::sync_api_server(&handle, &state, enabled, port, &access).await;
            });
            // Heartbeat: the renderer treats a gap > 1.5 s as a lost connection (AC-APP-05).
            let hb = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    let batch = vec![EventItem { kind: "heartbeat".into(), payload: Value::Null, rev: 0 }];
                    let _ = hb.emit("muse:events", &batch);
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Wroom");
}
