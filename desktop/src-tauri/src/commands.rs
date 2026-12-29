use crate::api_server;
use crate::jobs::*;
use crate::models::*;
use crate::staff;
use crate::store::*;
use rand::RngCore;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub async fn dispatch(app: AppHandle, state: &AppState, command: &str, input: Value) -> CommandResult {
    if !is_known_command(command) {
        return CommandResult::err("Lệnh không hợp lệ", "unknown_command");
    }
    let mut db = state.db.lock().await;
    let mut events: Vec<EventItem> = Vec::new();
    let res = run(&app, state, &mut db, &mut events, command, &input).await;
    save_db(&state.paths, &db);
    drop(db);
    if !events.is_empty() {
        let _ = app.emit("muse:events", &events);
    }
    match res {
        Ok(v) => CommandResult::ok(v),
        Err(e) => CommandResult::err(e.message, e.code),
    }
}

fn is_known_command(c: &str) -> bool {
    matches!(
        c,
        "app.snapshot" | "app.ping" | "app.markReady" | "app.setRoute" | "app.dismissRecovered" | "app.quit" | "app.quitInfo" | "app.trayExplained" | "app.openUrl"
            | "win.minimize" | "win.maximize" | "win.close"
            | "job.create" | "job.cancel" | "job.retry" | "job.retryNow" | "job.prioritize" | "job.changeAccount" | "job.resolveReview" | "job.get" | "job.query" | "job.stateCounts" | "job.markFailedSeen"
            | "batch.parse" | "batch.pickFile" | "batch.saveDraft" | "batch.start" | "batch.pause" | "batch.resume" | "batch.cancelRemaining" | "batch.retryFailed" | "batch.delete" | "batch.exportCsv" | "batch.openFolder" | "batch.fromAssets"
            | "reference.pick" | "reference.addPath" | "reference.addBytes" | "reference.fromAsset"
            | "account.add" | "account.setMediaWhenStaffed" | "account.rename" | "account.remove" | "account.pause" | "account.resume" | "account.setProxy" | "account.cancelProxyChange" | "account.openLogin" | "account.cancelLogin" | "account.skipLoginStep" | "account.loginCheckNow" | "account.loginState" | "account.showWindow" | "account.checkSession" | "account.previewStart" | "account.previewStop" | "account.takeoverStart" | "account.takeoverEnd" | "account.readQuota" | "account.exitIp" | "account.suggestProxy" | "account.checkVibes" | "account.setVibesEnabled" | "account.acceptVibesIdentity" | "account.setExecution" | "account.probeHttp" | "bridge.checkNow"
            | "chat.create" | "chat.pickAttachment" | "chat.attachPath" | "chat.attachBytes" | "chat.conversation" | "chat.readText"
            | "extend.start" | "chain.get" | "chain.list" | "chain.cancel" | "chain.continue"
            | "proxy.import" | "proxy.pickFile" | "proxy.addDirect" | "proxy.test" | "proxy.testMany" | "proxy.testAll" | "proxy.remove" | "proxy.removeMany" | "proxy.unassign"
            | "library.query" | "library.facets" | "library.reveal" | "library.open" | "library.copyFile" | "library.trash" | "library.favorite" | "library.rescan" | "library.get"
            | "settings.set" | "settings.pickLibraryDir" | "settings.openDataDir" | "diagnostics.export" | "engine.clearUiChanged"
            | "update.status" | "update.check" | "update.download" | "update.cancel" | "update.install" | "update.rollback" | "update.dismissJustUpdated" | "update.openPage"
            | "provider.list" | "provider.save" | "provider.remove" | "provider.test"
            | "api.status" | "api.setEnabled" | "api.setPort" | "api.setAccess" | "api.setNamedTunnel" | "api.clearTunnelToken" | "api.retryTunnel" | "api.setDomain" | "api.domainRetry" | "api.domainCheck" | "api.createKey" | "api.revokeKey" | "api.revokeClient" | "api.dismissConsent" | "api.requestLog" | "api.openDocs"
            | "skill.info" | "skill.install" | "skill.saveZip"
            | "employee.detail" | "employee.create" | "employee.importZip" | "employee.update" | "employee.remove" | "employee.detach" | "employee.sync" | "employee.readFile" | "employee.writeFile" | "employee.restore" | "employee.exportZip" | "employee.previewSwap" | "employee.swap" | "employee.retrySwap" | "employee.undoSwap"
            | "task.list" | "task.detail" | "task.assign" | "task.reply" | "task.rerun" | "task.cancel" | "task.remove"
    )
}

pub fn emit_api_event(db: &mut Db, events: &mut Vec<EventItem>, state: &AppState, error: Option<String>) {
    let listening = state.api_listening.load(std::sync::atomic::Ordering::Relaxed);
    let port = state.api_port_bound.load(std::sync::atomic::Ordering::Relaxed);
    let status = api_status_value(db, listening, port, error);
    emit(db, events, "api", status);
}


fn update_account<F: FnOnce(&mut Account)>(db: &mut Db, events: &mut Vec<EventItem>, id: &str, f: F) -> Result<Value, CmdError> {
    let pos = db.accounts.iter().position(|a| a.id == id).ok_or_else(|| CmdError::not_found("Không còn tài khoản này"))?;
    f(&mut db.accounts[pos]);
    let rev = db.rev + 1;
    db.accounts[pos].rev = rev;
    let acc = db.accounts[pos].clone();
    let v = account_view(db, &acc);
    emit(db, events, "account", v.clone());
    Ok(v)
}

