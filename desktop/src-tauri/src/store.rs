use crate::models::*;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub db_file: PathBuf,
    pub refs_dir: PathBuf,
    pub thumbs_dir: PathBuf,
    pub employees_dir: PathBuf,
    pub profiles_dir: PathBuf,
    pub logs_dir: PathBuf,
}

impl AppPaths {
    pub fn detect() -> Self {
        let base = dirs::data_dir().unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".local/share")
        });
        let data_dir = base.join("wroom");
        AppPaths {
            db_file: data_dir.join("state.json"),
            refs_dir: data_dir.join("refs"),
            thumbs_dir: data_dir.join("thumbs"),
            employees_dir: data_dir.join("employees"),
            profiles_dir: data_dir.join("profiles"),
            logs_dir: data_dir.join("logs"),
            data_dir,
        }
    }

    pub fn ensure(&self) {
        for d in [
            &self.data_dir,
            &self.refs_dir,
            &self.thumbs_dir,
            &self.employees_dir,
            &self.profiles_dir,
            &self.logs_dir,
        ] {
            let _ = fs::create_dir_all(d);
        }
    }

    pub fn default_library_dir() -> String {
        let pics = dirs::picture_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        pics.join("Wroom").to_string_lossy().to_string()
    }

    pub fn employee_files_dir(&self, id: &str) -> PathBuf {
        self.employees_dir.join(id).join("files")
    }

    pub fn employee_snapshots_dir(&self, id: &str) -> PathBuf {
        self.employees_dir.join(id).join("snapshots")
    }
}

pub struct AppState {
    pub db: std::sync::Arc<tokio::sync::Mutex<Db>>,
    pub paths: AppPaths,
    pub api_handle: tokio::sync::Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    pub api_listening: std::sync::atomic::AtomicBool,
    pub api_port_bound: std::sync::atomic::AtomicU16,
    pub pulls: tokio::sync::Mutex<HashMap<String, Value>>,
    pub approvals:
        std::sync::Arc<tokio::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<bool>>>>,
    /// Metadata of pending agent approvals (tool, arguments, createdAt) for remote/mobile UI.
    pub approval_info: std::sync::Arc<tokio::sync::Mutex<HashMap<String, serde_json::Value>>>,
    /// Scoped tool grants: tool name -> expiry timestamp (None = until app exit).
    pub tool_grants: std::sync::Arc<tokio::sync::Mutex<HashMap<String, Option<i64>>>>,
    /// « Pour cette tâche » : identifiant de tâche/exécution -> outils approuvés.
    pub task_grants:
        std::sync::Arc<tokio::sync::Mutex<HashMap<String, std::collections::HashSet<String>>>>,
    /// « Pour ce site » : outil -> domaines approuvés (persistés dans agent.db).
    pub site_grants:
        std::sync::Arc<tokio::sync::Mutex<HashMap<String, std::collections::HashSet<String>>>>,
    pub run_cancels:
        std::sync::Arc<tokio::sync::Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>>,
    pub agent: crate::agent_db::AgentStore,
    pub started: std::time::Instant,
    /// Backend startup duration measured from `run()` to the loaded state (milliseconds).
    pub startup_ms: std::sync::atomic::AtomicU64,
    /// Renderer ready/script/snapshot timings reported by `app.markReady` (milliseconds).
    pub ui_ready_ms: std::sync::atomic::AtomicU64,
    pub ui_script_ms: std::sync::atomic::AtomicU64,
    pub ui_snapshot_ms: std::sync::atomic::AtomicU64,
}

fn copy_tree(src: &Path, dst: &Path) {
    let Ok(rd) = fs::read_dir(src) else { return };
    let _ = fs::create_dir_all(dst);
    for e in rd.flatten() {
        let p = e.path();
        let target = dst.join(e.file_name());
        if p.is_dir() {
            copy_tree(&p, &target);
        } else if let Ok(bytes) = fs::read(&p) {
            let _ = fs::write(&target, bytes);
        }
    }
}

