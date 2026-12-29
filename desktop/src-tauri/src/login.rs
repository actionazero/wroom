use crate::jobs::emit;
use crate::models::*;
use crate::store::*;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub fn login_label(account_id: &str) -> String {
    format!("login-{}", account_id)
}

fn login_progress(account_id: &str, muse: &str, active: Option<&str>, done: bool) -> Value {
    let vibes = if done { "skipped" } else { "pending" };
    json!({
        "accountId": account_id,
        "steps": [
            {"site": "muse", "state": muse},
            {"site": "vibes", "state": vibes}
        ],
        "active": active,
        "done": done
    })
}

/// Opens the real Muse sign-in page in its own webview window, using a profile folder per account.
pub async fn open_login_window(app: &AppHandle, state: &AppState, account_id: &str, alias: &str) -> Result<(), CmdError> {
    let label = login_label(account_id);
    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.set_focus();
        return Ok(());
    }
    let profile_dir = state.paths.profiles_dir.join(account_id);
    let _ = std::fs::create_dir_all(&profile_dir);
    let title = format!("Đăng nhập Muse — {}", alias);
    let mut builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External("https://muse.ai/".parse().map_err(|_| CmdError::internal("URL không hợp lệ"))?))
        .title(&title)
        .inner_size(520.0, 760.0)
        .data_directory(profile_dir);
    if let Some(p) = app.get_webview_window("main") {
        builder = builder.parent(&p).map_err(|e| CmdError::internal(e.to_string()))?;
    }
    let win = builder.build().map_err(|e| CmdError::internal(format!("Không mở được cửa sổ đăng nhập: {e}")))?;
    let _ = win.set_focus();

    // Background watcher: inject a one-shot session probe; on success the page sets a marker title.
    let app2 = app.clone();
    let aid = account_id.to_string();
    let alias2 = alias.to_string();
    tauri::async_runtime::spawn(async move {
        let js = "fetch('/api/session',{credentials:'include',redirect:'manual'}).then(function(r){return r.status===200?r.json():null;}).then(function(j){if(j&&j.status==='assigned'){document.title='WROOM_SESSION_OK';}}).catch(function(){});";
        let mut logged_in = false;
        for _ in 0..240 {
            tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
            let Some(win) = app2.get_webview_window(&label) else {
                break;
            };
            let t = win.title().unwrap_or_default();
            if t == "WROOM_SESSION_OK" || logged_in {
                logged_in = true;
                break;
            }
            let _ = win.eval(js);
        }
        let state = app2.state::<AppState>();
        let mut events: Vec<EventItem> = Vec::new();
        let mut db = state.db.lock().await;
        let exists = db.accounts.iter().any(|a| a.id == aid);
        let label_ok = if logged_in { "done" } else { "cancelled" };
        if let Some(idx) = db.accounts.iter().position(|a| a.id == aid) {
            if db.accounts[idx].state == "logging_in" {
                if logged_in {
                    db.accounts[idx].state = "ready".into();
                    db.accounts[idx].state_note = None;
                    db.accounts[idx].last_active_at = Some(now_ms());
                } else {
                    db.accounts[idx].state = "new".into();
                }
                let rev = db.rev + 1;
                db.accounts[idx].rev = rev;
                let acc_clone = db.accounts[idx].clone();
                let view = account_view(&db, &acc_clone);
                emit(&mut db, &mut events, "account", view);
            }
        }
        let progress = login_progress(&aid, label_ok, None, true);
        if exists {
            emit(&mut db, &mut events, "login", progress);
        }
        save_db(&state.paths, &db);
        drop(db);
        {
            let mut logins = state.logins.lock().await;
            logins.remove(&aid);
        }
        if let Some(win) = app2.get_webview_window(&label) {
            let _ = win.close();
        }
        if !events.is_empty() {
            let _ = tauri::Emitter::emit(&app2, "muse:events", &events);
        }
        let _ = alias2;
    });
    Ok(())
}

pub async fn close_login_window(app: &AppHandle, account_id: &str) {
    if let Some(win) = app.get_webview_window(&login_label(account_id)) {
        let _ = win.close();
    }
}

pub async fn start_login_progress(state: &AppState, account_id: &str) {
    let mut logins = state.logins.lock().await;
    logins.insert(account_id.to_string(), login_progress(account_id, "active", Some("muse"), false));
}

pub async fn login_progress_state(state: &AppState, account_id: &str) -> Option<Value> {
    let logins = state.logins.lock().await;
    logins.get(account_id).cloned()
}