fn find_account_view(db: &Db, id: &str) -> Result<Value, CmdError> {
    let a = db.accounts.iter().find(|a| a.id == id).ok_or_else(|| CmdError::not_found("Không còn tài khoản này"))?;
    Ok(account_view(db, a))
}

async fn run(app: &AppHandle, state: &AppState, db: &mut Db, events: &mut Vec<EventItem>, command: &str, input: &Value) -> Result<Value, CmdError> {
    let paths = &state.paths;
    if command.starts_with("account.") {
        return Err(CmdError::new("Les comptes Muse ne sont plus gérés par Wroom — configurez un fournisseur dans Fournisseurs.", "unavailable"));
    }
    match command {
        // ------------------------------------------------------------ providers
        "provider.list" => Ok(json!(providers_view(db))),
        "provider.save" => cmd_provider_save(db, events, input),
        "provider.remove" => cmd_provider_remove(db, events, input),
        "provider.test" => cmd_provider_test(db, events, input).await,
        // ------------------------------------------------------------ app / window
        "app.snapshot" => {
            let listening = state.api_listening.load(std::sync::atomic::Ordering::Relaxed);
            let port = state.api_port_bound.load(std::sync::atomic::Ordering::Relaxed);
            Ok(build_snapshot(db, paths, listening, port, None))
        }
        "app.ping" => Ok(json!({"t": now_ms()})),
        "app.markReady" => {
            let ms = state.started.elapsed().as_millis() as i64;
            Ok(json!({"processMs": ms, "first": true}))
        }
        "app.setRoute" => {
            let route = get_s(input, "route");
            db.settings.last_route = route;
            let s = serde_json::to_value(&db.settings).unwrap_or(json!({}));
            emit(db, events, "settings", s);
            Ok(Value::Null)
        }
        "app.dismissRecovered" => Ok(Value::Null),
        "app.quit" => {
            let force = get_b(input, "force");
            let running = db.jobs.iter().filter(|j| is_job_running(&j.state)).count() as i64;
            if !force && running > 0 {
                return Ok(json!({"needsConfirm": true, "running": running}));
            }
            let app2 = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(150)).await;
                app2.exit(0);
            });
            Ok(json!({"needsConfirm": false, "running": running}))
        }
        "app.quitInfo" => {
            let running = db.jobs.iter().filter(|j| is_job_running(&j.state)).count() as i64;
            Ok(json!({"running": running}))
        }
        "app.trayExplained" => {
            db.settings.close_to_tray_explained = true;
            let s = serde_json::to_value(&db.settings).unwrap_or(json!({}));
            emit(db, events, "settings", s);
            Ok(Value::Null)
        }
        "app.openUrl" => {
            let url = get_s(input, "url");
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err(CmdError::new("Chỉ mở được liên kết http hoặc https", "validation"));
            }
            let _ = open::that(url);
            Ok(Value::Null)
        }
        "win.minimize" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.minimize();
            }
            Ok(Value::Null)
        }
        "win.maximize" => {
            if let Some(w) = app.get_webview_window("main") {
                if w.is_maximized().unwrap_or(false) {
                    let _ = w.unmaximize();
                } else {
                    let _ = w.maximize();
                }
            }
            Ok(Value::Null)
        }
        "win.close" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.close();
            }
            Ok(Value::Null)
        }

        // ------------------------------------------------------------ settings
        "settings.set" => {
            let key = get_s(input, "key");
            let value = input.get("value").cloned().unwrap_or(Value::Null);
            match key.as_str() {
                "perAccountConcurrency" => {
                    let n = value.as_i64().unwrap_or(1).clamp(1, 8);
                    db.settings.per_account_concurrency = n;
                }
                "globalConcurrency" => {
                    let n = value.as_i64().ok_or_else(|| CmdError::validation("Giá trị cài đặt không hợp lệ"))?;
                    if !(1..=100).contains(&n) {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.global_concurrency = n;
                }
                "preSubmitRetries" => {
                    let n = value.as_i64().unwrap_or(2);
                    if !(0..=2).contains(&n) {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.pre_submit_retries = n;
                }
                "notifications" => db.settings.notifications = value.as_bool().unwrap_or(true),
                "launchAtLogin" => {
                    let on = value.as_bool().ok_or_else(|| CmdError::validation("Giá trị cài đặt không hợp lệ"))?;
                    db.settings.launch_at_login = on;
                }
                "displayMode" => {
                    let v = value.as_str().unwrap_or("auto");
                    if !matches!(v, "auto" | "full" | "light" | "solid") {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.display_mode = v.into();
                }
                "onboardingStep" => {
                    let n = value.as_i64().unwrap_or(0);
                    if !(0..=4).contains(&n) {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.onboarding_step = n;
                }
                "riskAccepted" => db.settings.risk_accepted = value.as_bool().unwrap_or(false),
                "lastRoute" => db.settings.last_route = value.as_str().unwrap_or("/studio").to_string(),
                "closeToTrayExplained" => db.settings.close_to_tray_explained = value.as_bool().unwrap_or(false),
                "extendMaxSteps" => {
                    let n = value.as_i64().unwrap_or(6);
                    if !(1..=60).contains(&n) {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.extend_max_steps = n;
                }
                "bridgeHttpEnabled" => db.settings.bridge_http_enabled = value.as_bool().unwrap_or(true),
                "concurrencyUiPages" => {
                    let n = value.as_i64().unwrap_or(1);
                    if !(1..=8).contains(&n) {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    if n > db.settings.global_concurrency {
                        return Err(CmdError::validation("Số trang giao diện không được lớn hơn tổng việc cùng lúc"));
                    }
                    db.settings.concurrency_ui_pages = n;
                }
                "language" => {
                    let v = value.as_str().unwrap_or("fr");
                    if !matches!(v, "fr" | "en") {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.language = v.into();
                }
                "updateCheck" => db.settings.update_check = value.as_bool().unwrap_or(true),
                _ => return Err(CmdError::validation("Giá trị cài đặt không hợp lệ")),
            }
            let s = serde_json::to_value(&db.settings).unwrap_or(json!({}));
            emit(db, events, "settings", s.clone());
            if key == "bridgeHttpEnabled" {
                emit(db, events, "engine", engine_status(db));
            }
            Ok(s)
        }
        "settings.pickLibraryDir" => {
            let Some(dir) = rfd::FileDialog::new().pick_folder() else { return Ok(Value::Null) };
            let dir_s = dir.to_string_lossy().to_string();
            let probe = dir.join(format!(".wroom-write-test-{}", std::process::id()));
            match fs::write(&probe, b"ok") {
                Ok(_) => {
                    let _ = fs::remove_file(&probe);
                }
                Err(_) => return Err(CmdError::new("Không ghi được vào thư mục này — chọn thư mục khác", "not_writable")),
            }
            db.settings.library_dir = dir_s;
            let s = serde_json::to_value(&db.settings).unwrap_or(json!({}));
            emit(db, events, "settings", s.clone());
            Ok(s)
        }
        "settings.openDataDir" => {
            let _ = open::that(&paths.data_dir);
            Ok(Value::Null)
        }
        "diagnostics.export" => {
            let Some(dest) = rfd::FileDialog::new().set_file_name("Wroom-chan-doan.zip").add_filter("ZIP", &["zip"]).save_file() else { return Ok(Value::Null) };
            let file = fs::File::create(&dest).map_err(|e| CmdError::internal(e.to_string()))?;
            let mut zipw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zipw.start_file("state.json", opts).map_err(|e| CmdError::internal(e.to_string()))?;
            let _ = zipw.write_all(serde_json::to_string_pretty(db).unwrap_or_default().as_bytes());
            if let Ok(rd) = fs::read_dir(&paths.logs_dir) {
                for e in rd.flatten() {
                    if e.path().is_file() {
                        if let Ok(bytes) = fs::read(e.path()) {
                            zipw.start_file(format!("logs/{}", e.file_name().to_string_lossy()), opts).map_err(|err| CmdError::internal(err.to_string()))?;
                            let _ = zipw.write_all(&bytes);
                        }
                    }
                }
            }
            let file = zipw.finish().map_err(|e| CmdError::internal(e.to_string()))?;
            let bytes = file.metadata().map(|m| m.len() as i64).unwrap_or(0);
            Ok(json!({"path": dest.to_string_lossy(), "bytes": bytes}))
        }
        "engine.clearUiChanged" => {
            db.ui_changed_kinds.clear();
            emit(db, events, "engine", engine_status(db));
            Ok(Value::Null)
        }

        // ------------------------------------------------------------ jobs
        "job.create" => cmd_job_create(db, events, input),
        "job.cancel" => cmd_job_cancel(db, events, input),
        "job.retry" => cmd_job_retry(db, events, input),
        "job.retryNow" => cmd_job_retry_now(db, events, input),
        "job.prioritize" => cmd_job_prioritize(db, events, input),
        "job.changeAccount" => cmd_job_change_account(db, events, input),
        "job.resolveReview" => cmd_job_resolve_review(db, events, input),
        "job.get" => cmd_job_get(db, input),
        "job.query" => cmd_job_query(db, input),
        "job.stateCounts" => cmd_job_state_counts(db, input),
        "job.markFailedSeen" => cmd_job_mark_failed_seen(db, events),

        // ------------------------------------------------------------ batches
        "batch.parse" => cmd_batch_parse(db, input),
        "batch.pickFile" => cmd_batch_pick_file(input),
        "batch.saveDraft" => cmd_batch_save_draft(db, events, input),
        "batch.start" => cmd_batch_start(db, events, paths, input),
        "batch.pause" => cmd_batch_pause(db, events, input),
        "batch.resume" => cmd_batch_resume(db, events, input),
        "batch.cancelRemaining" => cmd_batch_cancel_remaining(db, events, input),
        "batch.retryFailed" => cmd_batch_retry_failed(db, events, input),
        "batch.delete" => cmd_batch_delete(db, events, input),
        "batch.exportCsv" => cmd_batch_export_csv(db, input),
        "batch.openFolder" => cmd_batch_open_folder(db, input),
        "batch.fromAssets" => cmd_batch_from_assets(db, events, input),

        // ------------------------------------------------------------ references / chat
        "reference.pick" => cmd_reference_pick(db, paths, input),
        "reference.addPath" => cmd_reference_add_path(db, paths, input),
        "reference.addBytes" => cmd_reference_add_bytes(db, paths, input),
        "reference.fromAsset" => cmd_reference_from_asset(db, paths, input),
        "chat.create" => cmd_chat_create(db, events, input),
        "chat.pickAttachment" => cmd_chat_pick_attachment(db, paths, input),
        "chat.attachPath" => cmd_chat_attach_path(db, paths, input),
        "chat.attachBytes" => cmd_chat_attach_bytes(db, paths, input),
        "chat.conversation" => cmd_chat_conversation(db, input),
        "chat.readText" => cmd_chat_read_text(db, input),

        // ------------------------------------------------------------ extend / chains
        "extend.start" => cmd_extend_start(db, events, input),
        "chain.get" => cmd_chain_get(db, input),
        "chain.list" => cmd_chain_list(db),
        "chain.cancel" => cmd_chain_cancel(db, events, input),
        "chain.continue" => cmd_chain_continue(db, events, input),

        // ------------------------------------------------------------ library
        "library.query" => cmd_library_query(db, input),
        "library.facets" => cmd_library_facets(db),
        "library.reveal" => cmd_library_reveal(db, input),
        "library.open" => cmd_library_open(db, input),
        "library.copyFile" => cmd_library_copy_file(db, input),
        "library.trash" => cmd_library_trash(db, events, input),
        "library.favorite" => cmd_library_favorite(db, events, input),
        "library.rescan" => cmd_library_rescan(db, events),
        "library.get" => cmd_library_get(db, input),

        // ------------------------------------------------------------ proxies
        "proxy.import" => cmd_proxy_import(db, events, &get_s(input, "text")),
        "proxy.pickFile" => {
            let Some(file) = rfd::FileDialog::new().add_filter("Proxy", &["txt"]).pick_file() else { return Ok(Value::Null) };
            let meta = fs::metadata(&file).map_err(|e| CmdError::internal(e.to_string()))?;
            if meta.len() > 1024 * 1024 {
                return Err(CmdError::validation("Tệp lớn hơn 1 MB"));
            }
            let text = fs::read_to_string(&file).map_err(|e| CmdError::internal(e.to_string()))?;
            cmd_proxy_import(db, events, &text)
        }
        "proxy.addDirect" => {
            if let Some(p) = db.proxies.iter().find(|p| p.scheme == "direct") {
                return Ok(serde_json::to_value(p).unwrap_or(json!({})));
            }
            let now = now_ms();
            let rev = db.rev + 1;
            let p = Proxy {
                id: new_id("prx_", 12),
                label: "Trực tiếp (không proxy)".into(),
                scheme: "direct".into(),
                host: "127.0.0.1".into(),
                port: 9,
                secret_ref: None,
                has_auth: false,
                health: "healthy".into(),
                exit_ip_masked: None,
                country: None,
                latency_ms: Some(0),
                last_tested_at: Some(now),
                last_error: None,
                created_at: now,
                rev,
            };
            db.proxies.push(p.clone());
            let pv = serde_json::to_value(&p).unwrap_or(json!({}));
            emit(db, events, "proxy", pv.clone());
            Ok(pv)
        }
        "proxy.test" => {
            let id = get_s(input, "id");
            let p = db.proxies.iter().find(|p| p.id == id).cloned().ok_or_else(|| CmdError::not_found("Không còn proxy này"))?;
            let (health, latency, err) = test_proxy_conn(&p).await;
            let pv = {
                let idx = db.proxies.iter().position(|x| x.id == id).unwrap();
                db.proxies[idx].health = health;
                db.proxies[idx].latency_ms = latency;
                db.proxies[idx].last_tested_at = Some(now_ms());
                db.proxies[idx].last_error = err;
                if db.proxies[idx].scheme == "direct" {
                    db.proxies[idx].exit_ip_masked = Some("direct".into());
                }
                let rev = db.rev + 1;
                db.proxies[idx].rev = rev;
                serde_json::to_value(&db.proxies[idx]).unwrap_or(json!({}))
            };
            emit(db, events, "proxy", pv.clone());
            Ok(pv)
        }
        "proxy.testMany" => {
            let ids = get_strs(input, "ids");
            let mut out = Vec::new();
            for id in ids {
                if let Some(p) = db.proxies.iter().find(|p| p.id == id).cloned() {
                    let pv = test_one_proxy(db, events, &p).await;
                    out.push(pv);
                }
            }
            Ok(json!(out))
        }
        "proxy.testAll" => {
            let ps: Vec<Proxy> = db.proxies.clone();
            let mut out = Vec::new();
            for p in ps {
                let pv = test_one_proxy(db, events, &p).await;
                out.push(pv);
            }
            Ok(json!(out))
        }
        "proxy.remove" => {
            let id = get_s(input, "id");
            db.proxies.retain(|p| p.id != id);
            emit(db, events, "proxy.deleted", json!({"id": id}));
            Ok(Value::Null)
        }
        "proxy.removeMany" => {
            let ids = get_strs(input, "ids");
            for id in ids {
                db.proxies.retain(|p| p.id != id);
                emit(db, events, "proxy.deleted", json!({"id": id}));
            }
            Ok(Value::Null)
        }
        "proxy.unassign" => {
            let id = get_s(input, "id");
            let ids: Vec<String> = db.accounts.iter().filter(|a| a.proxy_id.as_deref() == Some(id.as_str())).map(|a| a.id.clone()).collect();
            for aid in ids {
                let _ = update_account(db, events, &aid, |a| a.proxy_id = None);
            }
            Ok(Value::Null)
        }

        // ------------------------------------------------------------ api
        "api.status" => {
            let listening = state.api_listening.load(std::sync::atomic::Ordering::Relaxed);
            let port = state.api_port_bound.load(std::sync::atomic::Ordering::Relaxed);
            Ok(api_status_value(db, listening, port, None))
        }
        "api.setEnabled" => {
            let enabled = get_b(input, "enabled");
            db.settings.api_enabled = enabled;
            api_server::sync_api_server(app, state, db.settings.api_enabled, db.settings.api_port, &db.settings.api_access).await;
            emit_api_event(db, events, state, None);
            let listening = state.api_listening.load(std::sync::atomic::Ordering::Relaxed);
            let port = state.api_port_bound.load(std::sync::atomic::Ordering::Relaxed);
            Ok(api_status_value(db, listening, port, None))
        }
        "api.setPort" => {
            let port = get_i(input, "port");
            if !(1024..=65535).contains(&port) {
                return Err(CmdError::validation("Cổng phải từ 1024 đến 65535"));
            }
            db.settings.api_port = port as u16;
            api_server::sync_api_server(app, state, db.settings.api_enabled, db.settings.api_port, &db.settings.api_access).await;
            emit_api_event(db, events, state, None);
            let listening = state.api_listening.load(std::sync::atomic::Ordering::Relaxed);
            let bound = state.api_port_bound.load(std::sync::atomic::Ordering::Relaxed);
            Ok(api_status_value(db, listening, bound, None))
        }
        "api.setAccess" => {
            let access = get_s(input, "access");
            match access.as_str() {
                "local" | "lan" => {
                    db.settings.api_access = access;
                    api_server::sync_api_server(app, state, db.settings.api_enabled, db.settings.api_port, &db.settings.api_access).await;
                    emit_api_event(db, events, state, None);
                    let listening = state.api_listening.load(std::sync::atomic::Ordering::Relaxed);
                    let port = state.api_port_bound.load(std::sync::atomic::Ordering::Relaxed);
                    Ok(api_status_value(db, listening, port, None))
                }
                _ => Err(CmdError::new("Đường hầm Cloudflare chưa được hỗ trợ trong bản Rust này", "unavailable")),
            }
        }
        "api.setNamedTunnel" => Err(CmdError::new("Đường hầm Cloudflare chưa được hỗ trợ trong bản Rust này", "unavailable")),
        "api.clearTunnelToken" | "api.retryTunnel" => {
            let listening = state.api_listening.load(std::sync::atomic::Ordering::Relaxed);
            let port = state.api_port_bound.load(std::sync::atomic::Ordering::Relaxed);
            Ok(api_status_value(db, listening, port, None))
        }
        "api.setDomain" => {
            if get_b(input, "enabled") {
                return Err(CmdError::new("Tên miền riêng (Caddy) chưa được hỗ trợ trong bản Rust này", "unavailable"));
            }
            db.settings.api_domain_enabled = false;
            let listening = state.api_listening.load(std::sync::atomic::Ordering::Relaxed);
            let port = state.api_port_bound.load(std::sync::atomic::Ordering::Relaxed);
            let status = api_status_value(db, listening, port, None);
            emit(db, events, "api", status.clone());
            Ok(status)
        }
        "api.domainRetry" | "api.domainCheck" | "api.revokeClient" | "api.dismissConsent" => {
            let listening = state.api_listening.load(std::sync::atomic::Ordering::Relaxed);
            let port = state.api_port_bound.load(std::sync::atomic::Ordering::Relaxed);
            Ok(api_status_value(db, listening, port, None))
        }
        "api.createKey" => cmd_api_create_key(db, events, state, input),
        "api.revokeKey" => {
            let id = get_s(input, "id");
            if let Some(k) = db.api_keys.iter_mut().find(|k| k.id == id) {
                k.revoked_at = Some(now_ms());
            }
            emit_api_event(db, events, state, None);
            let listening = state.api_listening.load(std::sync::atomic::Ordering::Relaxed);
            let port = state.api_port_bound.load(std::sync::atomic::Ordering::Relaxed);
            Ok(api_status_value(db, listening, port, None))
        }
        "api.requestLog" => {
            let limit = input.get("limit").and_then(|v| v.as_i64()).unwrap_or(50).clamp(1, 200) as usize;
            let mut logs: Vec<&ApiRequestRec> = db.api_requests.iter().collect();
            logs.sort_by(|a, b| b.seq.cmp(&a.seq));
            let items: Vec<Value> = logs.into_iter().take(limit).map(|l| serde_json::to_value(l).unwrap_or(json!({}))).collect();
            Ok(json!(items))
        }
        "api.openDocs" => {
            let listening = state.api_listening.load(std::sync::atomic::Ordering::Relaxed);
            if !listening {
                return Err(CmdError::new("API đang tắt", "unavailable"));
            }
            let _ = open::that(format!("http://127.0.0.1:{}/v1/openapi.json", db.settings.api_port));
            Ok(Value::Null)
        }

        // ------------------------------------------------------------ updates (stub)
        "update.status" => Ok(update_status_value(env!("CARGO_PKG_VERSION"))),
        "update.check" => Ok(update_status_value(env!("CARGO_PKG_VERSION"))),
        "update.download" | "update.cancel" | "update.install" | "update.rollback" | "update.dismissJustUpdated" | "update.openPage" => Ok(update_status_value(env!("CARGO_PKG_VERSION"))),

        // ------------------------------------------------------------ skill
        "skill.info" => {
            let home = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
            let target = home.join(".claude").join("skills").join("wroom");
            Ok(json!({"target": target.to_string_lossy(), "exists": target.exists()}))
        }
        "skill.install" => cmd_skill_install(input),
        "skill.saveZip" => cmd_skill_save_zip(),

        // ------------------------------------------------------------ employees & tasks
        "employee.detail" => staff::cmd_employee_detail(db, paths, input),
        "employee.create" => staff::cmd_employee_create(db, events, paths, input),
        "employee.importZip" => staff::cmd_employee_import_zip(db, events, paths, input),
        "employee.update" => staff::cmd_employee_update(db, events, paths, input),
        "employee.remove" => staff::cmd_employee_remove(db, events, paths, input),
        "employee.detach" => staff::cmd_employee_detach(db, events, paths, input),
        "employee.sync" => staff::cmd_employee_sync(db, events, paths, input),
        "employee.readFile" => staff::cmd_employee_read_file(db, paths, input),
        "employee.writeFile" => staff::cmd_employee_write_file(db, events, paths, input),
        "employee.restore" => staff::cmd_employee_restore(db, events, paths, input),
        "employee.exportZip" => staff::cmd_employee_export_zip(db, paths, input),
        "employee.previewSwap" => staff::cmd_employee_preview_swap(db, paths, input),
        "employee.swap" => staff::cmd_employee_swap(db, events, paths, input),
        "employee.retrySwap" => staff::cmd_employee_retry_swap(db, events, input),
        "employee.undoSwap" => staff::cmd_employee_undo_swap(db, events, input),
        "task.list" => staff::cmd_task_list(db, input),
        "task.detail" => staff::cmd_task_detail(db, input),
        "task.assign" => staff::cmd_task_assign(db, events, paths, input),
        "task.reply" => staff::cmd_task_reply(db, events, paths, input),
        "task.rerun" => staff::cmd_task_rerun(db, events, paths, input),
        "task.cancel" => staff::cmd_task_cancel(db, events, input),
        "task.remove" => staff::cmd_task_remove(db, events, input),

        _ => Err(CmdError::new("Lệnh không hợp lệ", "unknown_command")),
    }
}

fn cmd_provider_save(db: &mut Db, events: &mut Vec<EventItem>, input: &Value) -> Result<Value, CmdError> {
    let kind = get_s(input, "kind");
    if !matches!(kind.as_str(), "ollama" | "openrouter" | "openai") {
        return Err(CmdError::validation("Type de fournisseur invalide"));
    }
    let label = get_s(input, "label").trim().to_string();
    if label.is_empty() {
        return Err(CmdError::validation("Nom du fournisseur requis"));
    }
    let base_url = get_s(input, "baseUrl").trim().trim_end_matches('/').to_string();
    if base_url.is_empty() {
        return Err(CmdError::validation("URL de base requise"));
    }
    let enabled = input.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
    let chat_model = input.get("chatModel").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let image_model = input.get("imageModel").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let video_model = input.get("videoModel").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let new_key = input.get("apiKey").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let clear_key = get_b(input, "clearKey");
    let id_opt = get_opt_s(input, "id");
    let rev = db.rev + 1;
    let provider = if let Some(id) = id_opt {
        let p = db.providers.iter_mut().find(|p| p.id == id).ok_or_else(|| CmdError::not_found("Fournisseur introuvable"))?;
        p.kind = kind;
        p.label = label;
        p.base_url = base_url;
        p.chat_model = chat_model;
        p.image_model = image_model;
        p.video_model = video_model;
        p.enabled = enabled;
        if let Some(k) = new_key {
            crate::secrets::set_secret(&p.id, &k).map_err(CmdError::internal)?;
            p.api_key = k;
        }
        if clear_key {
            crate::secrets::delete_secret(&p.id);
            p.api_key.clear();
        }
        p.state = "unknown".into();
        p.last_error = None;
        p.last_check_at = None;
        p.latency_ms = None;
        p.rev = rev;
        p.clone()
    } else {
        let mut id = if kind == "ollama" { "ollama".to_string() } else { new_id("prv_", 10) };
        while db.providers.iter().any(|p| p.id == id) {
            id = new_id("prv_", 10);
        }
        let mut p = Provider::new(&id, &kind, &label, &base_url, &chat_model, &image_model, &video_model);
        if let Some(k) = new_key {
            crate::secrets::set_secret(&p.id, &k).map_err(CmdError::internal)?;
            p.api_key = k;
        }
        p.enabled = enabled;
        p.rev = rev;
        db.providers.push(p.clone());
        p
    };
    emit(db, events, "providers", json!(providers_view(db)));
    emit(db, events, "snapshotCaps", enabled_capabilities(db));
    Ok(provider_view(&provider))
}

fn cmd_provider_remove(db: &mut Db, events: &mut Vec<EventItem>, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    db.providers.retain(|p| p.id != id);
    emit(db, events, "providers", json!(providers_view(db)));
    emit(db, events, "snapshotCaps", enabled_capabilities(db));
    Ok(Value::Null)
}

async fn cmd_provider_test(db: &mut Db, events: &mut Vec<EventItem>, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let p = db.providers.iter().find(|p| p.id == id).cloned().ok_or_else(|| CmdError::not_found("Fournisseur introuvable"))?;
    let (ok, latency, err) = crate::engine::test_provider(&p).await;
    let rev = db.rev + 1;
    let view = if let Some(slot) = db.providers.iter_mut().find(|x| x.id == id) {
        slot.state = if ok { "ready".into() } else { "error".into() };
        slot.last_check_at = Some(now_ms());
        slot.last_error = err;
        slot.latency_ms = latency;
        slot.rev = rev;
        provider_view(slot)
    } else {
        return Err(CmdError::not_found("Fournisseur introuvable"));
    };
    emit(db, events, "providers", json!(providers_view(db)));
    Ok(view)
}

fn cmd_account_add(db: &mut Db, events: &mut Vec<EventItem>, input: &Value) -> Result<Value, CmdError> {
    let alias = get_s(input, "alias").trim().to_string();
    if alias.is_empty() || alias.chars().count() > 32 {
        return Err(CmdError::validation("Tên tài khoản cần 1–32 ký tự"));
    }
    if db.accounts.iter().any(|a| a.alias.to_lowercase() == alias.to_lowercase()) {
        return Err(CmdError::validation("Tên tài khoản đã có"));
    }
    let proxy_id = get_opt_s(input, "proxyId");
    if let Some(pid) = &proxy_id {
        if !db.proxies.iter().any(|p| &p.id == pid) {
            return Err(CmdError::not_found("Không còn proxy này"));
        }
    }
    let avatar = input.get("avatar").and_then(|v| v.as_i64()).unwrap_or(0).clamp(0, 7);
    let mut acc = Account::new(&alias, avatar, proxy_id);
    acc.media_when_staffed = get_b(input, "mediaWhenStaffed");
    let rev = db.rev + 1;
    acc.rev = rev;
    db.accounts.push(acc.clone());
    let v = account_view(db, &acc);
    emit(db, events, "account", v.clone());
    emit(db, events, "snapshotCaps", enabled_capabilities(db));
    Ok(v)
}

async fn test_proxy_conn(p: &Proxy) -> (String, Option<i64>, Option<String>) {
    if p.scheme == "direct" {
        return ("healthy".into(), Some(0), None);
    }
    let addr = format!("{}:{}", p.host, p.port);
    let start = Instant::now();
    match tokio::time::timeout(Duration::from_secs(6), tokio::net::TcpStream::connect(&addr)).await {
        Ok(Ok(_)) => ("healthy".into(), Some(start.elapsed().as_millis() as i64), None),
        Ok(Err(e)) => ("failed".into(), None, Some(format!("Không kết nối được proxy: {e}"))),
        Err(_) => ("failed".into(), None, Some("Hết thời gian kết nối proxy".into())),
    }
}

async fn test_one_proxy(db: &mut Db, events: &mut Vec<EventItem>, p: &Proxy) -> Value {
    let (health, latency, err) = test_proxy_conn(p).await;
    let idx = db.proxies.iter().position(|x| x.id == p.id).unwrap();
    db.proxies[idx].health = health;
    db.proxies[idx].latency_ms = latency;
    db.proxies[idx].last_tested_at = Some(now_ms());
    db.proxies[idx].last_error = err;
    let rev = db.rev + 1;
    db.proxies[idx].rev = rev;
    let pv = serde_json::to_value(&db.proxies[idx]).unwrap_or(json!({}));
    emit(db, events, "proxy", pv.clone());
    pv
}

pub fn parse_proxy_line(raw: &str) -> Result<(String, String, u16, Option<String>, Option<String>), String> {
    let s = raw.trim();
    let mut scheme = "http".to_string();
    let mut rest = s.to_string();
    if let Some(pos) = s.find("://") {
        let sc = s[..pos].to_lowercase();
        match sc.as_str() {
            "socks5h" | "socks5" => scheme = "socks5".into(),
            "http" | "https" => scheme = sc,
            other => return Err(format!("Giao thức “{}” không hỗ trợ (dùng http, https hoặc socks5)", other)),
        }
        rest = s[pos + 3..].trim_end_matches('/').to_string();
    }
    let mut host = String::new();
    let mut port_s = String::new();
    let mut username: Option<String> = None;
    let mut password: Option<String> = None;
    if let Some(at) = rest.rfind('@') {
        let cred = &rest[..at];
        let hp = &rest[at + 1..];
        let Some(ci) = cred.find(':') else { return Err("Thiếu mật khẩu hoặc tên đăng nhập proxy".into()) };
        if ci == 0 {
            return Err("Thiếu mật khẩu hoặc tên đăng nhập proxy".into());
        }
        username = Some(cred[..ci].to_string());
        password = Some(cred[ci + 1..].to_string());
        let parts: Vec<&str> = hp.split(':').collect();
        if parts.len() != 2 {
            return Err("Sai định dạng máy chủ:cổng".into());
        }
        host = parts[0].to_string();
        port_s = parts[1].to_string();
    } else {
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() == 2 {
            host = parts[0].to_string();
            port_s = parts[1].to_string();
        } else if parts.len() >= 4 {
            host = parts[0].to_string();
            port_s = parts[1].to_string();
            username = Some(parts[2].to_string());
            password = Some(parts[3..].join(":"));
        } else {
            return Err("Sai định dạng (cần máy chủ:cổng hoặc máy chủ:cổng:tên:mật khẩu)".into());
        }
    }
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '[' || c == ']' || c == ':') {
        return Err("Máy chủ không hợp lệ".into());
    }
    let port: u16 = port_s.parse().map_err(|_| "Cổng không hợp lệ".to_string())?;
    if port == 0 {
        return Err("Cổng không hợp lệ".into());
    }
    Ok((scheme, host, port, username, password))
}

fn cmd_proxy_import(db: &mut Db, events: &mut Vec<EventItem>, text: &str) -> Result<Value, CmdError> {
    let mut added = 0;
    let mut skipped = 0;
    let mut errors: Vec<Value> = Vec::new();
    let now = now_ms();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match parse_proxy_line(line) {
            Ok((scheme, host, port, user, pass)) => {
                if db.proxies.iter().any(|p| p.host == host && p.port == port) {
                    skipped += 1;
                    continue;
                }
                let has_auth = user.is_some() && pass.is_some();
                let label = format!("{}://{}:{}", scheme, host, port);
                let rev = db.rev + 1;
                let p = Proxy {
                    id: new_id("prx_", 12),
                    label,
                    scheme,
                    host,
                    port,
                    secret_ref: if has_auth { Some(format!("proxy:{}", new_id("sec_", 10))) } else { None },
                    has_auth,
                    health: "untested".into(),
                    exit_ip_masked: None,
                    country: None,
                    latency_ms: None,
                    last_tested_at: None,
                    last_error: None,
                    created_at: now,
                    rev,
                };
                db.proxies.push(p.clone());
                emit(db, events, "proxy", serde_json::to_value(&p).unwrap_or(json!({})));
                added += 1;
            }
            Err(e) => errors.push(json!({"line": i + 1, "error": e})),
        }
    }
    Ok(json!({"added": added, "skipped": skipped, "errors": errors}))
}

fn b62(len: usize) -> String {
    const B62: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut rng = rand::thread_rng();
    let mut out = String::new();
    while out.len() < len {
        let mut buf = [0u8; 1];
        rng.fill_bytes(&mut buf);
        let b = buf[0];
        if b >= 248 {
            continue;
        }
        out.push(B62[(b % 62) as usize] as char);
    }
    out
}

fn cmd_api_create_key(db: &mut Db, events: &mut Vec<EventItem>, state: &AppState, input: &Value) -> Result<Value, CmdError> {
    let name = get_s(input, "name").trim().to_string();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(CmdError::validation("Tên khoá cần 1–40 ký tự"));
    }
    let scope = get_s(input, "scope");
    if !matches!(scope.as_str(), "generate" | "read" | "staff") {
        return Err(CmdError::validation("Quyền khoá không hợp lệ"));
    }
    if db.api_keys.iter().filter(|k| k.revoked_at.is_none()).count() >= 20 {
        return Err(CmdError::validation("Tối đa 20 khoá đang hoạt động"));
    }
    let id = b62(8);
    let mut secret_bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut secret_bytes);
    use base64::Engine;
    let secret = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(secret_bytes);
    let token = format!("{}{}_{}", API_KEY_PREFIX, id, secret);
    let mut h = Sha256::new();
    h.update(token.as_bytes());
    let hash = hex::encode(h.finalize());
    let rec = ApiKeyRec { id: id.clone(), name, scope, token_sha256: hash, created_at: now_ms(), last_used_at: None, revoked_at: None };
    db.api_keys.push(rec.clone());
    emit_api_event(db, events, state, None);
    Ok(json!({"key": api_key_view(&rec), "token": token}))
}

const SKILL_FILES: [(&str, &str); 6] = [
    ("wroom/SKILL.md", include_str!("../../../agent-kit/wroom/SKILL.md")),
    ("wroom/references/setup.md", include_str!("../../../agent-kit/wroom/references/setup.md")),
    ("wroom/references/tools.md", include_str!("../../../agent-kit/wroom/references/tools.md")),
    ("wroom/references/employees.md", include_str!("../../../agent-kit/wroom/references/employees.md")),
    ("wroom/references/workflows.md", include_str!("../../../agent-kit/wroom/references/workflows.md")),
    ("wroom/references/troubleshooting.md", include_str!("../../../agent-kit/wroom/references/troubleshooting.md")),
];

fn cmd_skill_install(input: &Value) -> Result<Value, CmdError> {
    let home = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
    let target = home.join(".claude").join("skills").join("wroom");
    let replace = get_b(input, "replace");
    let exists = target.exists();
    if exists && !replace {
        return Err(CmdError::new("Thư mục skill đã có — chọn Thay thế hoặc Huỷ", "conflict"));
    }
    let parent = target.parent().ok_or_else(|| CmdError::internal("Đường dẫn không hợp lệ"))?;
    let _ = fs::create_dir_all(parent);
    let tag = format!("{}-{}", std::process::id(), new_id("", 6));
    let temp = parent.join(format!(".wroom-new-{}", tag));
    let old = parent.join(format!(".wroom-old-{}", tag));
    let _ = fs::remove_dir_all(&temp);
    let mut out_files = Vec::new();
    for (name, text) in SKILL_FILES {
        let rel = name.strip_prefix("wroom/").unwrap_or(name);
        let dest = temp.join(rel);
        if let Some(p) = dest.parent() {
            fs::create_dir_all(p).map_err(|e| CmdError::new(format!("Không ghi được tệp: {e}"), "io"))?;
        }
        fs::write(&dest, text.as_bytes()).map_err(|e| CmdError::new(format!("Không ghi được tệp: {e}"), "io"))?;
        out_files.push(json!({"path": name, "sha256": sha256_hex(text.as_bytes()), "bytes": text.len()}));
    }
    if exists {
        if fs::rename(&target, &old).is_err() {
            let _ = fs::remove_dir_all(&temp);
            return Err(CmdError::new("Không thay được thư mục skill", "io"));
        }
    }
    if let Err(e) = fs::rename(&temp, &target) {
        if exists {
            let _ = fs::rename(&old, &target);
        }
        let _ = fs::remove_dir_all(&temp);
        return Err(CmdError::new(format!("Không cài được skill: {e}"), "io"));
    }
    let _ = fs::remove_dir_all(&old);
    Ok(json!({"target": target.to_string_lossy(), "files": out_files, "replaced": exists}))
}

fn cmd_skill_save_zip() -> Result<Value, CmdError> {
    let name = format!("wroom-skill-{}.zip", env!("CARGO_PKG_VERSION"));
    let Some(dest) = rfd::FileDialog::new().set_file_name(&name).add_filter("ZIP", &["zip"]).save_file() else { return Ok(Value::Null) };
    let file = fs::File::create(&dest).map_err(|e| CmdError::internal(e.to_string()))?;
    let mut zipw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, text) in SKILL_FILES {
        zipw.start_file(name, opts).map_err(|e| CmdError::internal(e.to_string()))?;
        let _ = zipw.write_all(text.as_bytes());
    }
    let file = zipw.finish().map_err(|e| CmdError::internal(e.to_string()))?;
    let bytes = file.metadata().map(|m| m.len() as i64).unwrap_or(0);
    Ok(json!({"path": dest.to_string_lossy(), "bytes": bytes}))
}

#[allow(dead_code)]
fn _keep_path(_p: &Path) {}