/// Applies a backup staged by `agent.backupRestore` at startup (before state.json/agent.db are loaded).
fn apply_pending_restore(paths: &AppPaths) {
    let pending = paths.data_dir.join("restore-pending");
    if !pending.is_dir() {
        return;
    }
    if let Ok(bytes) = fs::read(pending.join("state.json")) {
        let _ = fs::write(&paths.db_file, bytes);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&paths.db_file, fs::Permissions::from_mode(0o600));
        }
    }
    let agent_db = pending.join("agent.db");
    if agent_db.is_file() {
        let target = paths.data_dir.join("agent.db");
        let _ = fs::copy(&agent_db, &target);
        let _ = fs::remove_file(paths.data_dir.join("agent.db-wal"));
        let _ = fs::remove_file(paths.data_dir.join("agent.db-shm"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o600));
        }
    }
    let pending_ws = pending.join("workspace");
    if pending_ws.is_dir() {
        copy_tree(&pending_ws, &crate::sandbox::workspace_dir(&paths.data_dir));
        let _ = crate::workspace::sync(&paths.data_dir);
    }
    let _ = fs::remove_dir_all(&pending);
}

impl AppState {
    pub fn load(paths: AppPaths) -> Self {
        paths.ensure();
        apply_pending_restore(&paths);
        // Migrate any legacy plain-text API keys from state.json into the OS keyring.
        let raw_text = fs::read_to_string(&paths.db_file).ok();
        let mut migrated = false;
        let mut db = raw_text
            .and_then(|raw| {
                if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if let Some(arr) = v.get_mut("providers").and_then(|p| p.as_array_mut()) {
                        for p in arr.iter_mut() {
                            let id = p
                                .get("id")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string();
                            if let Some(obj) = p.as_object_mut() {
                                if let Some(key) = obj
                                    .remove("apiKey")
                                    .and_then(|k| k.as_str().map(|s| s.to_string()))
                                {
                                    if !key.is_empty() && !id.is_empty() {
                                        let _ = crate::secrets::set_secret(&id, &key);
                                        migrated = true;
                                        let has = obj
                                            .entry("hasKey".to_string())
                                            .or_insert(serde_json::Value::Bool(false));
                                        *has = serde_json::Value::Bool(true);
                                    }
                                }
                            }
                        }
                    }
                    serde_json::from_value::<Db>(v).ok()
                } else {
                    None
                }
            })
            .unwrap_or_else(|| {
                let mut d = Db::new(AppPaths::default_library_dir());
                d.rev = 1;
                d
            });
        if migrated {
            for p in db.providers.iter_mut() {
                if let Some(k) = crate::secrets::get_secret(&p.id) {
                    p.api_key = k;
                }
            }
            save_db(&paths, &db);
        }
        if db.settings.library_dir.is_empty() {
            db.settings.library_dir = AppPaths::default_library_dir();
        }
        if !matches!(db.settings.language.as_str(), "fr" | "en") {
            db.settings.language = "fr".into();
        }
        if db.settings.global_concurrency > 8 {
            db.settings.global_concurrency = 8;
        }
        if db.settings.global_concurrency < 1 {
            db.settings.global_concurrency = 1;
        }
        if !matches!(db.settings.computer_scope.as_str(), "ask" | "always") {
            db.settings.computer_scope = "ask".into();
        }
        if seed_providers(&mut db) {
            save_db(&paths, &db);
        }
        for p in db.providers.iter_mut() {
            if p.api_key.is_empty() {
                if let Some(k) = crate::secrets::get_secret(&p.id) {
                    p.api_key = k;
                }
            }
        }
        let _ = fs::create_dir_all(&db.settings.library_dir);
        // Headless/VPS/Docker bootstrap through environment variables (optional; local-first default unchanged).
        let mut env_changed = false;
        if matches!(
            std::env::var("WROOM_API_ENABLED").ok().as_deref(),
            Some("1" | "true" | "TRUE")
        ) {
            db.settings.api_enabled = true;
            db.settings.onboarding_step = 4;
            db.settings.risk_accepted = true;
            env_changed = true;
        }
        if let Ok(port) = std::env::var("WROOM_API_PORT")
            .unwrap_or_default()
            .parse::<u16>()
        {
            if (1024..=65535).contains(&port) {
                db.settings.api_port = port;
                env_changed = true;
            }
        }
        if std::env::var("WROOM_API_ACCESS").ok().as_deref() == Some("lan") {
            db.settings.api_access = "lan".into();
            env_changed = true;
        }
        if let Ok(key) = std::env::var("WROOM_BOOTSTRAP_API_KEY") {
            let key = key.trim();
            if key.starts_with("wsk_") && !db.api_keys.iter().any(|k| k.name == "bootstrap") {
                let mut h = Sha256::new();
                h.update(key.as_bytes());
                db.api_keys.push(ApiKeyRec {
                    id: "bootstrap".into(),
                    name: "bootstrap".into(),
                    scope: "staff".into(),
                    token_sha256: hex::encode(h.finalize()),
                    created_at: now_ms(),
                    last_used_at: None,
                    revoked_at: None,
                });
                env_changed = true;
            }
        }
        if env_changed {
            save_db(&paths, &db);
        }
        let agent = crate::agent_db::AgentStore::new(&paths.data_dir);
        if let Err(init_err) = agent.init() {
            // Auto-repair: if the encrypted DB is unreadable/corrupt, try the newest verified backup.
            match crate::agent::auto_repair_agent_db(&paths.data_dir) {
                Ok(info) => {
                    if agent.init().is_ok() {
                        agent.audit_add(
                            None,
                            None,
                            "maintenance",
                            Some("autoRepair"),
                            None,
                            Some("automatic"),
                            "ok",
                            Some(&format!(
                                "Base agent.db réparée depuis une sauvegarde : {info}"
                            )),
                            None,
                        );
                    }
                }
                Err(e) => {
                    eprintln!("Base agent.db illisible ({init_err}) ; réparation automatique impossible : {e}");
                }
            }
        }
        let site_grants = agent
            .kv_get("approvalSiteGrants")
            .and_then(|raw| serde_json::from_str::<HashMap<String, Vec<String>>>(&raw).ok())
            .map(|m| {
                m.into_iter()
                    .map(|(tool, sites)| (tool, sites.into_iter().collect()))
                    .collect::<HashMap<String, std::collections::HashSet<String>>>()
            })
            .unwrap_or_default();
        AppState {
            db: std::sync::Arc::new(tokio::sync::Mutex::new(db)),
            paths,
            api_handle: tokio::sync::Mutex::new(None),
            api_listening: std::sync::atomic::AtomicBool::new(false),
            api_port_bound: std::sync::atomic::AtomicU16::new(0),
            pulls: tokio::sync::Mutex::new(HashMap::new()),
            approvals: std::sync::Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            approval_info: std::sync::Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            tool_grants: std::sync::Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            task_grants: std::sync::Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            site_grants: std::sync::Arc::new(tokio::sync::Mutex::new(site_grants)),
            run_cancels: std::sync::Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            agent,
            started: std::time::Instant::now(),
            startup_ms: std::sync::atomic::AtomicU64::new(0),
            ui_ready_ms: std::sync::atomic::AtomicU64::new(0),
            ui_script_ms: std::sync::atomic::AtomicU64::new(0),
            ui_snapshot_ms: std::sync::atomic::AtomicU64::new(0),
        }
    }
}

pub fn save_db(paths: &AppPaths, db: &Db) {
    if let Ok(s) = serde_json::to_string(db) {
        let tmp = paths.db_file.with_extension("json.tmp");
        if fs::write(&tmp, s).is_ok() {
            let _ = fs::rename(&tmp, &paths.db_file);
        }
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

// ---------------------------------------------------------------- views

pub fn account_view(db: &Db, a: &Account) -> Value {
    let mut v = serde_json::to_value(a).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        let active_job = db
            .jobs
            .iter()
            .find(|j| j.account_id.as_deref() == Some(a.id.as_str()) && is_job_running(&j.state));
        o.insert(
            "currentJobId".into(),
            json!(active_job.map(|j| j.id.clone())),
        );
        o.insert("currentSite".into(), json!(active_job.map(|_| "muse")));
        o.insert("quotaReading".into(), json!(false));
        o.insert("profileLoading".into(), json!(false));
        let active_path = if a.exec_mode == "ui" {
            "ui"
        } else if a.exec_mode == "auto" || a.exec_mode == "http" {
            "http"
        } else {
            "none"
        };
        let http_state = if a.exec_mode == "ui" {
            "off"
        } else {
            "unknown"
        };
        o.insert(
            "execution".into(),
            json!({
                "mode": a.exec_mode,
                "activePath": active_path,
                "httpState": http_state,
                "reason": if a.exec_mode == "ui" { Some("mode_ui") } else { None::<&str> },
                "since": null,
                "nextProbeAt": null,
                "runningHttp": 0,
                "runningUi": 0,
                "maxConcurrent": a.max_concurrent,
                "uiMaxConcurrent": a.ui_max_concurrent,
                "probing": false,
                "failCount": 0
            }),
        );
        if o.get("vibes").map(|x| x.is_null()).unwrap_or(true) {
            o.insert("vibes".into(), default_vibes());
        }
    }
    v
}

pub fn default_vibes() -> Value {
    json!({
        "enabled": false, "status": "off", "statusUntil": null, "note": null,
        "identityMasked": null, "hasIdentity": false, "pendingIdentityMasked": null, "checkedAt": null
    })
}

pub fn is_job_running(state: &str) -> bool {
    matches!(
        state,
        "preparing"
            | "submitting"
            | "submitted"
            | "generating"
            | "downloading"
            | "download_retry"
            | "retry_wait"
    )
}

pub fn is_job_terminal(state: &str) -> bool {
    matches!(state, "completed" | "failed" | "cancelled")
}

pub fn batch_counts(db: &Db, batch_id: &str) -> BatchCounts {
    let jobs: Vec<&Job> = db
        .jobs
        .iter()
        .filter(|j| j.batch_id.as_deref() == Some(batch_id))
        .collect();
    let mut c = BatchCounts::default();
    c.total = jobs.len() as i64;
    for j in &jobs {
        match j.state.as_str() {
            "completed" => c.completed += 1,
            "failed" => c.failed += 1,
            "cancelled" => c.cancelled += 1,
            "needs_review" => c.review += 1,
            "queued" | "held" => c.waiting += 1,
            _ => c.running += 1,
        }
    }
    c
}

pub fn batch_view(db: &Db, b: &Batch) -> Value {
    let mut v = serde_json::to_value(b).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert(
            "counts".into(),
            serde_json::to_value(batch_counts(db, &b.id)).unwrap_or(json!({})),
        );
    }
    v
}

pub fn seed_providers(db: &mut Db) -> bool {
    if db.providers_seeded {
        return false;
    }
    db.providers_seeded = true;
    if db.providers.is_empty() {
        db.providers = vec![
            Provider::new(
                "ollama",
                "ollama",
                "Ollama (local)",
                "http://127.0.0.1:11434",
                "gemma4:e2b",
                "",
                "",
            ),
            Provider::new(
                "openrouter",
                "openrouter",
                "OpenRouter",
                "https://openrouter.ai/api/v1",
                "google/gemini-3.5-flash-lite",
                "google/gemini-3.1-flash-image",
                "meta/muse-video-2",
            ),
            Provider::new(
                "deepseek",
                "openai",
                "DeepSeek",
                "https://api.deepseek.com",
                "deepseek-flash",
                "",
                "",
            ),
            Provider::new(
                "nvidia",
                "openai",
                "NVIDIA NIM",
                "https://integrate.api.nvidia.com/v1",
                "minimaxai/minimax-m3.1-flash",
                "",
                "",
            ),
        ];
    }
    true
}

pub fn provider_view(p: &Provider) -> Value {
    let key_hint = if p.api_key.is_empty() {
        None
    } else {
        let chars: Vec<char> = p.api_key.chars().collect();
        let tail: String = chars[chars.len().saturating_sub(4)..].iter().collect();
        Some(format!("…{}", tail))
    };
    json!({
        "id": p.id,
        "kind": p.kind,
        "label": p.label,
        "baseUrl": p.base_url,
        "hasKey": !p.api_key.is_empty(),
        "keyHint": key_hint,
        "chatModel": p.chat_model,
        "imageModel": p.image_model,
        "videoModel": p.video_model,
        "forceModels": p.force_models,
        "availableModels": p.available_models,
        "modelsCheckedAt": p.models_checked_at,
        "modelsError": p.models_error,
        "enabled": p.enabled,
        "state": p.state,
        "lastCheckAt": p.last_check_at,
        "lastError": p.last_error,
        "latencyMs": p.latency_ms,
        "rev": p.rev
    })
}

pub fn providers_view(db: &Db) -> Vec<Value> {
    db.providers.iter().map(provider_view).collect()
}

pub fn provider_can_chat(p: &Provider) -> bool {
    p.enabled && !p.chat_model.is_empty() && (p.kind == "ollama" || !p.api_key.is_empty())
}

pub fn provider_can_image(p: &Provider) -> bool {
    p.enabled && p.kind != "ollama" && !p.api_key.is_empty() && !p.image_model.is_empty()
}

pub fn provider_can_video(p: &Provider) -> bool {
    p.enabled && p.kind != "ollama" && !p.api_key.is_empty() && !p.video_model.is_empty()
}

pub fn enabled_capabilities(db: &Db) -> Value {
    let has_chat = db.providers.iter().any(provider_can_chat);
    let has_image = db.providers.iter().any(provider_can_image);
    let has_video = db.providers.iter().any(provider_can_video);
    json!({
        "image.text": has_image,
        "image.reference": has_image,
        "video.text": has_video,
        "video.reference": has_video,
        "chat.text": has_chat,
        "muse.video.extend": false,
        "vibes.video.text": false,
        "vibes.video.reference": false,
        "vibes.video.extend": false
    })
}

pub fn job_public(j: &Job) -> Value {
    serde_json::to_value(j).unwrap_or_else(|_| json!({}))
}

#[allow(dead_code)]
pub fn job_detail_value(db: &Db, j: &Job) -> Value {
    let mut v = job_public(j);
    if let Some(o) = v.as_object_mut() {
        let assets: Vec<Value> = db
            .assets
            .iter()
            .filter(|a| a.job_id == j.id && a.trashed_at.is_none())
            .map(|a| serde_json::to_value(a).unwrap_or(json!({})))
            .collect();
        o.insert("assets".into(), Value::Array(assets));
        let refs: Vec<Value> = db
            .refs
            .iter()
            .filter(|r| j.reference_ids.contains(&r.id))
            .map(|r| ref_view(r, None, None))
            .collect();
        o.insert("references".into(), Value::Array(refs));
    }
    v
}

pub fn ref_view(r: &ReferenceRec, name: Option<String>, duration_ms: Option<i64>) -> Value {
    let mut v = serde_json::to_value(r).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert("url".into(), json!(format!("wroom-media://ref/{}", r.id)));
        o.insert(
            "name".into(),
            json!(name
                .or_else(|| r.filename.clone())
                .unwrap_or_else(|| Path::new(&r.path)
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default())),
        );
        o.insert("durationMs".into(), json!(duration_ms));
    }
    v
}

pub fn list_employee_files(paths: &AppPaths, id: &str) -> Vec<FileRef> {
    let root = paths.employee_files_dir(id);
    let mut out = Vec::new();
    fn walk(root: &Path, dir: &Path, out: &mut Vec<FileRef>) {
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(root, &p, out);
                } else if p.is_file() {
                    if let Ok(bytes) = fs::read(&p) {
                        let rel = p
                            .strip_prefix(root)
                            .unwrap_or(&p)
                            .to_string_lossy()
                            .replace('\\', "/");
                        out.push(FileRef {
                            path: rel,
                            sha256: sha256_hex(&bytes),
                            size: bytes.len() as i64,
                        });
                    }
                }
            }
        }
    }
    walk(&root, &root, &mut out);
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

pub fn employee_view(db: &Db, paths: &AppPaths, e: &EmployeeRec) -> Value {
    let files = list_employee_files(paths, &e.id);
    let total: i64 = files.iter().map(|f| f.size).sum();
    let account_alias = e
        .account_id
        .as_ref()
        .and_then(|id| db.accounts.iter().find(|a| &a.id == id))
        .map(|a| a.alias.clone());
    let tasks: Vec<&Task> = db.tasks.iter().filter(|t| t.employee_id == e.id).collect();
    let open: Vec<&&Task> = tasks
        .iter()
        .filter(|t| matches!(t.state.as_str(), "queued" | "running" | "waiting_account"))
        .collect();
    let running = open.iter().filter(|t| t.state == "running").count() as i64;
    let current = open
        .first()
        .map(|t| json!({"code": t.code, "title": t.title, "state": t.state}));
    let status = if running > 0 { "working" } else { "idle" };
    let mut v = serde_json::to_value(e).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert("status".into(), json!(status));
        o.insert("accountAlias".into(), json!(account_alias));
        o.insert("fileCount".into(), json!(files.len()));
        o.insert("totalBytes".into(), json!(total));
        o.insert("currentTask".into(), current.unwrap_or(Value::Null));
        o.insert("openTasks".into(), json!(open.len()));
        o.insert("runningTasks".into(), json!(running));
        o.insert("accountTrouble".into(), Value::Null);
        o.insert("progress".into(), Value::Null);
        o.insert("suggestion".into(), Value::Null);
    }
    v
}

pub fn api_key_view(k: &ApiKeyRec) -> Value {
    let prefix = if k.id.len() >= 8 {
        format!("{}{}", API_KEY_PREFIX, &k.id[..8])
    } else {
        format!("{}{}", API_KEY_PREFIX, k.id)
    };
    json!({
        "id": k.id, "name": k.name, "scope": k.scope, "prefix": prefix,
        "createdAt": k.created_at, "lastUsedAt": k.last_used_at, "revokedAt": k.revoked_at
    })
}

pub fn api_status_value(db: &Db, listening: bool, port_bound: u16, error: Option<String>) -> Value {
    let s = &db.settings;
    let _port = if port_bound != 0 {
        port_bound
    } else {
        s.api_port
    };
    let active_keys: Vec<Value> = db
        .api_keys
        .iter()
        .filter(|k| k.revoked_at.is_none())
        .map(api_key_view)
        .collect();
    let local_url = if listening {
        Some(format!("http://127.0.0.1:{}", s.api_port))
    } else {
        None
    };
    let urls = if listening {
        vec![
            json!({"via": "local", "url": format!("http://127.0.0.1:{}/v1", s.api_port), "online": true, "internet": false}),
        ]
    } else {
        vec![]
    };
    let lan_urls: Vec<String> = if listening && s.api_access == "lan" {
        vec![format!("http://127.0.0.1:{}/v1", s.api_port)]
    } else {
        vec![]
    };
    json!({
        "enabled": s.api_enabled,
        "port": s.api_port,
        "access": s.api_access,
        "listening": listening,
        "localUrl": local_url,
        "lanUrls": lan_urls,
        "error": error,
        "suggestedPort": null,
        "namedHost": s.api_named_host,
        "tunnel": { "state": "off", "progress": null, "url": null, "error": null, "since": null, "attempt": 0, "hasToken": false },
        "domain": {
            "enabled": s.api_domain_enabled, "host": s.api_domain_host, "proxy": s.api_domain_proxy,
            "state": "off", "progress": null, "url": null, "error": null,
            "steps": {
                "dns": {"state": "skip", "detail": null}, "port": {"state": "skip", "detail": null},
                "cert": {"state": "skip", "detail": null}, "app": {"state": "skip", "detail": null}
            },
            "notes": [], "publicIp": null, "dnsIps": [], "checkedAt": null, "lastOnlineAt": null,
            "attempt": 0, "caddyPath": null
        },
        "urls": urls,
        "keys": active_keys,
        "oauth": { "pending": [], "clients": [] }
    })
}

pub fn update_status_value(current: &str) -> Value {
    json!({
        "current": current,
        "autoCheck": true,
        "checking": false,
        "checkedAt": null,
        "error": null,
        "latest": null,
        "available": false,
        "installable": false,
        "download": { "state": "idle", "received": 0, "total": 0, "error": null },
        "rollback": { "ok": false, "version": null, "reason": "none" },
        "justUpdated": null
    })
}

pub fn engine_status(db: &Db) -> Value {
    json!({
        "connected": true,
        "uiChangedKinds": db.ui_changed_kinds,
        "vibesUiChanged": false,
        "diskFreeBytes": null,
        "diskState": "ok",
        "gpuCompositing": true,
        "osTransparency": true,
        "osReducedMotion": false,
        "version": env!("CARGO_PKG_VERSION"),
        "bridge": {
            "httpEnabled": db.settings.bridge_http_enabled,
            "compat": "unknown",
            "lastCheckAt": null,
            "lastCheckOk": null,
            "results": [],
            "checking": false
        },
        "secretStore": { "level": if crate::secrets::keyring_available() { "os" } else { "plain" }, "backend": crate::secrets::backend_name(), "unreadable": 0 }
    })
}

pub fn build_snapshot(
    db: &Db,
    paths: &AppPaths,
    api_listening: bool,
    api_port: u16,
    api_error: Option<String>,
) -> Value {
    let accounts: Vec<Value> = db.accounts.iter().map(|a| account_view(db, a)).collect();
    let proxies: Vec<Value> = db
        .proxies
        .iter()
        .map(|p| serde_json::to_value(p).unwrap_or(json!({})))
        .collect();
    let providers = providers_view(db);
    let batches: Vec<Value> = db.batches.iter().map(|b| batch_view(db, b)).collect();
    let mut chains: Vec<&ExtendChain> = db.chains.iter().collect();
    chains.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    let chains: Vec<Value> = chains
        .into_iter()
        .take(200)
        .map(|c| serde_json::to_value(c).unwrap_or(json!({})))
        .collect();
    let employees: Vec<Value> = db
        .employees
        .iter()
        .map(|e| employee_view(db, paths, e))
        .collect();
    let unfinished = db
        .jobs
        .iter()
        .filter(|j| !is_job_terminal(&j.state) && j.state != "needs_review")
        .count() as i64;
    let review = db.jobs.iter().filter(|j| j.state == "needs_review").count() as i64;
    let failed_unseen = db
        .jobs
        .iter()
        .filter(|j| j.state == "failed" && !j.seen)
        .count() as i64;
    let mut busy = Map::new();
    for j in &db.jobs {
        if j.kind == "chat" && !is_job_terminal(&j.state) {
            if let Some(cid) = &j.conversation_id {
                busy.insert(cid.clone(), json!(j.id));
            }
        }
    }
    json!({
        "accounts": accounts,
        "proxies": proxies,
        "batches": batches,
        "settings": db.settings,
        "engine": engine_status(db),
        "capabilities": enabled_capabilities(db),
        "providers": providers,
        "counts": { "unfinished": unfinished, "review": review, "failedUnseen": failed_unseen },
        "chains": chains,
        "recovered": null,
        "api": api_status_value(db, api_listening, api_port, api_error),
        "update": crate::update::status_value(env!("CARGO_PKG_VERSION")),
        "busyConversations": Value::Object(busy),
        "employees": employees,
        "characters": db.characters,
        "promptPresets": db.prompt_presets,
        "savedViews": db.saved_views,
        "rev": db.rev
    })
}

// ---------------------------------------------------------------- employee profile files helpers

/// Validates a profile-relative path (no traversal, no control chars).
pub fn safe_rel_path(p: &str) -> Result<String, CmdError> {
    if p.is_empty()
        || p.len() > 512
        || p.starts_with('/')
        || p.contains('\\')
        || p.chars().any(|c| c.is_control())
    {
        return Err(CmdError::validation("Đường dẫn không hợp lệ"));
    }
    for seg in p.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(CmdError::validation("Đường dẫn không hợp lệ"));
        }
    }
    Ok(p.to_string())
}

pub fn profile_group(path: &str) -> Option<&'static str> {
    const HOME: [&str; 8] = [
        "IDENTITY.md",
        "SOUL.md",
        "MEMORY.md",
        "USER.md",
        "AGENTS.md",
        "TOOLS.md",
        "HEARTBEAT.md",
        "PROACTIVE_PREFERENCES.md",
    ];
    if HOME.contains(&path) {
        return Some("home");
    }
    if path.starts_with("memory/") {
        return Some("memory");
    }
    if path.starts_with("workspace/custom-skills/") {
        return Some("skills");
    }
    if path == "config/skills.yaml" || path == "config/home.yaml" {
        return Some("config");
    }
    None
}

pub fn read_employee_file(paths: &AppPaths, id: &str, rel: &str) -> Result<Vec<u8>, CmdError> {
    let rel = safe_rel_path(rel)?;
    let p = paths.employee_files_dir(id).join(&rel);
    fs::read(&p).map_err(|_| CmdError::not_found("Không còn tệp này"))
}

pub fn write_employee_file_bytes(
    paths: &AppPaths,
    id: &str,
    rel: &str,
    bytes: &[u8],
) -> Result<(), CmdError> {
    let rel = safe_rel_path(rel)?;
    let p = paths.employee_files_dir(id).join(&rel);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| CmdError::internal(format!("Không ghi được tệp: {e}")))?;
    }
    fs::write(&p, bytes).map_err(|e| CmdError::internal(format!("Không ghi được tệp: {e}")))?;
    Ok(())
}

#[allow(dead_code)]
pub fn keys_in_map(m: &HashMap<String, Value>) -> Vec<String> {
    let mut k: Vec<String> = m.keys().cloned().collect();
    k.sort();
    k
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths(tag: &str) -> AppPaths {
        let base = std::env::temp_dir().join(format!(
            "wroom-test-{}-{}-{}",
            tag,
            std::process::id(),
            now_ms()
        ));
        let _ = fs::create_dir_all(&base);
        AppPaths {
            db_file: base.join("state.json"),
            refs_dir: base.join("refs"),
            thumbs_dir: base.join("thumbs"),
            employees_dir: base.join("employees"),
            profiles_dir: base.join("profiles"),
            logs_dir: base.join("logs"),
            data_dir: base,
        }
    }

    #[test]
    fn seed_providers_and_capabilities() {
        let mut db = Db::new("/tmp/lib".into());
        assert!(seed_providers(&mut db));
        assert!(!seed_providers(&mut db), "seeded only once");
        assert_eq!(db.providers.len(), 4);
        let caps = enabled_capabilities(&db);
        assert_eq!(caps["chat.text"], true);
        assert_eq!(caps["image.text"], false);
        assert_eq!(caps["video.text"], false);
        let openrouter = db
            .providers
            .iter_mut()
            .find(|p| p.id == "openrouter")
            .unwrap();
        assert_eq!(openrouter.video_model, "meta/muse-video-2");
        openrouter.api_key = "sk-or-secret-abcd".into();
        let caps = enabled_capabilities(&db);
        assert_eq!(caps["image.text"], true);
        assert_eq!(caps["image.reference"], true);
        assert_eq!(caps["video.text"], true);
        assert_eq!(caps["muse.video.extend"], false);
    }

    #[test]
    fn provider_view_never_exposes_key() {
        let mut p = Provider::new(
            "openrouter",
            "openrouter",
            "OpenRouter",
            "https://openrouter.ai/api/v1",
            "m",
            "i",
            "v",
        );
        p.api_key = "sk-or-secret-abcd".into();
        let v = provider_view(&p);
        assert_eq!(v["hasKey"], true);
        assert_eq!(v["keyHint"], "…abcd");
        assert!(v.get("apiKey").is_none());
        let s = v.to_string();
        assert!(!s.contains("secret"));
    }

    #[test]
    fn snapshot_has_expected_shape_and_no_keys() {
        let paths = temp_paths("snapshot");
        let mut db = Db::new(paths.data_dir.to_string_lossy().to_string());
        seed_providers(&mut db);
        db.providers
            .iter_mut()
            .find(|p| p.id == "openrouter")
            .unwrap()
            .api_key = "sk-or-secret".into();
        let snap = build_snapshot(&db, &paths, true, 47821, None);
        assert!(snap["providers"].is_array());
        assert_eq!(snap["providers"].as_array().unwrap().len(), 4);
        assert_eq!(snap["capabilities"]["image.text"], true);
        assert_eq!(snap["settings"]["language"], "fr");
        assert_eq!(snap["api"]["listening"], true);
        assert!(snap["accounts"].is_array());
        assert!(!snap.to_string().contains("sk-or-secret"));
        assert!(snap["engine"]["secretStore"]["backend"].is_string());
    }

    #[test]
    fn profile_paths_are_safe_and_classified() {
        assert!(safe_rel_path("IDENTITY.md").is_ok());
        assert!(safe_rel_path("memory/2026-12-29.md").is_ok());
        assert!(safe_rel_path("../secret").is_err());
        assert!(safe_rel_path("/etc/passwd").is_err());
        assert!(safe_rel_path("a\\b").is_err());
        assert!(safe_rel_path("a//b").is_err());
        assert_eq!(profile_group("IDENTITY.md"), Some("home"));
        assert_eq!(profile_group("memory/x.md"), Some("memory"));
        assert_eq!(
            profile_group("workspace/custom-skills/s/SKILL.md"),
            Some("skills")
        );
        assert_eq!(profile_group("config/skills.yaml"), Some("config"));
        assert_eq!(profile_group("random/file.txt"), None);
    }

    #[test]
    fn settings_include_computer_use_fields() {
        let db = Db::new("/tmp/lib".into());
        let v = serde_json::to_value(&db.settings).unwrap();
        assert_eq!(v["computerEnabled"], false);
        assert_eq!(v["computerScope"], "ask");
        // Old state files without the fields still deserialize with safe defaults (disabled, ask).
        let old = r#"{"onboardingStep":4,"riskAccepted":true,"libraryDir":"/tmp","perAccountConcurrency":1,"globalConcurrency":4,"preSubmitRetries":2,"notifications":true,"launchAtLogin":false,"displayMode":"auto","lastRoute":"/studio","closeToTrayExplained":true,"apiEnabled":false,"apiPort":47821,"apiAccess":"local","apiNamedHost":"","apiDomainEnabled":false,"apiDomainHost":"","apiDomainProxy":"managed","extendMaxSteps":6,"bridgeHttpEnabled":true,"concurrencyUiPages":1,"language":"fr","updateCheck":true}"#;
        let parsed: Settings = serde_json::from_str(old).unwrap();
        assert!(!parsed.computer_enabled);
        assert_eq!(parsed.computer_scope, "ask");
    }

    #[test]
    fn sha256_hex_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn employee_view_status_without_account() {
        let paths = temp_paths("empview");
        let now = now_ms();
        let e = EmployeeRec {
            id: "em_test".into(),
            name: "Minh".into(),
            handle: "minh".into(),
            description: String::new(),
            avatar: 0,
            account_id: None,
            swap_mode: "merge".into(),
            auto_swap: false,
            synced_at: None,
            sync_error: None,
            sync_error_at: None,
            skipped: vec![],
            created_at: now,
            updated_at: now,
            rev: 1,
        };
        let db = Db::new("/tmp/lib".into());
        let v = employee_view(&db, &paths, &e);
        assert_eq!(v["status"], "idle");
        assert_eq!(v["openTasks"], 0);
        assert!(v["accountAlias"].is_null());
    }
}
