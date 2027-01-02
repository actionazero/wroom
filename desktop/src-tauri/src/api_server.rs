use crate::jobs::{emit, new_id};
use crate::models::*;
use crate::store::*;
use axum::extract::{DefaultBodyLimit, Path as AxPath, Query, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

pub struct ApiCtx {
    pub db: Arc<tokio::sync::Mutex<Db>>,
    pub paths: AppPaths,
    pub app: AppHandle,
    pub approvals: Arc<tokio::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<bool>>>>,
    pub rate: Arc<tokio::sync::Mutex<HashMap<String, (f64, i64)>>>,
}

/// Token bucket: capacity 240 requests, refilled at 240/min (4/s). Returns true when a token was consumed.
pub fn take_token(tokens: f64, last_ms: i64, now_ms: i64) -> (bool, f64) {
    const CAP: f64 = 240.0;
    let elapsed = (now_ms - last_ms).max(0) as f64;
    let refilled = (tokens + elapsed * (CAP / 60_000.0)).min(CAP);
    if refilled >= 1.0 {
        (true, refilled - 1.0)
    } else {
        (false, refilled)
    }
}

/// Constant-time string equality for webhook secrets.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut diff = (ab.len() ^ bb.len()) as u8;
    let n = ab.len().max(bb.len());
    for i in 0..n {
        let x = ab.get(i).copied().unwrap_or(0);
        let y = bb.get(i).copied().unwrap_or(0);
        diff |= x ^ y;
    }
    diff == 0
}

/// Pure Rust HMAC-SHA256 (hex), used to verify incoming webhook signatures.
pub fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    const BLOCK: usize = 64;
    let mut k = if key.len() > BLOCK {
        Sha256::digest(key).to_vec()
    } else {
        key.to_vec()
    };
    k.resize(BLOCK, 0);
    let mut ipad = Vec::with_capacity(BLOCK + msg.len());
    let mut opad = Vec::with_capacity(BLOCK + 32);
    for i in 0..BLOCK {
        ipad.push(k[i] ^ 0x36);
        opad.push(k[i] ^ 0x5c);
    }
    ipad.extend_from_slice(msg);
    let inner = Sha256::digest(&ipad);
    opad.extend_from_slice(&inner);
    hex::encode(Sha256::digest(&opad))
}

pub async fn sync_api_server(
    app: &AppHandle,
    state: &AppState,
    enabled: bool,
    port: u16,
    access: &str,
) {
    let access = access.to_string();
    let mut handle = state.api_handle.lock().await;
    if !enabled {
        if let Some(h) = handle.take() {
            h.abort();
        }
        state.api_listening.store(false, Ordering::Relaxed);
        state.api_port_bound.store(0, Ordering::Relaxed);
        return;
    }
    let cur_port = state.api_port_bound.load(Ordering::Relaxed);
    if state.api_listening.load(Ordering::Relaxed) && cur_port == port {
        return;
    }
    if let Some(h) = handle.take() {
        h.abort();
    }
    state.api_listening.store(false, Ordering::Relaxed);
    let bind_addr = if access == "lan" {
        "0.0.0.0"
    } else {
        "127.0.0.1"
    };
    let addr = format!("{}:{}", bind_addr, port);
    match tokio::net::TcpListener::bind(&addr).await {
        Ok(listener) => {
            let ctx = Arc::new(ApiCtx {
                db: state.db.clone(),
                paths: state.paths.clone(),
                app: app.clone(),
                approvals: state.approvals.clone(),
                rate: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            });
            let router = build_router(ctx);
            let h = tauri::async_runtime::spawn(async move {
                let _ = axum::serve(listener, router).await;
            });
            *handle = Some(h);
            state.api_listening.store(true, Ordering::Relaxed);
            state.api_port_bound.store(port, Ordering::Relaxed);
        }
        Err(_) => {
            state.api_listening.store(false, Ordering::Relaxed);
            state.api_port_bound.store(0, Ordering::Relaxed);
        }
    }
}

fn build_router(ctx: Arc<ApiCtx>) -> Router {
    Router::new()
        .route("/v1/openapi.json", get(openapi))
        .route("/v1/health", get(health))
        .route("/v1/status", get(status))
        .route("/v1/usage/export", get(usage_export))
        .route("/v1/jobs", get(list_jobs).post(create_job))
        .route("/v1/jobs/{id}", get(get_job))
        .route("/v1/jobs/{id}/cancel", post(cancel_job))
        .route("/v1/chat", post(create_chat))
        .route("/v1/employees", get(list_employees))
        .route("/v1/tasks", get(list_tasks).post(assign_task))
        .route("/v1/computer/status", get(computer_status))
        .route("/v1/computer/tool", post(computer_tool))
        .route(
            "/v1/agent/runs",
            get(list_agent_runs).post(create_agent_run),
        )
        .route("/v1/agent/runs/{id}", get(get_agent_run))
        .route("/v1/agent/runs/{id}/stream", get(stream_agent_run))
        .route("/v1/agent/runs/{id}/cancel", post(cancel_agent_run))
        .route(
            "/v1/voice/transcribe",
            post(voice_transcribe).layer(DefaultBodyLimit::max(25 * 1024 * 1024)),
        )
        .route("/v1/agent/sessions", get(list_agent_sessions))
        .route(
            "/v1/agent/sessions/{id}",
            get(get_agent_session).delete(delete_agent_session),
        )
        .route("/v1/agent/tools", get(list_agent_tools))
        .route("/v1/agent/audit", get(list_agent_audit))
        .route("/v1/agent/approvals", get(list_agent_approvals))
        .route("/v1/agent/approvals/{id}", post(resolve_agent_approval))
        .route("/v1/goals", get(list_goals).post(create_goal))
        .route("/v1/goals/{id}", axum::routing::delete(delete_goal))
        .route("/v1/workflows", get(list_workflows).post(create_workflow))
        .route("/v1/workflows/{id}", axum::routing::delete(delete_workflow))
        .route("/v1/workflows/{id}/run", post(run_workflow))
        .route(
            "/v1/hooks/{secret}",
            post(inbound_hook).layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .route(
            "/v1/connectors/whatsapp/webhook",
            get(whatsapp_verify)
                .post(whatsapp_webhook)
                .layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            "/v1/connectors/slack/events",
            post(slack_events).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/v1/connectors/discord/interactions",
            post(discord_interactions).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route("/app", get(pwa_app))
        .route("/app/", get(pwa_app))
        .route("/app/manifest.webmanifest", get(pwa_manifest))
        .route("/app/sw.js", get(pwa_sw))
        .route("/app/icon.png", get(pwa_icon))
        .route("/v1/browser/status", get(browser_status))
        .route("/v1/browser/screenshot", get(browser_screenshot))
        .route("/v1/spaces/share/{token}", get(space_share_page))
        .route("/v1/public/media/{token}", get(public_media))
        .route("/v1/push/key", get(push_key))
        .route("/v1/push/subscribe", post(push_subscribe))
        .route("/v1/push/unsubscribe", post(push_unsubscribe))
        .route("/mcp", post(mcp))
        .with_state(ctx)
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let h = headers.get("authorization")?.to_str().ok()?;
    let rest = h
        .strip_prefix("Bearer ")
        .or_else(|| h.strip_prefix("bearer "))?;
    Some(rest.trim().to_string())
}

fn hash_token(token: &str) -> String {
    let mut h = Sha256::new();
    h.update(token.as_bytes());
    hex::encode(h.finalize())
}

async fn log_request(
    ctx: &ApiCtx,
    key_name: Option<String>,
    method: &str,
    route: &str,
    status: u16,
) {
    let mut db = ctx.db.lock().await;
    db.next_api_log_seq += 1;
    let seq = db.next_api_log_seq;
    db.api_requests.push(ApiRequestRec {
        seq,
        ts: now_ms(),
        key_name,
        method: method.to_string(),
        route: route.to_string(),
        status,
        duration_ms: 0,
        code: None,
        ip_masked: Some("127.0.0.1".into()),
        via: "local".into(),
    });
    if db.api_requests.len() > 20000 {
        let excess = db.api_requests.len() - 20000;
        db.api_requests.drain(0..excess);
    }
}

async fn auth(
    ctx: &ApiCtx,
    headers: &HeaderMap,
    method: &str,
    route: &str,
    need: &str,
) -> Result<String, Response> {
    let Some(token) = bearer(headers) else {
        log_request(ctx, None, method, route, 401).await;
        return Err((StatusCode::UNAUTHORIZED, Json(json!({"error": "missing_api_key", "message": "Cần khoá API (Authorization: Bearer wsk_…)"}))).into_response());
    };
    let hash = hash_token(&token);
    let mut db = ctx.db.lock().await;
    let key = db
        .api_keys
        .iter()
        .find(|k| k.token_sha256 == hash && k.revoked_at.is_none())
        .cloned();
    let Some(key) = key else {
        drop(db);
        log_request(ctx, None, method, route, 401).await;
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "invalid_api_key", "message": "Khoá API không hợp lệ"})),
        )
            .into_response());
    };
    let allowed = match need {
        "read" => matches!(key.scope.as_str(), "read" | "generate" | "staff"),
        "generate" => matches!(key.scope.as_str(), "generate" | "staff"),
        "staff" => key.scope == "staff",
        _ => true,
    };
    if !allowed {
        drop(db);
        log_request(ctx, Some(key.name.clone()), method, route, 403).await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({"error": "forbidden", "message": "Khoá API không đủ quyền"})),
        )
            .into_response());
    }
    if let Some(k) = db.api_keys.iter_mut().find(|k| k.id == key.id) {
        k.last_used_at = Some(now_ms());
    }
    let key_id = key.id.clone();
    let _ = &ctx.paths;
    drop(db);
    let now = now_ms();
    let mut rate = ctx.rate.lock().await;
    let (tokens, last) = rate.get(&key_id).copied().unwrap_or((240.0, now));
    let (allowed, remaining) = take_token(tokens, last, now);
    rate.insert(key_id, (remaining, now));
    drop(rate);
    if !allowed {
        return Err((StatusCode::TOO_MANY_REQUESTS, Json(json!({"error": "rate_limited", "message": "Trop de requêtes — réessayez dans un instant"}))).into_response());
    }
    Ok(key.name)
}

async fn openapi() -> Json<Value> {
    Json(json!({
        "openapi": "3.1.0",
        "info": {"title": "Wroom API", "version": env!("CARGO_PKG_VERSION"), "description": "Local REST API of Wroom — media generation, AI employees and Wayland Computer Use."},
        "servers": [{"url": "http://127.0.0.1:47821"}],
        "paths": {
            "/v1/status": {"get": {"summary": "Status of accounts, queue and employees"}},
            "/v1/health": {"get": {"summary": "Detailed public health of the local service: score, checks, storage and performance metrics (no secrets)"}},
            "/v1/usage/export": {"get": {"summary": "Export token usage and costs (format=csv|json, days=30)"}},
            "/v1/jobs": {"get": {"summary": "List jobs"}, "post": {"summary": "Create an image or video job"}},
            "/v1/jobs/{id}": {"get": {"summary": "Read one job"}},
            "/v1/jobs/{id}/cancel": {"post": {"summary": "Cancel a job"}},
            "/v1/chat": {"post": {"summary": "Ask a Hỏi đáp (chat) question"}},
            "/v1/employees": {"get": {"summary": "List employees"}},
            "/v1/tasks": {"get": {"summary": "List tasks"}, "post": {"summary": "Assign a task"}},
            "/v1/computer/status": {"get": {"summary": "Computer Use availability (Wayland tools, settings)"}},
            "/v1/computer/tool": {"post": {"summary": "Run a Computer Use tool (staff scope, approval required unless scope is always)"}},
            "/v1/agent/runs": {"get": {"summary": "List agent runs"}, "post": {"summary": "Start an agent run (staff scope)"}},
            "/v1/agent/runs/{id}": {"get": {"summary": "Read one agent run and its messages"}},
            "/v1/agent/runs/{id}/cancel": {"post": {"summary": "Cancel an agent run (staff)"}},
            "/v1/agent/sessions": {"get": {"summary": "List agent sessions"}},
            "/v1/agent/sessions/{id}": {"get": {"summary": "Read one session, its messages and runs"}, "delete": {"summary": "Delete an agent session (staff)"}},
            "/v1/agent/tools": {"get": {"summary": "List agent tools and policies"}},
            "/v1/agent/audit": {"get": {"summary": "List the audit log"}},
            "/v1/agent/approvals": {"get": {"summary": "List pending approvals (staff)"}},
            "/v1/agent/approvals/{id}": {"post": {"summary": "Approve or deny a pending action (staff)"}},
            "/v1/goals": {"get": {"summary": "List goals"}, "post": {"summary": "Create or update a goal (staff)"}},
            "/v1/goals/{id}": {"delete": {"summary": "Delete a goal (staff)"}},
            "/v1/workflows": {"get": {"summary": "List workflows"}, "post": {"summary": "Create or update a workflow (staff)"}},
            "/v1/workflows/{id}": {"delete": {"summary": "Delete a workflow (staff)"}},
            "/v1/workflows/{id}/run": {"post": {"summary": "Run a workflow now (staff)"}},
            "/v1/hooks/{secret}": {"post": {"summary": "Incoming webhook that starts an agent run or workflow"}},
            "/v1/connectors/whatsapp/webhook": {"get": {"summary": "Meta WhatsApp webhook verification"}, "post": {"summary": "Incoming WhatsApp messages -> agent runs"}},
            "/app": {"get": {"summary": "Installable mobile PWA interface for the agent"}},
            "/v1/spaces/share/{token}": {"get": {"summary": "Public read-only shared Space (HTML)"}},
            "/v1/public/media/{token}": {"get": {"summary": "Temporary public media for a running Instagram publication"}},
            "/v1/browser/status": {"get": {"summary": "Status of the driven Chromium browser"}},
            "/v1/browser/screenshot": {"get": {"summary": "Live PNG screenshot of the driven browser (staff)"}},
            "/v1/push/key": {"get": {"summary": "VAPID public key for Web Push subscriptions"}},
            "/v1/push/subscribe": {"post": {"summary": "Register a PWA Web Push subscription (staff)"}},
            "/v1/push/unsubscribe": {"post": {"summary": "Remove a PWA Web Push subscription (staff)"}},
            "/mcp": {"post": {"summary": "MCP endpoint (JSON-RPC)"}}
        },
        "components": {"securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}}}
    }))
}

async fn health(State(ctx): State<Arc<ApiCtx>>) -> Response {
    let st = ctx.app.state::<crate::store::AppState>();
    let db_ok = st.agent.conn().is_ok();
    let ws = crate::workspace::status(&st.paths.data_dir);
    let ping = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        crate::worker::request("ping", json!({}), 2),
    )
    .await;
    let mut worker = crate::worker::status().await;
    if let Some(obj) = worker.as_object_mut() {
        match ping {
            Ok(Ok(v)) => {
                obj.insert("pingOk".into(), json!(true));
                obj.insert("pid".into(), v["pid"].clone());
                obj.insert("running".into(), json!(true));
            }
            Ok(Err(e)) => {
                obj.insert("pingOk".into(), json!(false));
                obj.insert("error".into(), json!(e));
            }
            Err(_) => {
                obj.insert("pingOk".into(), json!(false));
                obj.insert("error".into(), json!("timeout"));
            }
        }
    }
    let audit_report = st
        .agent
        .audit_verify()
        .unwrap_or_else(|e| json!({"ok": false, "reason": e}));
    let audit_ok = audit_report["ok"].as_bool().unwrap_or(false);
    let worker_ok =
        worker["running"].as_bool().unwrap_or(false) && worker["pingOk"].as_bool().unwrap_or(false);
    let providers = st
        .db
        .try_lock()
        .map(|db| db.providers.iter().filter(|p| p.enabled).count())
        .unwrap_or(0);
    let performance = crate::health::runtime_metrics(&st);
    let health = crate::health::health_report(
        &st.agent,
        &st.paths.data_dir,
        &audit_report,
        worker_ok,
        providers,
        performance.clone(),
    );
    let healthy = db_ok && audit_ok;
    (
        if healthy {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        Json(json!({
            "status": if healthy { "ok" } else { "degraded" },
            "service": BRAND_ID,
            "version": env!("CARGO_PKG_VERSION"),
            "uptimeSecs": st.started.elapsed().as_secs(),
            "pid": std::process::id(),
            "database": {"ok": db_ok, "pool": crate::agent_db::connection_pool_stats()},
            "workspace": ws,
            "worker": worker,
            "egress": crate::egress::status(),
            "audit": {"integrity": audit_ok},
            "vault": crate::vault::status(&st.paths.data_dir),
            "connectionsVault": crate::connections_vault::status(),
            "lastAutoBackup": st.agent.kv_get("lastAutoBackup").and_then(|v| v.parse::<i64>().ok()),
            "api": {"listening": true, "port": st.api_port_bound.load(Ordering::Relaxed)},
            "health": {
                "score": health["score"],
                "status": health["status"],
                "checks": health["checks"],
                "storage": health["storage"],
                "maintenance": health["maintenance"]
            },
            "performance": performance
        })),
    )
        .into_response()
}

async fn usage_export(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/usage/export", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let days = q
        .get("days")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(30)
        .clamp(0, 3650);
    let format = q
        .get("format")
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "json".into());
    let st = ctx.app.state::<crate::store::AppState>();
    log_request(&ctx, Some(key), "GET", "/v1/usage/export", 200).await;
    if format == "csv" {
        match st.agent.usage_csv(days) {
            Ok(csv) => Response::builder()
                .status(StatusCode::OK)
                .header("Content-Type", "text/csv; charset=utf-8")
                .header(
                    "Content-Disposition",
                    format!("attachment; filename=\"wroom-usage-{days}d.csv\""),
                )
                .body(axum::body::Body::from(csv))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
            Err(e) => {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e}))).into_response()
            }
        }
    } else {
        (StatusCode::OK, Json(st.agent.usage_summary(days))).into_response()
    }
}

async fn status(State(ctx): State<Arc<ApiCtx>>, headers: HeaderMap) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/status", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let db = ctx.db.lock().await;
    let accounts: Vec<Value> = db
        .accounts
        .iter()
        .map(|a| json!({"id": a.id, "alias": a.alias, "state": a.state}))
        .collect();
    let unfinished = db
        .jobs
        .iter()
        .filter(|j| !is_job_terminal(&j.state) && j.state != "needs_review")
        .count();
    let body = json!({
        "service": BRAND_ID,
        "version": env!("CARGO_PKG_VERSION"),
        "accounts": accounts,
        "jobs": {"unfinished": unfinished},
        "employees": db.employees.len(),
        "api": {"listening": true, "port": db.settings.api_port},
        "egress": crate::egress::status(),
        "connectionsVault": crate::connections_vault::status()
    });
    drop(db);
    log_request(&ctx, Some(key), "GET", "/v1/status", 200).await;
    (StatusCode::OK, Json(body)).into_response()
}

async fn list_jobs(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/jobs", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let db = ctx.db.lock().await;
    let limit = q
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(20)
        .clamp(1, 100);
    let mut jobs: Vec<&Job> = db
        .jobs
        .iter()
        .filter(|j| q.get("state").map(|s| &j.state == s).unwrap_or(true))
        .collect();
    jobs.sort_by(|a, b| b.seq.cmp(&a.seq));
    let items: Vec<Value> = jobs.into_iter().take(limit).map(job_public).collect();
    drop(db);
    log_request(&ctx, Some(key), "GET", "/v1/jobs", 200).await;
    (
        StatusCode::OK,
        Json(json!({"items": items, "total": items.len()})),
    )
        .into_response()
}

async fn create_job_internal(
    ctx: &ApiCtx,
    key_name: &str,
    kind: &str,
    prompt: &str,
    account: &str,
    request_id: Option<String>,
    reference_ids: Vec<String>,
) -> Result<Value, (StatusCode, Json<Value>)> {
    if prompt.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "validation", "message": "Thiếu prompt"})),
        ));
    }
    let mut db = ctx.db.lock().await;
    let mut events = Vec::new();
    db.next_job_seq += 1;
    let mut j = Job::new(
        db.next_job_seq,
        kind,
        if reference_ids.is_empty() {
            "text"
        } else {
            "reference"
        },
        prompt,
        account,
        reference_ids,
        request_id,
        None,
        None,
    );
    j.api_key_id = None;
    let rev = db.bump();
    j.rev = rev;
    db.jobs.push(j.clone());
    let mut payload = serde_json::to_value(&j).unwrap_or(json!({}));
    if let Some(o) = payload.as_object_mut() {
        o.insert("createdBy".into(), json!(key_name));
    }
    emit(&mut db, &mut events, "job", payload);
    save_db(&ctx.paths, &db);
    drop(db);
    if !events.is_empty() {
        let _ = ctx.app.emit("muse:events", &events);
    }
    Ok(job_public(&j))
}

async fn create_job(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/jobs", "generate").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let kind = body.get("kind").and_then(|v| v.as_str()).unwrap_or("image");
    let kind = if kind == "video" { "video" } else { "image" };
    let prompt = body.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
    let account = body
        .get("account")
        .and_then(|v| v.as_str())
        .unwrap_or("auto");
    let request_id = body
        .get("request_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let reference_ids: Vec<String> = body
        .get("reference_ids")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    match create_job_internal(&ctx, &key, kind, prompt, account, request_id, reference_ids).await {
        Ok(j) => {
            log_request(&ctx, Some(key), "POST", "/v1/jobs", 201).await;
            (StatusCode::CREATED, Json(j)).into_response()
        }
        Err((code, json)) => {
            log_request(&ctx, Some(key), "POST", "/v1/jobs", code.as_u16()).await;
            (code, json).into_response()
        }
    }
}

async fn get_job(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/jobs/{id}", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let db = ctx.db.lock().await;
    match db.jobs.iter().find(|j| j.id == id) {
        Some(j) => {
            let mut v = job_public(j);
            if let Some(o) = v.as_object_mut() {
                let assets: Vec<Value> = db
                    .assets
                    .iter()
                    .filter(|a| a.job_id == j.id)
                    .map(|a| serde_json::to_value(a).unwrap_or(json!({})))
                    .collect();
                o.insert("assets".into(), Value::Array(assets));
            }
            drop(db);
            log_request(&ctx, Some(key), "GET", "/v1/jobs/{id}", 200).await;
            (StatusCode::OK, Json(v)).into_response()
        }
        None => {
            drop(db);
            log_request(&ctx, Some(key), "GET", "/v1/jobs/{id}", 404).await;
            (
                StatusCode::NOT_FOUND,
                Json(json!({"error": "not_found", "message": "Không còn lượt này"})),
            )
                .into_response()
        }
    }
}

async fn cancel_job(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/jobs/{id}/cancel", "generate").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let mut db = ctx.db.lock().await;
    let Some(j) = db.jobs.iter_mut().find(|j| j.id == id) else {
        drop(db);
        log_request(&ctx, Some(key), "POST", "/v1/jobs/{id}/cancel", 404).await;
        return (StatusCode::NOT_FOUND, Json(json!({"error": "not_found"}))).into_response();
    };
    if !is_job_terminal(&j.state) {
        j.state = "cancelled".into();
        j.completed_at = Some(now_ms());
        j.updated_at = now_ms();
    }
    let jc = j.clone();
    let mut events = Vec::new();
    let mut payload = serde_json::to_value(&jc).unwrap_or(json!({}));
    if let Some(o) = payload.as_object_mut() {
        o.insert("rev".into(), json!(db.rev + 1));
    }
    emit(&mut db, &mut events, "job", payload);
    save_db(&ctx.paths, &db);
    drop(db);
    if !events.is_empty() {
        let _ = ctx.app.emit("muse:events", &events);
    }
    log_request(&ctx, Some(key), "POST", "/v1/jobs/{id}/cancel", 200).await;
    (StatusCode::OK, Json(job_public(&jc))).into_response()
}

async fn create_chat(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/chat", "generate").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let prompt = body.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
    let account = body
        .get("account")
        .and_then(|v| v.as_str())
        .unwrap_or("auto");
    let request_id = body
        .get("request_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let reference_ids: Vec<String> = body
        .get("reference_ids")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let conversation_id = body
        .get("conversation_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    if prompt.trim().is_empty() {
        log_request(&ctx, Some(key), "POST", "/v1/chat", 400).await;
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "validation", "message": "Thiếu prompt"})),
        )
            .into_response();
    }
    let mut db = ctx.db.lock().await;
    let mut events = Vec::new();
    db.next_job_seq += 1;
    let mut j = Job::new(
        db.next_job_seq,
        "chat",
        if reference_ids.is_empty() {
            "text"
        } else {
            "reference"
        },
        prompt,
        account,
        reference_ids,
        request_id,
        None,
        None,
    );
    if let Some(c) = conversation_id {
        j.conversation_id = Some(c);
    }
    let rev = db.bump();
    j.rev = rev;
    db.jobs.push(j.clone());
    let mut payload = serde_json::to_value(&j).unwrap_or(json!({}));
    if let Some(o) = payload.as_object_mut() {
        o.insert("createdBy".into(), json!(key));
    }
    emit(&mut db, &mut events, "job", payload);
    save_db(&ctx.paths, &db);
    drop(db);
    if !events.is_empty() {
        let _ = ctx.app.emit("muse:events", &events);
    }
    log_request(&ctx, Some(key), "POST", "/v1/chat", 201).await;
    (StatusCode::CREATED, Json(job_public(&j))).into_response()
}

async fn list_employees(State(ctx): State<Arc<ApiCtx>>, headers: HeaderMap) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/employees", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let db = ctx.db.lock().await;
    let items: Vec<Value> = db
        .employees
        .iter()
        .map(|e| employee_view(&db, &ctx.paths, e))
        .collect();
    drop(db);
    log_request(&ctx, Some(key), "GET", "/v1/employees", 200).await;
    (StatusCode::OK, Json(json!({"items": items}))).into_response()
}

async fn list_tasks(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/tasks", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let mut input = json!({});
    if let Some(e) = q.get("employee") {
        input["employee"] = json!(e);
    }
    if let Some(limit) = q.get("limit").and_then(|v| v.parse::<i64>().ok()) {
        input["limit"] = json!(limit);
    }
    let db = ctx.db.lock().await;
    let res = crate::staff::cmd_task_list(&db, &input)
        .unwrap_or_else(|_| json!({"items": [], "next": null}));
    drop(db);
    log_request(&ctx, Some(key), "GET", "/v1/tasks", 200).await;
    (StatusCode::OK, Json(res)).into_response()
}

async fn assign_task(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/tasks", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let employee = body.get("employee").and_then(|v| v.as_str()).unwrap_or("");
    let prompt = body.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
    let title = body.get("title").and_then(|v| v.as_str());
    let request_id = body
        .get("request_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("api:{}:{}", key, new_id("", 10)));
    let input = json!({"employee": employee, "prompt": prompt, "title": title, "clientRequestId": request_id});
    let mut db = ctx.db.lock().await;
    let mut events = Vec::new();
    match crate::staff::cmd_task_assign(&mut db, &mut events, &ctx.paths, &input) {
        Ok(t) => {
            save_db(&ctx.paths, &db);
            drop(db);
            if !events.is_empty() {
                let _ = ctx.app.emit("muse:events", &events);
            }
            log_request(&ctx, Some(key), "POST", "/v1/tasks", 201).await;
            (StatusCode::CREATED, Json(t)).into_response()
        }
        Err(e) => {
            drop(db);
            log_request(&ctx, Some(key), "POST", "/v1/tasks", 400).await;
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": e.code, "message": e.message})),
            )
                .into_response()
        }
    }
}

async fn has_staff(ctx: &ApiCtx, headers: &HeaderMap) -> bool {
    let Some(token) = bearer(headers) else {
        return false;
    };
    let hash = hash_token(&token);
    let db = ctx.db.lock().await;
    db.api_keys
        .iter()
        .any(|k| k.token_sha256 == hash && k.revoked_at.is_none() && k.scope == "staff")
}

async fn computer_status(State(ctx): State<Arc<ApiCtx>>, headers: HeaderMap) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/computer/status", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let db = ctx.db.lock().await;
    let status = crate::computer::status_with(
        db.settings.computer_enabled,
        db.settings.computer_scope.clone(),
        &ctx.paths,
    );
    drop(db);
    log_request(&ctx, Some(key), "GET", "/v1/computer/status", 200).await;
    (StatusCode::OK, Json(status)).into_response()
}

async fn run_computer_tool(
    ctx: &Arc<ApiCtx>,
    tool: &str,
    arguments: &Value,
) -> Result<Value, String> {
    let Some(short) = crate::computer::tool_name_short(tool) else {
        return Err(format!("Outil Computer Use inconnu : {tool}"));
    };
    crate::computer::run_tool(
        &ctx.app,
        &ctx.db,
        &ctx.paths,
        &ctx.approvals,
        short,
        arguments,
        false,
    )
    .await
}

async fn computer_tool(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/computer/tool", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let tool = body.get("tool").and_then(|v| v.as_str()).unwrap_or("");
    let arguments = body.get("arguments").cloned().unwrap_or_else(|| json!({}));
    match run_computer_tool(&ctx, tool, &arguments).await {
        Ok(result) => {
            log_request(&ctx, Some(key), "POST", "/v1/computer/tool", 200).await;
            (StatusCode::OK, Json(result)).into_response()
        }
        Err(message) => {
            let status = if message.contains("inconnu") {
                400
            } else {
                409
            };
            log_request(&ctx, Some(key), "POST", "/v1/computer/tool", status).await;
            (
                StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST),
                Json(json!({"error": "computer", "message": message})),
            )
                .into_response()
        }
    }
}

fn cmd_result_response(res: CommandResult, ok_status: StatusCode) -> Response {
    if res.ok {
        (ok_status, Json(res.data.unwrap_or(Value::Null))).into_response()
    } else {
        (StatusCode::BAD_REQUEST, Json(json!({"error": res.code.unwrap_or_else(|| "agent".into()), "message": res.error.unwrap_or_default()}))).into_response()
    }
}

async fn list_agent_runs(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/agent/runs", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let limit = q
        .get("limit")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(30);
    let items = state
        .agent
        .runs_list(q.get("session_id").map(|s| s.as_str()), limit, false)
        .unwrap_or_default();
    drop(state);
    log_request(&ctx, Some(key), "GET", "/v1/agent/runs", 200).await;
    (StatusCode::OK, Json(json!({"items": items}))).into_response()
}

async fn create_agent_run(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/agent/runs", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let mut prompt = body
        .get("prompt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if let Some(attachments) = body.get("attachments").and_then(|v| v.as_array()) {
        if attachments.len() > 5 {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "validation", "message": "5 pièces jointes maximum par message."})),
            ).into_response();
        }
        if !attachments.is_empty() {
            let uploads = crate::sandbox::workspace_dir(&ctx.paths.data_dir).join("uploads");
            if let Err(e) = std::fs::create_dir_all(&uploads) {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error": "io", "message": e.to_string()})),
                )
                    .into_response();
            }
            let mut saved = Vec::new();
            for att in attachments {
                let raw_name = att
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("piece-jointe");
                let safe: String = raw_name
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                            c
                        } else {
                            '_'
                        }
                    })
                    .take(80)
                    .collect();
                let safe = if safe.trim().is_empty() || safe.starts_with('.') {
                    "piece-jointe".to_string()
                } else {
                    safe
                };
                let data = att.get("data").and_then(|v| v.as_str()).unwrap_or("");
                let b64 = data.split_once(',').map(|(_, b)| b).unwrap_or(data);
                let bytes = match base64::engine::general_purpose::STANDARD.decode(b64) {
                    Ok(b) => b,
                    Err(_) => {
                        return (StatusCode::BAD_REQUEST, Json(json!({"error": "validation", "message": format!("Pièce jointe invalide : {raw_name}")}))).into_response();
                    }
                };
                if bytes.is_empty() || bytes.len() > 10 * 1024 * 1024 {
                    return (StatusCode::BAD_REQUEST, Json(json!({"error": "validation", "message": format!("Pièce jointe vide ou trop volumineuse (> 10 Mo) : {raw_name}")}))).into_response();
                }
                let fname = format!(
                    "{}-{}",
                    &uuid::Uuid::new_v4().simple().to_string()[..8],
                    safe
                );
                if let Err(e) = std::fs::write(uploads.join(&fname), &bytes) {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({"error": "io", "message": e.to_string()})),
                    )
                        .into_response();
                }
                let _ = crate::workspace::sync(&ctx.paths.data_dir);
                saved.push(format!("uploads/{fname}"));
            }
            prompt.push_str("\n\nPièces jointes enregistrées dans le workspace : ");
            prompt.push_str(&saved.join(", "));
        }
    }
    let mut input = json!({"prompt": prompt, "source": "api"});
    for (from, to) in [
        ("session_id", "sessionId"),
        ("employee_id", "employeeId"),
        ("provider_id", "providerId"),
        ("model", "model"),
    ] {
        if let Some(v) = body
            .get(from)
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            input[to] = json!(v);
        }
    }
    match crate::agent::start_run(&ctx.app, &input).await {
        Ok(res) => {
            log_request(&ctx, Some(key), "POST", "/v1/agent/runs", 202).await;
            (StatusCode::ACCEPTED, Json(res)).into_response()
        }
        Err(e) => {
            log_request(&ctx, Some(key), "POST", "/v1/agent/runs", 400).await;
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "validation", "message": e})),
            )
                .into_response()
        }
    }
}

async fn stream_agent_run(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
) -> Response {
    let _key = match auth(&ctx, &headers, "GET", "/v1/agent/runs/{id}/stream", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let store = crate::agent_db::AgentStore::new(&ctx.paths.data_dir);
    if store.run_get(&id).is_none() {
        return (StatusCode::NOT_FOUND, Json(json!({"error": "not_found"}))).into_response();
    }
    let stream = futures_util::stream::unfold(
        (store, id, 0usize, 0u64, false),
        |(store, id, sent, ticks, done)| async move {
            if done {
                return None;
            }
            if ticks > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(350)).await;
            }
            let run = store.run_get(&id).unwrap_or(Value::Null);
            let live = crate::stream::get(&id);
            let status = run["status"].as_str().unwrap_or("running").to_string();
            let terminal = matches!(status.as_str(), "completed" | "failed" | "cancelled");
            let mut lines: Vec<String> = Vec::new();
            let live_len = live.chars().count();
            if live_len > sent {
                let delta: String = live.chars().skip(sent).collect();
                lines.push(json!({"type": "delta", "text": delta}).to_string());
            }
            if terminal {
                lines.push(json!({"type": "done", "status": status, "result": run["result"], "error": run["error"]}).to_string());
            } else if ticks % 4 == 0 {
                lines.push(json!({"type": "status", "status": status}).to_string());
            }
            let event = if lines.is_empty() {
                Event::default().comment("keepalive")
            } else {
                Event::default().data(lines.join("\n"))
            };
            Some((
                Ok::<Event, std::convert::Infallible>(event),
                (store, id, live_len, ticks + 1, terminal),
            ))
        },
    );
    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

async fn voice_transcribe(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/voice/transcribe", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    if body.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "validation", "message": "Audio vide."})),
        )
            .into_response();
    }
    let ct = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    let ext = if ct.contains("wav") {
        "wav"
    } else if ct.contains("ogg") {
        "ogg"
    } else if ct.contains("mp4") || ct.contains("m4a") {
        "m4a"
    } else {
        "webm"
    };
    let uploads = crate::sandbox::workspace_dir(&ctx.paths.data_dir).join("uploads");
    let _ = std::fs::create_dir_all(&uploads);
    let path = uploads.join(format!("voice-{}.{ext}", uuid::Uuid::new_v4().simple()));
    if let Err(e) = std::fs::write(&path, &body) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "io", "message": e.to_string()})),
        )
            .into_response();
    }
    let store = crate::agent_db::AgentStore::new(&ctx.paths.data_dir);
    let model = store.kv_get("voiceModelPath");
    let res = crate::voice::transcribe_file(&path, &ctx.paths.data_dir, model.as_deref()).await;
    let _ = std::fs::remove_file(&path);
    match res {
        Ok(text) => {
            log_request(&ctx, Some(key), "POST", "/v1/voice/transcribe", 200).await;
            (StatusCode::OK, Json(json!({"text": text}))).into_response()
        }
        Err(e) => {
            log_request(&ctx, Some(key), "POST", "/v1/voice/transcribe", 400).await;
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "voice", "message": e})),
            )
                .into_response()
        }
    }
}

async fn get_agent_run(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/agent/runs/{id}", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let run = state.agent.run_get(&id);
    let messages = run
        .as_ref()
        .and_then(|r| {
            r["sessionId"]
                .as_str()
                .map(|s| state.agent.messages_list(s, Some(&id)).unwrap_or_default())
        })
        .unwrap_or_default();
    drop(state);
    match run {
        Some(r) => {
            log_request(&ctx, Some(key), "GET", "/v1/agent/runs/{id}", 200).await;
            (
                StatusCode::OK,
                Json(json!({"run": r, "messages": messages})),
            )
                .into_response()
        }
        None => {
            log_request(&ctx, Some(key), "GET", "/v1/agent/runs/{id}", 404).await;
            (StatusCode::NOT_FOUND, Json(json!({"error": "not_found"}))).into_response()
        }
    }
}

async fn cancel_agent_run(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
) -> Response {
    let key = match auth(
        &ctx,
        &headers,
        "POST",
        "/v1/agent/runs/{id}/cancel",
        "staff",
    )
    .await
    {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let cancelled = state.agent.run_cancel(&id).unwrap_or(false);
    if let Some(tx) = state.run_cancels.lock().await.get(&id) {
        let _ = tx.send(true);
    }
    drop(state);
    let status = if cancelled { 200 } else { 404 };
    log_request(
        &ctx,
        Some(key),
        "POST",
        "/v1/agent/runs/{id}/cancel",
        status,
    )
    .await;
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
        Json(json!({"cancelled": cancelled, "runId": id})),
    )
        .into_response()
}

async fn list_agent_sessions(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/agent/sessions", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let limit = q
        .get("limit")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(50);
    let items = state.agent.sessions_list(limit).unwrap_or_default();
    drop(state);
    log_request(&ctx, Some(key), "GET", "/v1/agent/sessions", 200).await;
    (StatusCode::OK, Json(json!({"items": items}))).into_response()
}

async fn get_agent_session(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/agent/sessions/{id}", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let session = state.agent.session_get(&id);
    let messages = state.agent.messages_list(&id, None).unwrap_or_default();
    let runs = state
        .agent
        .runs_list(Some(&id), 50, false)
        .unwrap_or_default();
    drop(state);
    match session {
        Some(s) => {
            log_request(&ctx, Some(key), "GET", "/v1/agent/sessions/{id}", 200).await;
            (
                StatusCode::OK,
                Json(json!({"session": s, "messages": messages, "runs": runs})),
            )
                .into_response()
        }
        None => {
            log_request(&ctx, Some(key), "GET", "/v1/agent/sessions/{id}", 404).await;
            (StatusCode::NOT_FOUND, Json(json!({"error": "not_found"}))).into_response()
        }
    }
}

async fn delete_agent_session(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
) -> Response {
    let key = match auth(&ctx, &headers, "DELETE", "/v1/agent/sessions/{id}", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let res = state.agent.session_delete(&id);
    drop(state);
    match res {
        Ok(()) => {
            log_request(&ctx, Some(key), "DELETE", "/v1/agent/sessions/{id}", 200).await;
            (
                StatusCode::OK,
                Json(json!({"deleted": true, "sessionId": id})),
            )
                .into_response()
        }
        Err(e) => {
            log_request(&ctx, Some(key), "DELETE", "/v1/agent/sessions/{id}", 400).await;
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "agent", "message": e})),
            )
                .into_response()
        }
    }
}

async fn delete_goal(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
) -> Response {
    let key = match auth(&ctx, &headers, "DELETE", "/v1/goals/{id}", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let res = state.agent.goal_delete(&id);
    drop(state);
    let ok = res.is_ok();
    log_request(
        &ctx,
        Some(key),
        "DELETE",
        "/v1/goals/{id}",
        if ok { 200 } else { 400 },
    )
    .await;
    if ok {
        (StatusCode::OK, Json(json!({"deleted": true, "id": id}))).into_response()
    } else {
        (StatusCode::BAD_REQUEST, Json(json!({"error": "agent"}))).into_response()
    }
}

async fn delete_workflow(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
) -> Response {
    let key = match auth(&ctx, &headers, "DELETE", "/v1/workflows/{id}", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let res = state.agent.workflow_delete(&id);
    drop(state);
    let ok = res.is_ok();
    log_request(
        &ctx,
        Some(key),
        "DELETE",
        "/v1/workflows/{id}",
        if ok { 200 } else { 400 },
    )
    .await;
    if ok {
        (StatusCode::OK, Json(json!({"deleted": true, "id": id}))).into_response()
    } else {
        (StatusCode::BAD_REQUEST, Json(json!({"error": "agent"}))).into_response()
    }
}

async fn list_agent_tools(State(ctx): State<Arc<ApiCtx>>, headers: HeaderMap) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/agent/tools", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let items = crate::agent_tools::all_defs(&state.agent);
    drop(state);
    log_request(&ctx, Some(key), "GET", "/v1/agent/tools", 200).await;
    (StatusCode::OK, Json(json!({"items": items}))).into_response()
}

async fn list_agent_approvals(State(ctx): State<Arc<ApiCtx>>, headers: HeaderMap) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/agent/approvals", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<AppState>();
    let approvals = state.approvals.lock().await;
    let info = state.approval_info.lock().await;
    let mut items: Vec<Value> = info
        .values()
        .filter(|v| approvals.contains_key(v["id"].as_str().unwrap_or("")))
        .cloned()
        .collect();
    items.sort_by_key(|v| v["createdAt"].as_i64().unwrap_or(0));
    drop(info);
    drop(approvals);
    log_request(&ctx, Some(key), "GET", "/v1/agent/approvals", 200).await;
    (StatusCode::OK, Json(json!({"items": items}))).into_response()
}

async fn resolve_agent_approval(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/agent/approvals/{id}", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let allow = body.get("allow").and_then(|v| v.as_bool()).unwrap_or(false);
    let scope = body.get("scope").and_then(|v| v.as_str());
    let resolved = crate::agent::resolve_approval_scoped(
        &ctx.app,
        &ctx.approvals,
        &id,
        allow,
        if allow { scope } else { None },
    )
    .await;
    log_request(
        &ctx,
        Some(key),
        "POST",
        "/v1/agent/approvals/{id}",
        if resolved { 200 } else { 404 },
    )
    .await;
    if resolved {
        (
            StatusCode::OK,
            Json(json!({"resolved": true, "id": id, "allow": allow})),
        )
            .into_response()
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(json!({"resolved": false, "id": id})),
        )
            .into_response()
    }
}

async fn list_agent_audit(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/agent/audit", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let limit = q
        .get("limit")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(100);
    let items = state
        .agent
        .audit_list(
            limit,
            q.get("tool").map(|s| s.as_str()),
            q.get("status").map(|s| s.as_str()),
        )
        .unwrap_or_default();
    drop(state);
    log_request(&ctx, Some(key), "GET", "/v1/agent/audit", 200).await;
    (StatusCode::OK, Json(json!({"items": items}))).into_response()
}

async fn list_goals(State(ctx): State<Arc<ApiCtx>>, headers: HeaderMap) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/goals", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let items = state.agent.goals_list();
    drop(state);
    log_request(&ctx, Some(key), "GET", "/v1/goals", 200).await;
    (StatusCode::OK, Json(json!({"items": items}))).into_response()
}

async fn create_goal(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/goals", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let res = crate::agent::handle_command(ctx.app.clone(), &state, "goal.save", &body)
        .await
        .unwrap_or(CommandResult::err("Erreur interne", "agent"));
    drop(state);
    let status = if res.ok { 201 } else { 400 };
    log_request(&ctx, Some(key), "POST", "/v1/goals", status).await;
    cmd_result_response(res, StatusCode::CREATED)
}

async fn list_workflows(State(ctx): State<Arc<ApiCtx>>, headers: HeaderMap) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/workflows", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let items = state.agent.workflows_list();
    drop(state);
    log_request(&ctx, Some(key), "GET", "/v1/workflows", 200).await;
    (StatusCode::OK, Json(json!({"items": items}))).into_response()
}

async fn create_workflow(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/workflows", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let res = crate::agent::handle_command(ctx.app.clone(), &state, "workflow.save", &body)
        .await
        .unwrap_or(CommandResult::err("Erreur interne", "agent"));
    drop(state);
    let status = if res.ok { 201 } else { 400 };
    log_request(&ctx, Some(key), "POST", "/v1/workflows", status).await;
    cmd_result_response(res, StatusCode::CREATED)
}

async fn run_workflow(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/workflows/{id}/run", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let res =
        crate::agent::handle_command(ctx.app.clone(), &state, "workflow.run", &json!({"id": id}))
            .await
            .unwrap_or(CommandResult::err("Erreur interne", "agent"));
    drop(state);
    let status = if res.ok { 202 } else { 400 };
    log_request(&ctx, Some(key), "POST", "/v1/workflows/{id}/run", status).await;
    cmd_result_response(res, StatusCode::ACCEPTED)
}

async fn inbound_hook(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    AxPath(secret): AxPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let state = ctx.app.state::<crate::store::AppState>();
    let expected = crate::agent::inbound_secret(&state.agent);
    if !constant_time_eq(&secret, &expected) {
        drop(state);
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error": "forbidden", "message": "Secret de webhook invalide"})),
        )
            .into_response();
    }
    if let Some(sig) = headers
        .get("x-wroom-signature")
        .and_then(|v| v.to_str().ok())
    {
        let raw = sig
            .trim()
            .strip_prefix("sha256=")
            .unwrap_or(sig.trim())
            .to_ascii_lowercase();
        let expected_sig = hmac_sha256_hex(expected.as_bytes(), body.to_string().as_bytes());
        if !constant_time_eq(&raw, &expected_sig) {
            drop(state);
            return (
                StatusCode::FORBIDDEN,
                Json(json!({"error": "forbidden", "message": "Signature HMAC invalide"})),
            )
                .into_response();
        }
    }
    let result = if let Some(wid) = body
        .get("workflow_id")
        .or_else(|| body.get("workflowId"))
        .and_then(|v| v.as_str())
    {
        crate::agent::handle_command(ctx.app.clone(), &state, "workflow.run", &json!({"id": wid}))
            .await
            .unwrap_or(CommandResult::err("Erreur interne", "agent"))
    } else {
        let prompt = body
            .get("prompt")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let session_id = body
            .get("session_id")
            .or_else(|| body.get("sessionId"))
            .and_then(|v| v.as_str());
        match crate::agent::start_run(
            &ctx.app,
            &json!({"prompt": prompt, "source": "webhook", "sessionId": session_id}),
        )
        .await
        {
            Ok(v) => CommandResult::ok(v),
            Err(e) => CommandResult::err(e, "agent"),
        }
    };
    drop(state);
    if result.ok {
        (
            StatusCode::ACCEPTED,
            Json(result.data.unwrap_or(Value::Null)),
        )
            .into_response()
    } else {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": result.code, "message": result.error})),
        )
            .into_response()
    }
}

async fn whatsapp_verify(
    State(ctx): State<Arc<ApiCtx>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let mode = q
        .get("hub.mode")
        .or_else(|| q.get("hub_mode"))
        .map(|s| s.as_str())
        .unwrap_or("");
    let token = q
        .get("hub.verify_token")
        .or_else(|| q.get("hub_verify_token"))
        .map(|s| s.as_str())
        .unwrap_or("");
    let challenge = q
        .get("hub.challenge")
        .or_else(|| q.get("hub_challenge"))
        .cloned()
        .unwrap_or_default();
    if mode != "subscribe" || token.is_empty() {
        return (StatusCode::FORBIDDEN, "verification failed").into_response();
    }
    let state = ctx.app.state::<crate::store::AppState>();
    let connectors = state.agent.connectors_list(true).unwrap_or_default();
    drop(state);
    for c in connectors
        .iter()
        .filter(|c| c["kind"].as_str() == Some("whatsapp"))
    {
        let id = c["id"].as_str().unwrap_or("");
        let secret_id = crate::connectors::secret_id(id, "verifyToken");
        if crate::worker::secret_equals(&secret_id, token, &format!("connector:{id}"))
            .await
            .unwrap_or(false)
        {
            return (StatusCode::OK, challenge).into_response();
        }
    }
    (StatusCode::FORBIDDEN, "verification failed").into_response()
}

async fn whatsapp_webhook(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let state = ctx.app.state::<crate::store::AppState>();
    let connectors = state.agent.connectors_list(true).unwrap_or_default();
    drop(state);
    let messages = crate::connectors::parse_whatsapp_webhook(&body);
    let sig_header = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string());
    for (phone_id, from, text) in messages {
        let Some(conn) = connectors.iter().find(|c| {
            c["kind"].as_str() == Some("whatsapp")
                && c["config"]["phoneNumberId"].as_str() == Some(phone_id.as_str())
        }) else {
            continue;
        };
        let id = conn["id"].as_str().unwrap_or("");
        let secret_id = crate::connectors::secret_id(id, "appSecret");
        let check = match crate::worker::secret_hmac_check(
            &secret_id,
            &body.to_string(),
            sig_header.as_deref(),
            &format!("connector:{id}"),
        )
        .await
        {
            Ok(check) => check,
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error": "worker_unavailable", "message": e})),
                )
                    .into_response()
            }
        };
        if check.get("present").and_then(|v| v.as_bool()) == Some(true)
            && check.get("valid").and_then(|v| v.as_bool()) != Some(true)
        {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": "forbidden",
                    "message": "Signature X-Hub-Signature-256 invalide"
                })),
            )
                .into_response();
        }
        let input = json!({
            "prompt": text,
            "source": "whatsapp",
            "replyTo": {"kind": "whatsapp", "connectorId": id, "to": from}
        });
        let _ = crate::agent::start_run(&ctx.app, &input).await;
    }
    // Notes vocales WhatsApp : téléchargement + transcription locale via le worker isolé.
    let audio_messages = crate::connectors::parse_whatsapp_audio_webhook(&body);
    if !audio_messages.is_empty() {
        let data_dir = ctx
            .app
            .state::<crate::store::AppState>()
            .paths
            .data_dir
            .clone();
        for (phone_id, from, media_id, _mime) in audio_messages {
            let Some(conn) = connectors.iter().find(|c| {
                c["kind"].as_str() == Some("whatsapp")
                    && c["config"]["phoneNumberId"].as_str() == Some(phone_id.as_str())
            }) else {
                continue;
            };
            let id = conn["id"].as_str().unwrap_or("");
            let secret_id = crate::connectors::secret_id(id, "appSecret");
            let check = match crate::worker::secret_hmac_check(
                &secret_id,
                &body.to_string(),
                sig_header.as_deref(),
                &format!("connector:{id}"),
            )
            .await
            {
                Ok(check) => check,
                Err(e) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({"error": "worker_unavailable", "message": e})),
                    )
                        .into_response();
                }
            };
            if check.get("present").and_then(|v| v.as_bool()) == Some(true)
                && check.get("valid").and_then(|v| v.as_bool()) != Some(true)
            {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({
                        "error": "forbidden",
                        "message": "Signature X-Hub-Signature-256 invalide"
                    })),
                )
                    .into_response();
            }
            if let Ok(text) =
                crate::worker::whatsapp_audio_transcribe(&data_dir, id, &media_id).await
            {
                let text = text.trim();
                if !text.is_empty() {
                    let input = json!({
                        "prompt": text,
                        "source": "whatsapp",
                        "replyTo": {"kind": "whatsapp", "connectorId": id, "to": from}
                    });
                    let _ = crate::agent::start_run(&ctx.app, &input).await;
                }
            }
        }
    }
    (StatusCode::OK, "EVENT_RECEIVED").into_response()
}

fn hex_decode(raw: &str) -> Option<Vec<u8>> {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();
    if clean.is_empty() || clean.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    let bytes = clean.as_bytes();
    for i in (0..bytes.len()).step_by(2) {
        let hi = (bytes[i] as char).to_digit(16)? as u8;
        let lo = (bytes[i + 1] as char).to_digit(16)? as u8;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

/// Verifies a Discord Ed25519 interaction signature using openssl (raw 32-byte public key).
fn verify_ed25519(public_hex: &str, message: &[u8], signature_hex: &str) -> bool {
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
        "wroom-discord-verify-{}",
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
    let _ = std::fs::write(&msg_file, message);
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

async fn slack_events(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let body_str = String::from_utf8_lossy(&body).to_string();
    let ts = headers
        .get("x-slack-request-timestamp")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let sig = headers
        .get("x-slack-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let ts_num: i64 = ts.parse().unwrap_or(0);
    let now = chrono::Utc::now().timestamp();
    if ts_num == 0 || (now - ts_num).abs() > 300 || sig.is_empty() {
        return (StatusCode::UNAUTHORIZED, "invalid slack signature").into_response();
    }
    let state = ctx.app.state::<crate::store::AppState>();
    let connectors = state.agent.connectors_list(true).unwrap_or_default();
    drop(state);
    let base = format!("v0:{ts}:{body_str}");
    let mut matched: Option<(String, Value)> = None;
    for c in connectors
        .iter()
        .filter(|c| c["kind"].as_str() == Some("slack"))
    {
        let id = c["id"].as_str().unwrap_or("").to_string();
        let sid = crate::connectors::secret_id(&id, "signingSecret");
        if let Ok(chk) = crate::worker::secret_hmac_check_prefix(
            &sid,
            &base,
            Some(sig),
            "v0=",
            &format!("connector:{id}"),
        )
        .await
        {
            if chk.get("present").and_then(|v| v.as_bool()) == Some(true)
                && chk.get("valid").and_then(|v| v.as_bool()) == Some(true)
            {
                matched = Some((id, c.clone()));
                break;
            }
        }
    }
    let Some((connector_id, _row)) = matched else {
        return (StatusCode::UNAUTHORIZED, "invalid slack signature").into_response();
    };
    let v: Value = serde_json::from_str(&body_str).unwrap_or(Value::Null);
    if v["type"].as_str() == Some("url_verification") {
        return (
            StatusCode::OK,
            v["challenge"].as_str().unwrap_or("").to_string(),
        )
            .into_response();
    }
    if v["type"].as_str() == Some("event_callback") {
        let ev = &v["event"];
        let is_msg = ev["type"].as_str() == Some("message");
        let is_bot = ev.get("bot_id").is_some()
            || ev.get("subtype").and_then(|s| s.as_str()) == Some("bot_message");
        let text = ev["text"].as_str().unwrap_or("").trim().to_string();
        if is_msg && !is_bot && !text.is_empty() {
            let channel = ev["channel"].as_str().unwrap_or("");
            let _ = crate::agent::start_run(&ctx.app, &json!({
                "prompt": text,
                "source": "slack",
                "replyTo": {"kind": "slack", "connectorId": connector_id, "channel": channel, "user": ev["user"]}
            })).await;
        }
    }
    (StatusCode::OK, "ok").into_response()
}

async fn discord_interactions(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let ts = headers
        .get("x-signature-timestamp")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let sig = headers
        .get("x-signature-ed25519")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if ts.is_empty() || sig.is_empty() {
        return (StatusCode::UNAUTHORIZED, "missing discord signature").into_response();
    }
    let state = ctx.app.state::<crate::store::AppState>();
    let connectors = state.agent.connectors_list(true).unwrap_or_default();
    drop(state);
    let mut message = Vec::with_capacity(ts.len() + body.len());
    message.extend_from_slice(ts.as_bytes());
    message.extend_from_slice(&body);
    let mut matched: Option<(String, Value)> = None;
    for c in connectors
        .iter()
        .filter(|c| c["kind"].as_str() == Some("discord"))
    {
        let public_key = c
            .pointer("/config/publicKey")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if !public_key.is_empty() && verify_ed25519(public_key, &message, sig) {
            matched = Some((c["id"].as_str().unwrap_or("").to_string(), c.clone()));
            break;
        }
    }
    let Some((connector_id, row)) = matched else {
        return (StatusCode::UNAUTHORIZED, "invalid discord signature").into_response();
    };
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let typ = v["type"].as_u64().unwrap_or(0);
    if typ == 1 {
        return (StatusCode::OK, Json(json!({"type": 1}))).into_response();
    }
    let data = &v["data"];
    let mut prompt = data["name"].as_str().unwrap_or("").to_string();
    if let Some(opts) = data["options"].as_array() {
        for o in opts {
            if let Some(val) = o["value"].as_str() {
                prompt.push(' ');
                prompt.push_str(val);
            }
        }
    }
    if prompt.trim().is_empty() {
        prompt = data["custom_id"]
            .as_str()
            .unwrap_or("Bonjour Wroom")
            .to_string();
    }
    let channel = row
        .pointer("/config/channelId")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let _ = crate::agent::start_run(&ctx.app, &json!({
        "prompt": prompt.trim(),
        "source": "discord",
        "replyTo": {"kind": "discord", "connectorId": connector_id, "channelId": channel, "user": v["member"]["user"]["username"]}
    })).await;
    (
        StatusCode::OK,
        Json(json!({"type": 4, "data": {"content": "Wroom traite votre demande…"}})),
    )
        .into_response()
}

async fn pwa_app() -> Response {
    (
        [
            (
                reqwest::header::CONTENT_TYPE.as_str(),
                "text/html; charset=utf-8",
            ),
            (reqwest::header::CACHE_CONTROL.as_str(), "no-cache"),
        ],
        PWA_HTML,
    )
        .into_response()
}

async fn pwa_manifest() -> Response {
    (
        [(
            reqwest::header::CONTENT_TYPE.as_str(),
            "application/manifest+json",
        )],
        PWA_MANIFEST,
    )
        .into_response()
}

async fn pwa_sw() -> Response {
    (
        [
            (
                reqwest::header::CONTENT_TYPE.as_str(),
                "application/javascript; charset=utf-8",
            ),
            (reqwest::header::CACHE_CONTROL.as_str(), "no-cache"),
        ],
        PWA_SW,
    )
        .into_response()
}

async fn pwa_icon() -> Response {
    (
        [
            (reqwest::header::CONTENT_TYPE.as_str(), "image/png"),
            (
                reqwest::header::CACHE_CONTROL.as_str(),
                "public, max-age=86400",
            ),
        ],
        &include_bytes!("../../src/renderer/assets/logo.png")[..],
    )
        .into_response()
}

const PWA_MANIFEST: &str = r##"{"name":"Wroom","short_name":"Wroom","description":"Agent personnel local-first Wroom","start_url":"/app","scope":"/app","display":"standalone","background_color":"#0f172a","theme_color":"#2563eb","icons":[{"src":"/app/icon.png","sizes":"512x512","type":"image/png","purpose":"any maskable"}]}"##;

const PWA_SW: &str = r##"const CACHE = 'wroom-pwa-v2';
self.addEventListener('install', (e) => { e.waitUntil(caches.open(CACHE).then((c) => c.add('/app')).catch(() => undefined)); self.skipWaiting(); });
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()));
self.addEventListener('fetch', (e) => {
  if (e.request.method !== 'GET') return;
  e.respondWith(fetch(e.request).catch(() => caches.match(e.request)));
});
self.addEventListener('push', (e) => {
  let d = {};
  try { d = e.data ? e.data.json() : {}; } catch (_) { if (e.data) d = { body: e.data.text() }; }
  const opts = {
    body: d.body || '', icon: d.icon || '/app/icon.png', badge: '/app/icon.png', tag: d.tag || 'wroom',
    data: { url: d.url || '/app', approvalId: d.approvalId || null, tool: d.tool || null }
  };
  if (d.approvalId) opts.actions = [{ action: 'approve', title: 'Autoriser' }, { action: 'deny', title: 'Refuser' }];
  e.waitUntil(self.registration.showNotification(d.title || 'Wroom', opts));
});
self.addEventListener('notificationclick', (e) => {
  e.notification.close();
  const data = e.notification.data || {};
  const target = data.url || '/app';
  if (data.approvalId && (e.action === 'approve' || e.action === 'deny')) {
    const allow = e.action === 'approve';
    e.waitUntil(self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((cs) => {
      if (!cs.length) return self.clients.openWindow(target + '?approval=' + encodeURIComponent(data.approvalId) + '&allow=' + (allow ? '1' : '0'));
      for (const c of cs) c.postMessage({ type: 'approval', id: data.approvalId, allow });
      for (const c of cs) { if (c.url.includes('/app') && 'focus' in c) return c.focus(); }
      return self.clients.openWindow(target);
    }));
    return;
  }
  e.waitUntil(self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((cs) => {
    for (const c of cs) { if (c.url.includes('/app') && 'focus' in c) return c.focus(); }
    return self.clients.openWindow(target);
  }));
});
"##;

const PWA_HTML: &str = r##"<!doctype html>
<html lang="fr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<meta name="theme-color" content="#2563eb">
<meta name="apple-mobile-web-app-capable" content="yes">
<title>Wroom — Agent</title>
<link rel="manifest" href="/app/manifest.webmanifest">
<link rel="apple-touch-icon" href="/app/icon.png">
<style>
:root { color-scheme: light dark; --bg:#f6f7fb; --card:#ffffff; --ink:#141a2e; --muted:#5b647c; --accent:#2563eb; --line:#e3e6ef; }
@media (prefers-color-scheme: dark) { :root { --bg:#0b1020; --card:#141b31; --ink:#eef2ff; --muted:#9aa5c4; --accent:#60a5fa; --line:#25304f; } }
* { box-sizing: border-box; }
body { margin:0; background:var(--bg); color:var(--ink); font:15px/1.5 system-ui,-apple-system,Segoe UI,sans-serif; display:flex; flex-direction:column; height:100dvh; }
header { display:flex; align-items:center; gap:10px; padding:12px 14px; border-bottom:1px solid var(--line); background:var(--card); position:sticky; top:0; }
header img { width:34px; height:34px; border-radius:10px; }
header h1 { font-size:17px; margin:0; flex:1; }
header button.ghost { padding:8px 10px; }
button { font:inherit; border:0; border-radius:12px; padding:10px 14px; background:var(--accent); color:#fff; font-weight:600; cursor:pointer; }
button.ghost { background:transparent; color:var(--muted); border:1px solid var(--line); }
button:disabled { opacity:.5; }
#auth { margin:24px auto; max-width:420px; padding:18px; background:var(--card); border:1px solid var(--line); border-radius:16px; display:flex; flex-direction:column; gap:10px; }
input, textarea { font:inherit; width:100%; padding:11px 12px; border-radius:12px; border:1px solid var(--line); background:var(--bg); color:var(--ink); }
#main { display:none; flex-direction:column; flex:1; min-height:0; }
#log { flex:1; overflow-y:auto; padding:14px; display:flex; flex-direction:column; gap:10px; max-width:860px; width:100%; margin:0 auto; }
.msg { padding:10px 13px; border-radius:14px; white-space:pre-wrap; word-break:break-word; max-width:92%; }
.msg.user { align-self:flex-end; background:var(--accent); color:#fff; }
.msg.assistant { align-self:flex-start; background:var(--card); border:1px solid var(--line); }
.msg.status { align-self:flex-start; color:var(--muted); font-size:13px; padding:4px 2px; }
.msg.error { align-self:flex-start; background:#fee2e2; color:#991b1b; }
#composer { border-top:1px solid var(--line); background:var(--card); padding:10px 12px calc(10px + env(safe-area-inset-bottom)); display:flex; gap:8px; align-items:flex-end; max-width:860px; width:100%; margin:0 auto; }
#composer textarea { resize:none; min-height:46px; max-height:140px; }
.hint { color:var(--muted); font-size:12px; }
#approvals { display:flex; flex-direction:column; gap:8px; padding:0 12px; max-width:860px; width:100%; margin:8px auto 0; }
#files { display:flex; flex-wrap:wrap; gap:6px; padding:8px 12px 0; max-width:860px; width:100%; margin:0 auto; }
#composer button.ghost { padding:9px 10px; }
.file-chip { display:inline-flex; align-items:center; gap:6px; padding:5px 9px; border:1px solid var(--line); border-radius:999px; background:var(--card); font-size:12px; max-width:220px; }
.file-chip span { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
.file-chip button { background:transparent; color:var(--muted); padding:0 2px; font-size:14px; }
#composer.recording { box-shadow: inset 0 0 0 2px #ef4444; }
#composer.dragging { box-shadow: inset 0 0 0 2px var(--accent); }
#queueBadge { font-size:11px; color:#b45309; }
#sessionsPanel { display:none; padding:10px 12px; border-bottom:1px solid var(--line); background:var(--card); max-width:860px; width:100%; margin:0 auto; max-height:45vh; overflow:auto; }
#sessionsPanel.open { display:block; }
#sessionsPanel h2 { font-size:14px; margin:6px 0; }
.session-item { display:flex; flex-direction:column; width:100%; text-align:left; background:var(--bg); color:var(--ink); border:1px solid var(--line); margin:4px 0; padding:8px 10px; font-weight:500; }
.queued-item { display:flex; gap:8px; align-items:center; font-size:12px; color:var(--muted); padding:4px 0; border-bottom:1px dashed var(--line); }
.queued-item span { flex:1; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
.approval { background:var(--card); border:1px solid #f59e0b; border-radius:14px; padding:12px; display:flex; flex-direction:column; gap:8px; }
.approval .tool { font-weight:700; font-size:14px; }
.approval pre { margin:0; white-space:pre-wrap; word-break:break-word; font-size:12px; color:var(--muted); max-height:120px; overflow:auto; }
.approval .actions { display:flex; gap:8px; }
.approval button.deny { background:transparent; color:var(--muted); border:1px solid var(--line); }
</style>
</head>
<body>
<header><img src="/app/icon.png" alt=""><h1>Wroom</h1><span id="queueBadge"></span><button class="ghost" id="sessionsBtn" title="Conversations et file d'attente">💬</button><button class="ghost" id="browserBtn" title="Voir le navigateur piloté">📺</button><button class="ghost" id="notifBtn" title="Activer les notifications">🔕</button><button class="ghost" id="newBtn" style="display:none">Nouvelle</button></header>
<div id="auth">
  <strong>Connexion à Wroom</strong>
  <p class="hint">Entrez une clé API Wroom de portée <b>staff</b> (Réglages › API &amp; agent). Elle reste sur cet appareil.</p>
  <input id="key" type="password" placeholder="wsk_…" autocomplete="off">
  <button id="loginBtn">Se connecter</button>
  <p class="hint" id="authMsg"></p>
</div>
<div id="main">
  <div id="browserView" style="display:none;padding:10px 12px 0;max-width:860px;width:100%;margin:0 auto;">
    <div style="display:flex;align-items:center;gap:8px;margin-bottom:6px;"><strong style="font-size:13px">Navigateur piloté</strong><span class="hint" id="browserMsg"></span><button class="ghost" id="browserClose" style="margin-left:auto;padding:4px 8px;font-size:12px">Fermer</button></div>
    <img id="browserShot" alt="Capture du navigateur" style="width:100%;border-radius:12px;border:1px solid var(--line);display:block">
  </div>
  <div id="sessionsPanel">
    <div style="display:flex;align-items:center"><h2 style="flex:1">Conversations</h2><button class="ghost" id="sessionsClose" style="padding:4px 8px;font-size:12px">Fermer</button></div>
    <h2>File d'attente hors ligne</h2>
    <div id="queueList"></div>
    <h2>Conversations récentes</h2>
    <div id="sessionsList"></div>
  </div>
  <div id="approvals"></div>
  <div id="log"></div>
  <div id="files"></div>
  <div id="composer">
    <button class="ghost" id="fileBtn" title="Joindre des fichiers (photos, PDF, documents…)">📎</button>
    <button class="ghost" id="cameraBtn" title="Prendre une photo">📷</button>
    <button class="ghost" id="micBtn" title="Dicter un message">🎤</button>
    <textarea id="prompt" rows="1" placeholder="Décrivez votre objectif…"></textarea>
    <button id="sendBtn">Envoyer</button>
    <button class="ghost" id="speakBtn" title="Lire les réponses à voix haute">🔈</button>
  </div>
  <input id="fileInput" type="file" multiple style="display:none">
  <input id="cameraInput" type="file" accept="image/*" capture="environment" style="display:none">
</div>
<script>
const LS_KEY = 'wroom_pwa_key', LS_SESSION = 'wroom_pwa_session', LS_QUEUE = 'wroom_pwa_queue';
const $ = (id) => document.getElementById(id);
let key = localStorage.getItem(LS_KEY) || '';
let sessionId = localStorage.getItem(LS_SESSION) || '';
let offlineQueue = [];
try { offlineQueue = JSON.parse(localStorage.getItem(LS_QUEUE) || '[]') || []; } catch (e) { offlineQueue = []; }
function saveQueue() { try { localStorage.setItem(LS_QUEUE, JSON.stringify(offlineQueue)); } catch (e) {} renderQueue(); }
function renderQueue() {
  const b = $('queueBadge'); if (b) b.textContent = offlineQueue.length ? ('⏳ ' + offlineQueue.length + ' hors ligne') : '';
  const list = $('queueList'); if (!list) return;
  list.innerHTML = '';
  if (!offlineQueue.length) { const p = document.createElement('p'); p.className = 'hint'; p.textContent = 'Aucun message en attente.'; list.appendChild(p); return; }
  offlineQueue.forEach((item, idx) => {
    const row = document.createElement('div'); row.className = 'queued-item';
    const txt = document.createElement('span'); txt.textContent = (item.body && item.body.prompt) || 'Message';
    const rm = document.createElement('button'); rm.className = 'ghost'; rm.style.padding = '3px 7px'; rm.style.fontSize = '11px'; rm.textContent = 'Retirer';
    rm.onclick = () => { offlineQueue.splice(idx, 1); saveQueue(); };
    row.append(txt, rm); list.appendChild(row);
  });
}
async function loadSessions() {
  const box = $('sessionsList'); if (!box) return;
  box.innerHTML = '<p class="hint">Chargement…</p>';
  try {
    const data = await api('/v1/agent/sessions?limit=30');
    const items = data.items || [];
    box.innerHTML = '';
    if (!items.length) { box.innerHTML = '<p class="hint">Aucune conversation.</p>'; return; }
    for (const s of items) {
      const b = document.createElement('button'); b.className = 'session-item';
      const title = document.createElement('strong'); title.textContent = s.title || 'Conversation';
      const meta = document.createElement('span'); meta.className = 'hint'; meta.textContent = (s.messageCount || 0) + ' message(s) · ' + new Date(s.updatedAt || s.createdAt || Date.now()).toLocaleString();
      b.append(title, meta);
      b.onclick = async () => {
        try {
          const d = await api('/v1/agent/sessions/' + encodeURIComponent(s.id));
          sessionId = s.id; localStorage.setItem(LS_SESSION, sessionId);
          $('log').textContent = '';
          for (const m of (d.messages || [])) {
            if (m.role === 'tool') { add('status', 'Outil : ' + (m.toolName || '') + ' — ' + String(m.content || '').slice(0, 160)); continue; }
            add(m.role === 'user' ? 'user' : 'assistant', m.content || '');
          }
          $('sessionsPanel').classList.remove('open');
          $('log').scrollTop = $('log').scrollHeight;
        } catch (e) { add('error', e.message || String(e)); }
      };
      box.appendChild(b);
    }
  } catch (e) { box.innerHTML = '<p class="hint">Conversations indisponibles hors ligne.</p>'; }
}
$('sessionsBtn').onclick = () => { $('sessionsPanel').classList.toggle('open'); if ($('sessionsPanel').classList.contains('open')) { renderQueue(); loadSessions(); } };
$('sessionsClose').onclick = () => $('sessionsPanel').classList.remove('open');
function add(cls, text) { const d = document.createElement('div'); d.className = 'msg ' + cls; d.textContent = text; $('log').appendChild(d); $('log').scrollTop = $('log').scrollHeight; return d; }
function showMain(on) { $('main').style.display = on ? 'flex' : 'none'; $('auth').style.display = on ? 'none' : 'flex'; $('newBtn').style.display = on ? 'inline-block' : 'none'; }
async function api(path, opts = {}) {
  const r = await fetch(path, { ...opts, headers: { 'Content-Type': 'application/json', 'Authorization': 'Bearer ' + key, ...(opts.headers || {}) } });
  const t = await r.text(); let d = {}; try { d = JSON.parse(t); } catch (e) {}
  if (!r.ok) throw new Error(d.message || d.error || ('HTTP ' + r.status));
  return d;
}
function login() {
  key = $('key').value.trim();
  if (!key) { $('authMsg').textContent = 'Clé requise.'; return; }
  localStorage.setItem(LS_KEY, key);
  showMain(true);
  renderQueue();
}
let pendingFiles = [];
let speakOn = false;
function renderFiles() {
  const box = $('files'); box.innerHTML = '';
  pendingFiles.forEach((f, i) => {
    const chip = document.createElement('div'); chip.className = 'file-chip';
    const label = document.createElement('span'); label.textContent = f.name;
    const rm = document.createElement('button'); rm.type = 'button'; rm.textContent = '✕'; rm.title = 'Retirer';
    rm.onclick = () => { pendingFiles.splice(i, 1); renderFiles(); };
    chip.append(label, rm); box.appendChild(chip);
  });
}
function readFileData(file) {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result || ''));
    r.onerror = () => reject(r.error);
    r.readAsDataURL(file);
  });
}
function addSpeak(text) {
  if (!speakOn || !('speechSynthesis' in window)) return;
  try { speechSynthesis.speak(new SpeechSynthesisUtterance(String(text || '').slice(0, 1200))); } catch (e) {}
}
async function pollRunFallback(rid, status, assistantEl) {
  for (;;) {
    await new Promise((r) => setTimeout(r, 1200));
    const st = await api('/v1/agent/runs/' + encodeURIComponent(rid));
    const run = st.run || {};
    if (run.status === 'completed') { status.remove(); assistantEl.style.display = 'block'; assistantEl.textContent = run.result || 'Terminé.'; addSpeak(assistantEl.textContent); break; }
    if (run.status === 'failed' || run.status === 'cancelled') { status.remove(); assistantEl.remove(); add('error', run.error || ('Exécution ' + run.status)); break; }
    const msgs = st.messages || [];
    const tool = msgs.filter((m) => m.role === 'tool').slice(-1)[0];
    if (tool) status.textContent = 'Outil : ' + (tool.toolName || '') + ' (' + (tool.ok === false ? 'erreur' : 'ok') + ')';
  }
}
async function streamRun(rid, status, assistantEl) {
  let resp;
  try {
    resp = await fetch('/v1/agent/runs/' + encodeURIComponent(rid) + '/stream', { headers: { 'Authorization': 'Bearer ' + key, 'Accept': 'text/event-stream' } });
  } catch (e) { resp = null; }
  if (!resp || !resp.ok || !resp.body) {
    return pollRunFallback(rid, status, assistantEl);
  }
  const reader = resp.body.getReader();
  const decoder = new TextDecoder();
  let buf = '', live = '', final = null, spokenUntil = 0;
  for (;;) {
    const chunk = await reader.read();
    if (chunk.done) break;
    buf += decoder.decode(chunk.value, { stream: true });
    const blocks = buf.split('\n\n');
    buf = blocks.pop() || '';
    for (const block of blocks) {
      const dataLines = block.split('\n').filter((l) => l.startsWith('data:')).map((l) => l.slice(5).trim());
      if (!dataLines.length) continue;
      for (const raw of dataLines.join('\n').split('\n')) {
        if (!raw) continue;
        let ev = null;
        try { ev = JSON.parse(raw); } catch (e) { continue; }
        if (ev.type === 'delta') {
          live += ev.text || '';
          if (live) { assistantEl.style.display = 'block'; assistantEl.textContent = live; status.textContent = 'Réponse en cours…'; }
          if (speakOn) {
            for (;;) {
              const rest = live.slice(spokenUntil);
              const m = rest.match(/^[\s\S]*?[.!?…](\s|$)/);
              if (!m) break;
              const sentence = m[0].trim();
              if (sentence) addSpeak(sentence);
              spokenUntil += m[0].length;
            }
          }
        } else if (ev.type === 'status') {
          status.textContent = 'Wroom réfléchit…';
        } else if (ev.type === 'done') {
          final = ev;
        }
      }
    }
    if (final) break;
  }
  if (!final) return pollRunFallback(rid, status, assistantEl);
  status.remove();
  if (final.status === 'completed') {
    assistantEl.style.display = 'block';
    const full = final.result || live || 'Terminé.';
    assistantEl.textContent = full;
    if (speakOn) {
      const rest = full.slice(spokenUntil);
      if (rest.trim()) addSpeak(rest);
    }
  } else {
    assistantEl.remove();
    add('error', final.error || ('Exécution ' + final.status));
  }
}
async function send() {
  const text = $('prompt').value.trim();
  if (!text && !pendingFiles.length) return;
  $('prompt').value = ''; $('prompt').style.height = 'auto';
  add('user', text || ('📎 ' + pendingFiles.map((f) => f.name).join(', ')));
  const status = add('status', 'Wroom réfléchit…');
  $('sendBtn').disabled = true;
  const assistantEl = document.createElement('div');
  assistantEl.className = 'msg assistant'; assistantEl.style.display = 'none';
  $('log').appendChild(assistantEl);
  const body = { prompt: text || 'Analyse les pièces jointes.', source: 'pwa' };
  if (sessionId) body.session_id = sessionId;
  if (pendingFiles.length) body.attachments = pendingFiles.map((f) => ({ name: f.name, mime: f.mime, data: f.data }));
  pendingFiles = []; renderFiles();
  try {
    const started = await api('/v1/agent/runs', { method: 'POST', body: JSON.stringify(body) });
    if (started.sessionId) { sessionId = started.sessionId; localStorage.setItem(LS_SESSION, sessionId); }
    await streamRun(started.runId, status, assistantEl);
  } catch (e) {
    const msg = String(e && e.message ? e.message : e);
    const offline = !navigator.onLine || /failed to fetch|network|load failed|fetch/i.test(msg);
    if (offline) {
      offlineQueue.push({ body, ts: Date.now() });
      saveQueue();
      status.textContent = 'Hors ligne — message conservé et envoyé dès le retour du réseau.';
      assistantEl.remove();
    } else {
      status.remove(); assistantEl.remove(); add('error', msg);
    }
  }
  $('sendBtn').disabled = false;
}
async function flushQueue() {
  if (!navigator.onLine || !key || !offlineQueue.length || $('main').style.display === 'none') return;
  const item = offlineQueue[0];
  const status = add('status', 'Envoi du message en attente…');
  const assistantEl = document.createElement('div');
  assistantEl.className = 'msg assistant'; assistantEl.style.display = 'none';
  $('log').appendChild(assistantEl);
  try {
    const started = await api('/v1/agent/runs', { method: 'POST', body: JSON.stringify(item.body) });
    if (started.sessionId) { sessionId = started.sessionId; localStorage.setItem(LS_SESSION, sessionId); }
    offlineQueue.shift(); saveQueue();
    await streamRun(started.runId, status, assistantEl);
  } catch (e) {
    status.remove(); assistantEl.remove();
    return;
  }
  setTimeout(flushQueue, 700);
}
window.addEventListener('online', () => { renderQueue(); flushQueue(); });
setInterval(flushQueue, 12000);
$('fileBtn').onclick = () => $('fileInput').click();
$('cameraBtn').onclick = () => $('cameraInput').click();
$('cameraInput').addEventListener('change', async (e) => { await addFiles(e.target.files); e.target.value = ''; });
async function addFiles(fileList) {
  const files = Array.from(fileList || []).slice(0, Math.max(0, 5 - pendingFiles.length));
  for (const f of files) {
    if (f.size > 10 * 1024 * 1024) { add('error', 'Fichier trop volumineux (10 Mo max) : ' + f.name); continue; }
    try { pendingFiles.push({ name: f.name || 'piece-jointe', mime: f.type || 'application/octet-stream', data: await readFileData(f) }); } catch (err) { add('error', 'Lecture impossible : ' + f.name); }
  }
  renderFiles();
}
$('fileInput').addEventListener('change', async (e) => {
  await addFiles(e.target.files);
  e.target.value = '';
});
['dragenter', 'dragover'].forEach((ev) => document.addEventListener(ev, (e) => { e.preventDefault(); if ($('main').style.display !== 'none') $('composer').classList.add('dragging'); }));
document.addEventListener('dragleave', (e) => { if (e.clientX <= 0 || e.clientY <= 0 || e.clientX >= window.innerWidth || e.clientY >= window.innerHeight) $('composer').classList.remove('dragging'); });
document.addEventListener('drop', async (e) => { e.preventDefault(); $('composer').classList.remove('dragging'); if (e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files.length) await addFiles(e.dataTransfer.files); });
let mediaRecorder = null, mediaChunks = [];
$('micBtn').onclick = async () => {
  if (mediaRecorder && mediaRecorder.state === 'recording') { mediaRecorder.stop(); return; }
  if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia || !window.MediaRecorder) { add('error', 'Micro indisponible sur ce navigateur.'); return; }
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    mediaChunks = [];
    mediaRecorder = new MediaRecorder(stream);
    mediaRecorder.ondataavailable = (ev) => { if (ev.data && ev.data.size) mediaChunks.push(ev.data); };
    mediaRecorder.onstop = async () => {
      stream.getTracks().forEach((t) => t.stop());
      $('micBtn').textContent = '🎤'; $('composer').classList.remove('recording');
      const blob = new Blob(mediaChunks, { type: mediaRecorder.mimeType || 'audio/webm' });
      if (!blob.size) return;
      $('micBtn').disabled = true; $('micBtn').textContent = '…';
      try {
        const r = await fetch('/v1/voice/transcribe', { method: 'POST', headers: { 'Authorization': 'Bearer ' + key, 'Content-Type': blob.type || 'audio/webm' }, body: blob });
        const d = await r.json().catch(() => ({}));
        if (!r.ok) throw new Error(d.message || d.error || ('HTTP ' + r.status));
        if (d.text) $('prompt').value = ($('prompt').value ? $('prompt').value + ' ' : '') + d.text;
      } catch (err) { add('error', 'Transcription : ' + (err.message || String(err))); }
      $('micBtn').disabled = false; $('micBtn').textContent = '🎤';
    };
    mediaRecorder.start();
    $('micBtn').textContent = '⏹'; $('composer').classList.add('recording');
  } catch (err) { add('error', 'Micro : ' + (err.message || String(err))); }
};
$('speakBtn').onclick = () => {
  speakOn = !speakOn;
  $('speakBtn').textContent = speakOn ? '🔊' : '🔈';
  if (!speakOn && 'speechSynthesis' in window) { try { speechSynthesis.cancel(); } catch (e) {} }
};
$('loginBtn').onclick = login;
$('newBtn').onclick = () => { sessionId = ''; localStorage.removeItem(LS_SESSION); $('log').textContent = ''; };
const SEEN_KEY = 'wroom_pwa_seen';
let seenRuns = {};
try { seenRuns = JSON.parse(localStorage.getItem(SEEN_KEY) || '{}') || {}; } catch (e) { seenRuns = {}; }
function updateBell() {
  const ok = ('Notification' in window) && Notification.permission === 'granted';
  $('notifBtn').textContent = ok ? '🔔' : '🔕';
}
function urlB64ToU8(s) {
  const pad = '='.repeat((4 - s.length % 4) % 4);
  const raw = atob((s + pad).replace(/-/g, '+').replace(/_/g, '/'));
  const out = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
  return out;
}
async function subscribePush() {
  if (!('serviceWorker' in navigator) || !('PushManager' in window)) return false;
  const reg = await navigator.serviceWorker.ready;
  let sub = await reg.pushManager.getSubscription();
  if (!sub) {
    const k = await api('/v1/push/key');
    sub = await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: urlB64ToU8(k.publicKey) });
  }
  await api('/v1/push/subscribe', { method: 'POST', body: JSON.stringify(sub.toJSON()) });
  return true;
}
$('notifBtn').onclick = async () => {
  if (!('Notification' in window)) { alert('Notifications non prises en charge par ce navigateur.'); return; }
  const p = await Notification.requestPermission();
  updateBell();
  if (p === 'granted') {
    let pushed = false;
    try { pushed = await subscribePush(); } catch (e) { pushed = false; }
    try { new Notification('Wroom', { body: pushed ? 'Notifications push activées sur cet appareil.' : 'Notifications activées sur cet appareil.', icon: '/app/icon.png' }); } catch (e) {}
    if (pushed) $('notifBtn').title = 'Notifications push actives';
  }
};
async function notify(title, body, tag) {
  if (!('Notification' in window) || Notification.permission !== 'granted') return;
  try {
    const reg = await navigator.serviceWorker?.ready;
    if (reg && reg.showNotification) { await reg.showNotification(title, { body, icon: '/app/icon.png', tag }); return; }
  } catch (e) {}
  try { new Notification(title, { body, icon: '/app/icon.png', tag }); } catch (e) {}
}
async function pollRuns() {
  if (!key || !$('main') || $('main').style.display === 'none') return;
  try {
    const data = await api('/v1/agent/runs?limit=5');
    const items = data.items || [];
    if (!Object.keys(seenRuns).length) {
      for (const r of items) seenRuns[r.id] = r.status;
    } else {
      let changed = false;
      for (const r of items) {
        if (r.status === 'completed' || r.status === 'failed' || r.status === 'cancelled') {
          if (!(r.id in seenRuns)) {
            seenRuns[r.id] = r.status;
            changed = true;
            const body = r.status === 'completed' ? (r.result || r.goal || 'Tâche terminée') : (r.error || ('Exécution ' + r.status));
            await notify(r.status === 'completed' ? 'Wroom — tâche terminée' : 'Wroom — ' + r.status, String(body).slice(0, 160), r.id);
          }
        }
      }
      if (changed) localStorage.setItem(SEEN_KEY, JSON.stringify(seenRuns));
    }
  } catch (e) {}
}
updateBell();
renderQueue();
if ('serviceWorker' in navigator) navigator.serviceWorker.addEventListener('message', (e) => {
  if (e.data && e.data.type === 'approval') {
    resolveApproval(e.data.id, !!e.data.allow, e.data.tool || 'action', { remove() {} });
  }
});
let browserOpen = false, browserUrl = null, browserBusy = false;
async function pollBrowser() {
  if (!browserOpen || !key || browserBusy) return;
  browserBusy = true;
  try {
    const r = await fetch('/v1/browser/screenshot', { headers: { 'Authorization': 'Bearer ' + key } });
    if (!r.ok) { let m = {}; try { m = await r.json(); } catch (e) {} throw new Error(m.message || ('HTTP ' + r.status)); }
    const blob = await r.blob();
    if (browserUrl) URL.revokeObjectURL(browserUrl);
    browserUrl = URL.createObjectURL(blob);
    $('browserShot').src = browserUrl;
    $('browserMsg').textContent = 'mise à jour ' + new Date().toLocaleTimeString();
  } catch (e) { $('browserMsg').textContent = e.message || 'Navigateur indisponible'; }
  browserBusy = false;
}
$('browserBtn').onclick = () => { browserOpen = !browserOpen; $('browserView').style.display = browserOpen ? 'block' : 'none'; if (browserOpen) pollBrowser(); };
$('browserClose').onclick = () => { browserOpen = false; $('browserView').style.display = 'none'; };
setInterval(pollBrowser, 3000);
setInterval(pollRuns, 8000);
setTimeout(pollRuns, 1000);
const approvalEls = new Map();
async function resolveApproval(id, allow, tool, card) {
  try {
    await api('/v1/agent/approvals/' + encodeURIComponent(id), { method: 'POST', body: JSON.stringify({ allow }) });
    add('assistant', (allow ? 'Action autorisée : ' : 'Action refusée : ') + tool);
    card.remove(); approvalEls.delete(id);
  } catch (e) { alert(e.message || String(e)); }
}
async function pollApprovals() {
  if (!key) return;
  try {
    const data = await api('/v1/agent/approvals');
    const items = data.items || [];
    const ids = new Set(items.map((a) => a.id));
    for (const [id, el] of approvalEls) { if (!ids.has(id)) { el.remove(); approvalEls.delete(id); } }
    for (const a of items) {
      if (approvalEls.has(a.id)) continue;
      const card = document.createElement('div');
      card.className = 'approval';
      const head = document.createElement('div'); head.className = 'tool'; head.textContent = 'Approbation requise — ' + (a.tool || 'action');
      const pre = document.createElement('pre'); pre.textContent = JSON.stringify(a.arguments || {}, null, 2);
      const actions = document.createElement('div'); actions.className = 'actions';
      const ok = document.createElement('button'); ok.textContent = 'Autoriser';
      ok.onclick = () => resolveApproval(a.id, true, a.tool || 'action', card);
      const no = document.createElement('button'); no.className = 'deny'; no.textContent = 'Refuser';
      no.onclick = () => resolveApproval(a.id, false, a.tool || 'action', card);
      actions.append(ok, no); card.append(head, pre, actions);
      $('approvals').appendChild(card); approvalEls.set(a.id, card);
    }
  } catch (e) {}
}
setInterval(pollApprovals, 2500);
setTimeout(pollApprovals, 800);
$('sendBtn').onclick = send;
$('prompt').addEventListener('keydown', (e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); send(); } });
$('prompt').addEventListener('input', (e) => { e.target.style.height = 'auto'; e.target.style.height = Math.min(140, e.target.scrollHeight) + 'px'; });
if (key) showMain(true);
const urlParams = new URLSearchParams(location.search);
if (key && urlParams.get('approval') && urlParams.get('allow') !== null) {
  resolveApproval(urlParams.get('approval'), urlParams.get('allow') === '1', 'action', { remove() {} });
  history.replaceState(null, '', '/app');
}
if (key && navigator.onLine) setTimeout(flushQueue, 1500);
if ('serviceWorker' in navigator) navigator.serviceWorker.register('/app/sw.js').catch(() => {});
</script>
</body>
</html>
"##;

async fn browser_status(State(ctx): State<Arc<ApiCtx>>, headers: HeaderMap) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/browser/status", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let st = crate::browser::status(&ctx.paths.data_dir).await;
    log_request(&ctx, Some(key), "GET", "/v1/browser/status", 200).await;
    (StatusCode::OK, Json(st)).into_response()
}

async fn browser_screenshot(State(ctx): State<Arc<ApiCtx>>, headers: HeaderMap) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/browser/screenshot", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    match crate::browser::live_png(&ctx.paths.data_dir).await {
        Ok(png) => {
            log_request(&ctx, Some(key), "GET", "/v1/browser/screenshot", 200).await;
            (
                [
                    (reqwest::header::CONTENT_TYPE.as_str(), "image/png"),
                    (reqwest::header::CACHE_CONTROL.as_str(), "no-store"),
                ],
                png,
            )
                .into_response()
        }
        Err(e) => {
            log_request(&ctx, Some(key), "GET", "/v1/browser/screenshot", 409).await;
            (
                StatusCode::CONFLICT,
                Json(json!({"error": "browser_unavailable", "message": e})),
            )
                .into_response()
        }
    }
}

async fn space_share_page(
    State(ctx): State<Arc<ApiCtx>>,
    AxPath(token): AxPath<String>,
) -> Response {
    let store = crate::agent_db::AgentStore::new(&ctx.paths.data_dir);
    let Some(space) = store.space_by_share_token(&token) else {
        return (
            StatusCode::NOT_FOUND,
            "Espace partagé introuvable ou lien révoqué.",
        )
            .into_response();
    };
    let html = space["html"].as_str().unwrap_or("");
    let title = space["title"].as_str().unwrap_or("Espace Wroom");
    let state = serde_json::to_string(space.get("state").unwrap_or(&json!({})))
        .unwrap_or_else(|_| "{}".into())
        .replace('<', "\\u003c");
    let inject = format!(
        "<script>window.wroomSpace={{state:{state},save:function(s){{this.state=s;}}}};</script>"
    );
    let doc = inject_space_bridge(html, &inject, &title);
    (
        [
            (
                reqwest::header::CONTENT_TYPE.as_str(),
                "text/html; charset=utf-8",
            ),
            (reqwest::header::CACHE_CONTROL.as_str(), "no-cache"),
            ("X-Content-Type-Options", "nosniff"),
            ("Referrer-Policy", "no-referrer"),
        ],
        doc,
    )
        .into_response()
}

/// Injects the `window.wroomSpace` bridge before the page's own scripts (shared Space pages).
fn inject_space_bridge(html: &str, inject: &str, title: &str) -> String {
    let lower = html.to_lowercase();
    if let Some(idx) = lower.rfind("</head>") {
        return format!("{}{}{}", &html[..idx], inject, &html[idx..]);
    }
    if let Some(idx) = lower.find("<body") {
        if let Some(rel) = html[idx..].find('>') {
            let pos = idx + rel + 1;
            return format!("{}{}{}", &html[..pos], inject, &html[pos..]);
        }
    }
    if lower.contains("<html") {
        return format!("{inject}{html}");
    }
    format!(
        "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{}</title>{inject}<style>html,body{{margin:0;font-family:system-ui,-apple-system,Segoe UI,sans-serif}}</style></head><body>{html}</body></html>",
        xml_escape(title)
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Public media fetch used by Meta servers during an Instagram publication.
/// The unguessable token is registered by `library.publish` for at most one hour.
async fn public_media(
    State(_ctx): State<Arc<ApiCtx>>,
    AxPath(token): AxPath<String>,
    headers: HeaderMap,
) -> Response {
    let Some(entry) = crate::publish::resolve_public_media(&token) else {
        return (StatusCode::NOT_FOUND, Json(json!({"error": "not_found"}))).into_response();
    };
    let Ok(bytes) = tokio::fs::read(&entry.path).await else {
        return (StatusCode::NOT_FOUND, Json(json!({"error": "not_found"}))).into_response();
    };
    let range = headers.get("range").and_then(|v| v.to_str().ok());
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
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header("Content-Type", entry.mime.as_str())
                    .header("Accept-Ranges", "bytes")
                    .header(
                        "Content-Range",
                        format!("bytes {}-{}/{}", start, end, total),
                    )
                    .header("Content-Length", slice.len().to_string())
                    .header("Cache-Control", "no-store")
                    .header("X-Content-Type-Options", "nosniff")
                    .body(axum::body::Body::from(slice))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
        }
    }
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", entry.mime.as_str())
        .header("Accept-Ranges", "bytes")
        .header("Content-Length", total.to_string())
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(axum::body::Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn push_key(State(ctx): State<Arc<ApiCtx>>, headers: HeaderMap) -> Response {
    let key = match auth(&ctx, &headers, "GET", "/v1/push/key", "read").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let store = crate::agent_db::AgentStore::new(&ctx.paths.data_dir);
    match crate::push::public_key(&store) {
        Ok(public_key) => {
            log_request(&ctx, Some(key), "GET", "/v1/push/key", 200).await;
            (StatusCode::OK, Json(json!({"publicKey": public_key}))).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "push_key_failed", "message": e})),
        )
            .into_response(),
    }
}

async fn push_subscribe(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/push/subscribe", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let store = crate::agent_db::AgentStore::new(&ctx.paths.data_dir);
    match crate::push::subscribe(&store, &body) {
        Ok(count) => {
            log_request(&ctx, Some(key), "POST", "/v1/push/subscribe", 200).await;
            (
                StatusCode::OK,
                Json(json!({"subscribed": true, "subscriptions": count})),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_subscription", "message": e})),
        )
            .into_response(),
    }
}

async fn push_unsubscribe(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/v1/push/unsubscribe", "staff").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let endpoint = body.get("endpoint").and_then(|v| v.as_str()).unwrap_or("");
    let store = crate::agent_db::AgentStore::new(&ctx.paths.data_dir);
    match crate::push::unsubscribe(&store, endpoint) {
        Ok(count) => {
            log_request(&ctx, Some(key), "POST", "/v1/push/unsubscribe", 200).await;
            (
                StatusCode::OK,
                Json(json!({"unsubscribed": true, "subscriptions": count})),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "unsubscribe_failed", "message": e})),
        )
            .into_response(),
    }
}

fn mcp_tools() -> Value {
    json!([
        {"name": "wroom_status", "description": "Check Wroom status: accounts, queue, employees.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "wroom_generate", "description": "Create an image or video job.", "inputSchema": {"type": "object", "properties": {"prompt": {"type": "string"}, "kind": {"type": "string", "enum": ["image", "video"]}, "account": {"type": "string"}, "request_id": {"type": "string"}}, "required": ["prompt"]}},
        {"name": "wroom_chat", "description": "Ask a Hỏi đáp question.", "inputSchema": {"type": "object", "properties": {"prompt": {"type": "string"}, "account": {"type": "string"}, "request_id": {"type": "string"}}, "required": ["prompt"]}},
        {"name": "wroom_get_job", "description": "Read one job by id.", "inputSchema": {"type": "object", "properties": {"job_id": {"type": "string"}}, "required": ["job_id"]}},
        {"name": "wroom_list_jobs", "description": "List recent jobs.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}}}},
        {"name": "wroom_cancel_job", "description": "Cancel a job by id.", "inputSchema": {"type": "object", "properties": {"job_id": {"type": "string"}}, "required": ["job_id"]}},
        {"name": "wroom_list_employees", "description": "List employees.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "wroom_assign_task", "description": "Assign a task to an employee.", "inputSchema": {"type": "object", "properties": {"employee": {"type": "string"}, "prompt": {"type": "string"}, "title": {"type": "string"}}, "required": ["employee", "prompt"]}},
        {"name": "wroom_computer_status", "description": "Computer Use availability: Wayland session, screenshot/input backends and settings.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "wroom_screenshot", "description": "Computer Use — capture the Wayland screen to a PNG file (saved in Wroom's screenshots folder).", "inputSchema": {"type": "object", "properties": {"path": {"type": "string", "description": "Optional file name inside the screenshots folder."}}}},
        {"name": "wroom_cursor_move", "description": "Computer Use — move the pointer to absolute screen coordinates (x, y).", "inputSchema": {"type": "object", "properties": {"x": {"type": "number"}, "y": {"type": "number"}}, "required": ["x", "y"]}},
        {"name": "wroom_click", "description": "Computer Use — click the pointer: left (default), right or middle.", "inputSchema": {"type": "object", "properties": {"button": {"type": "string", "enum": ["left", "right", "middle"]}}}},
        {"name": "wroom_type_text", "description": "Computer Use — type text with the keyboard.", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}},
        {"name": "wroom_press_key", "description": "Computer Use — press a key or combination such as enter, tab, ctrl+l, ctrl+shift+t, f5.", "inputSchema": {"type": "object", "properties": {"key": {"type": "string"}}, "required": ["key"]}},
        {"name": "wroom_agent_run", "description": "Start a Wroom agent run with tools (web, files, browser, documents, connectors…). Requires staff scope.", "inputSchema": {"type": "object", "properties": {"prompt": {"type": "string"}, "session_id": {"type": "string"}, "employee_id": {"type": "string"}}, "required": ["prompt"]}},
        {"name": "wroom_agent_status", "description": "Read one agent run (run_id) or list recent runs.", "inputSchema": {"type": "object", "properties": {"run_id": {"type": "string"}}}},
        {"name": "wroom_agent_cancel", "description": "Cancel a running agent run (staff scope).", "inputSchema": {"type": "object", "properties": {"run_id": {"type": "string"}}, "required": ["run_id"]}},
        {"name": "wroom_audit", "description": "Read the agent audit log.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}}}},
        {"name": "wroom_goal_list", "description": "List tracked goals.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "wroom_goal_add", "description": "Create a goal.", "inputSchema": {"type": "object", "properties": {"title": {"type": "string"}, "description": {"type": "string"}}, "required": ["title"]}},
        {"name": "wroom_workflow_list", "description": "List workflows.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "wroom_workflow_run", "description": "Run a workflow now. Requires staff scope.", "inputSchema": {"type": "object", "properties": {"workflow_id": {"type": "string"}}, "required": ["workflow_id"]}}
    ])
}

async fn mcp(
    State(ctx): State<Arc<ApiCtx>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let key = match auth(&ctx, &headers, "POST", "/mcp", "generate").await {
        Ok(k) => k,
        Err(r) => return r,
    };
    let id = body.get("id").cloned().unwrap_or(Value::Null);
    let method = body
        .get("method")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let params = body.get("params").cloned().unwrap_or(json!({}));
    let version = env!("CARGO_PKG_VERSION");
    let result: Result<Value, (i64, String)> = match method.as_str() {
        "initialize" => Ok(json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "wroom", "version": version}
        })),
        "notifications/initialized" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": mcp_tools()})),
        "ping" => Ok(json!({})),
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match name {
                "wroom_status" => {
                    let db = ctx.db.lock().await;
                    let accounts: Vec<Value> = db
                        .accounts
                        .iter()
                        .map(|a| json!({"id": a.id, "alias": a.alias, "state": a.state}))
                        .collect();
                    let unfinished = db
                        .jobs
                        .iter()
                        .filter(|j| !is_job_terminal(&j.state) && j.state != "needs_review")
                        .count();
                    Ok(
                        json!({"content": [{"type": "text", "text": json!({"service": BRAND_ID, "version": version, "accounts": accounts, "unfinished": unfinished, "employees": db.employees.len()}).to_string()}], "isError": false}),
                    )
                }
                "wroom_generate" => {
                    let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("image");
                    let kind = if kind == "video" { "video" } else { "image" };
                    let prompt = args.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
                    let account = args
                        .get("account")
                        .and_then(|v| v.as_str())
                        .unwrap_or("auto");
                    let request_id = args
                        .get("request_id")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    match create_job_internal(&ctx, &key, kind, prompt, account, request_id, vec![])
                        .await
                    {
                        Ok(j) => Ok(
                            json!({"content": [{"type": "text", "text": j.to_string()}], "isError": false}),
                        ),
                        Err((_, Json(e))) => Ok(
                            json!({"content": [{"type": "text", "text": e.to_string()}], "isError": true}),
                        ),
                    }
                }
                "wroom_chat" => {
                    let prompt = args.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
                    let account = args
                        .get("account")
                        .and_then(|v| v.as_str())
                        .unwrap_or("auto");
                    let request_id = args
                        .get("request_id")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    if prompt.trim().is_empty() {
                        return (StatusCode::OK, Json(json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": "prompt is required"}], "isError": true}}))).into_response();
                    }
                    let mut db = ctx.db.lock().await;
                    let mut events = Vec::new();
                    db.next_job_seq += 1;
                    let mut j = Job::new(
                        db.next_job_seq,
                        "chat",
                        "text",
                        prompt,
                        account,
                        vec![],
                        request_id,
                        None,
                        None,
                    );
                    let rev = db.bump();
                    j.rev = rev;
                    db.jobs.push(j.clone());
                    let payload = serde_json::to_value(&j).unwrap_or(json!({}));
                    emit(&mut db, &mut events, "job", payload);
                    save_db(&ctx.paths, &db);
                    drop(db);
                    if !events.is_empty() {
                        let _ = ctx.app.emit("muse:events", &events);
                    }
                    Ok(
                        json!({"content": [{"type": "text", "text": job_public(&j).to_string()}], "isError": false}),
                    )
                }
                "wroom_get_job" => {
                    let job_id = args.get("job_id").and_then(|v| v.as_str()).unwrap_or("");
                    let db = ctx.db.lock().await;
                    match db.jobs.iter().find(|j| j.id == job_id) {
                        Some(j) => Ok(
                            json!({"content": [{"type": "text", "text": job_public(j).to_string()}], "isError": false}),
                        ),
                        None => Ok(
                            json!({"content": [{"type": "text", "text": "not found"}], "isError": true}),
                        ),
                    }
                }
                "wroom_list_jobs" => {
                    let limit = args
                        .get("limit")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(20)
                        .clamp(1, 100) as usize;
                    let db = ctx.db.lock().await;
                    let mut jobs: Vec<&Job> = db.jobs.iter().collect();
                    jobs.sort_by(|a, b| b.seq.cmp(&a.seq));
                    let items: Vec<Value> = jobs.into_iter().take(limit).map(job_public).collect();
                    Ok(
                        json!({"content": [{"type": "text", "text": Value::Array(items).to_string()}], "isError": false}),
                    )
                }
                "wroom_cancel_job" => {
                    let job_id = args.get("job_id").and_then(|v| v.as_str()).unwrap_or("");
                    let mut db = ctx.db.lock().await;
                    let found = db.jobs.iter().any(|j| j.id == job_id);
                    if !found {
                        return (StatusCode::OK, Json(json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": "not found"}], "isError": true}}))).into_response();
                    }
                    let mut events = Vec::new();
                    if let Some(j) = db.jobs.iter_mut().find(|j| j.id == job_id) {
                        if !is_job_terminal(&j.state) {
                            j.state = "cancelled".into();
                            j.completed_at = Some(now_ms());
                            j.updated_at = now_ms();
                        }
                    }
                    let jc = db.jobs.iter().find(|j| j.id == job_id).cloned().unwrap();
                    let payload = serde_json::to_value(&jc).unwrap_or(json!({}));
                    emit(&mut db, &mut events, "job", payload);
                    save_db(&ctx.paths, &db);
                    drop(db);
                    if !events.is_empty() {
                        let _ = ctx.app.emit("muse:events", &events);
                    }
                    Ok(
                        json!({"content": [{"type": "text", "text": job_public(&jc).to_string()}], "isError": false}),
                    )
                }
                "wroom_list_employees" => {
                    let db = ctx.db.lock().await;
                    let items: Vec<Value> = db
                        .employees
                        .iter()
                        .map(|e| employee_view(&db, &ctx.paths, e))
                        .collect();
                    Ok(
                        json!({"content": [{"type": "text", "text": Value::Array(items).to_string()}], "isError": false}),
                    )
                }
                "wroom_assign_task" => {
                    let employee = args.get("employee").and_then(|v| v.as_str()).unwrap_or("");
                    let prompt = args.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
                    let title = args.get("title").and_then(|v| v.as_str());
                    let request_id = args
                        .get("request_id")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("mcp:{}:{}", key, new_id("", 10)));
                    let input = json!({"employee": employee, "prompt": prompt, "title": title, "clientRequestId": request_id});
                    let mut db = ctx.db.lock().await;
                    let mut events = Vec::new();
                    match crate::staff::cmd_task_assign(&mut db, &mut events, &ctx.paths, &input) {
                        Ok(t) => {
                            save_db(&ctx.paths, &db);
                            drop(db);
                            if !events.is_empty() {
                                let _ = ctx.app.emit("muse:events", &events);
                            }
                            Ok(
                                json!({"content": [{"type": "text", "text": t.to_string()}], "isError": false}),
                            )
                        }
                        Err(e) => Ok(
                            json!({"content": [{"type": "text", "text": e.message}], "isError": true}),
                        ),
                    }
                }
                "wroom_agent_run" => {
                    if !has_staff(&ctx, &headers).await {
                        return (StatusCode::OK, Json(json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": "The agent run requires an API key with the staff scope."}], "isError": true}}))).into_response();
                    }
                    let prompt = args.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
                    let mut input = json!({"prompt": prompt, "source": "mcp"});
                    if let Some(s) = args.get("session_id").and_then(|v| v.as_str()) {
                        input["sessionId"] = json!(s);
                    }
                    if let Some(s) = args.get("employee_id").and_then(|v| v.as_str()) {
                        input["employeeId"] = json!(s);
                    }
                    match crate::agent::start_run(&ctx.app, &input).await {
                        Ok(v) => Ok(
                            json!({"content": [{"type": "text", "text": v.to_string()}], "isError": false}),
                        ),
                        Err(e) => {
                            Ok(json!({"content": [{"type": "text", "text": e}], "isError": true}))
                        }
                    }
                }
                "wroom_agent_cancel" => {
                    if !has_staff(&ctx, &headers).await {
                        return (StatusCode::OK, Json(json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": "Cancelling a run requires an API key with the staff scope."}], "isError": true}}))).into_response();
                    }
                    let rid = args.get("run_id").and_then(|v| v.as_str()).unwrap_or("");
                    let state = ctx.app.state::<crate::store::AppState>();
                    let cancelled = state.agent.run_cancel(rid).unwrap_or(false);
                    if let Some(tx) = state.run_cancels.lock().await.get(rid) {
                        let _ = tx.send(true);
                    }
                    drop(state);
                    Ok(
                        json!({"content": [{"type": "text", "text": json!({"cancelled": cancelled, "runId": rid}).to_string()}], "isError": false}),
                    )
                }
                "wroom_agent_status" => {
                    let state = ctx.app.state::<crate::store::AppState>();
                    let store = state.agent.clone();
                    let out = if let Some(rid) = args
                        .get("run_id")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                    {
                        match store.run_get(rid) {
                            Some(run) => {
                                let sid = run["sessionId"].as_str().unwrap_or("");
                                json!({"run": run, "messages": store.messages_list(sid, Some(rid)).unwrap_or_default()})
                            }
                            None => json!({"error": "not found"}),
                        }
                    } else {
                        json!({"items": store.runs_list(None, 20, false).unwrap_or_default()})
                    };
                    drop(state);
                    Ok(
                        json!({"content": [{"type": "text", "text": out.to_string()}], "isError": false}),
                    )
                }
                "wroom_audit" => {
                    let state = ctx.app.state::<crate::store::AppState>();
                    let limit = args.get("limit").and_then(|v| v.as_i64()).unwrap_or(50);
                    let items = state
                        .agent
                        .audit_list(limit, None, None)
                        .unwrap_or_default();
                    drop(state);
                    Ok(
                        json!({"content": [{"type": "text", "text": Value::Array(items).to_string()}], "isError": false}),
                    )
                }
                "wroom_goal_list" => {
                    let state = ctx.app.state::<crate::store::AppState>();
                    let items = state.agent.goals_list();
                    drop(state);
                    Ok(
                        json!({"content": [{"type": "text", "text": Value::Array(items).to_string()}], "isError": false}),
                    )
                }
                "wroom_goal_add" => {
                    if !has_staff(&ctx, &headers).await {
                        return (StatusCode::OK, Json(json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": "Adding a goal requires an API key with the staff scope."}], "isError": true}}))).into_response();
                    }
                    let state = ctx.app.state::<crate::store::AppState>();
                    let res = crate::agent::handle_command(ctx.app.clone(), &state, "goal.save", &json!({"title": args.get("title"), "description": args.get("description")})).await.unwrap_or(CommandResult::err("Erreur interne", "agent"));
                    drop(state);
                    if res.ok {
                        Ok(
                            json!({"content": [{"type": "text", "text": res.data.unwrap_or(Value::Null).to_string()}], "isError": false}),
                        )
                    } else {
                        Ok(
                            json!({"content": [{"type": "text", "text": res.error.unwrap_or_default()}], "isError": true}),
                        )
                    }
                }
                "wroom_workflow_list" => {
                    let state = ctx.app.state::<crate::store::AppState>();
                    let items = state.agent.workflows_list();
                    drop(state);
                    Ok(
                        json!({"content": [{"type": "text", "text": Value::Array(items).to_string()}], "isError": false}),
                    )
                }
                "wroom_workflow_run" => {
                    if !has_staff(&ctx, &headers).await {
                        return (StatusCode::OK, Json(json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": "Running a workflow requires an API key with the staff scope."}], "isError": true}}))).into_response();
                    }
                    let wid = args
                        .get("workflow_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let state = ctx.app.state::<crate::store::AppState>();
                    let res = crate::agent::handle_command(
                        ctx.app.clone(),
                        &state,
                        "workflow.run",
                        &json!({"id": wid}),
                    )
                    .await
                    .unwrap_or(CommandResult::err("Erreur interne", "agent"));
                    drop(state);
                    if res.ok {
                        Ok(
                            json!({"content": [{"type": "text", "text": res.data.unwrap_or(Value::Null).to_string()}], "isError": false}),
                        )
                    } else {
                        Ok(
                            json!({"content": [{"type": "text", "text": res.error.unwrap_or_default()}], "isError": true}),
                        )
                    }
                }
                "wroom_computer_status" | "computer_status" => {
                    let db = ctx.db.lock().await;
                    let status = crate::computer::status_with(
                        db.settings.computer_enabled,
                        db.settings.computer_scope.clone(),
                        &ctx.paths,
                    );
                    drop(db);
                    Ok(
                        json!({"content": [{"type": "text", "text": status.to_string()}], "isError": false}),
                    )
                }
                other => {
                    if let Some(short) = crate::computer::tool_name_short(other) {
                        if !has_staff(&ctx, &headers).await {
                            return (StatusCode::OK, Json(json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": "Computer Use requires an API key with the staff scope."}], "isError": true}}))).into_response();
                        }
                        match run_computer_tool(&ctx, short, &args).await {
                            Ok(v) => Ok(
                                json!({"content": [{"type": "text", "text": v.to_string()}], "isError": false}),
                            ),
                            Err(e) => Ok(
                                json!({"content": [{"type": "text", "text": e}], "isError": true}),
                            ),
                        }
                    } else {
                        Err((-32602, format!("unknown tool: {}", other)))
                    }
                }
            }
        }
        _ => Err((-32601, "Method not found".into())),
    };
    let _ = Method::POST;
    log_request(&ctx, Some(key), "POST", "/mcp", 200).await;
    match result {
        Ok(r) => (
            StatusCode::OK,
            Json(json!({"jsonrpc": "2.0", "id": id, "result": r})),
        )
            .into_response(),
        Err((code, msg)) => (
            StatusCode::OK,
            Json(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}})),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool_names() -> Vec<String> {
        mcp_tools()
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| {
                t.get("name")
                    .and_then(|n| n.as_str())
                    .map(|s| s.to_string())
            })
            .collect()
    }

    #[test]
    fn mcp_exposes_computer_use_tools() {
        let names = tool_names();
        for expected in [
            "wroom_status",
            "wroom_generate",
            "wroom_computer_status",
            "wroom_screenshot",
            "wroom_cursor_move",
            "wroom_click",
            "wroom_type_text",
            "wroom_press_key",
        ] {
            assert!(names.iter().any(|n| n == expected), "missing {expected}");
        }
        let screenshot = mcp_tools()
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "wroom_screenshot")
            .cloned()
            .unwrap();
        assert!(screenshot["description"]
            .as_str()
            .unwrap()
            .contains("screenshot"));
        assert!(screenshot["inputSchema"]["properties"]["path"].is_object());
    }
}

#[cfg(test)]
mod security_tests {
    use super::*;

    #[test]
    fn token_bucket_limits_and_refills() {
        let (ok, rem) = take_token(240.0, 0, 0);
        assert!(ok);
        assert!((rem - 239.0).abs() < 1e-6);
        let (ok, rem) = take_token(0.0, 0, 1000);
        assert!(ok, "4/s refill should allow a request after 1s");
        assert!(
            (rem - 3.0).abs() < 1e-6,
            "4 tokens refilled minus one consumed"
        );
        let (ok, _) = take_token(0.0, 0, 100);
        assert!(!ok);
    }

    #[test]
    fn hmac_sha256_matches_rfc4231_vector() {
        // RFC 4231 test case 2
        let mac = hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            mac,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn constant_time_comparison() {
        assert!(constant_time_eq("secret-123", "secret-123"));
        assert!(!constant_time_eq("secret-123", "secret-124"));
        assert!(!constant_time_eq("short", "longer"));
    }
    #[test]
    fn pwa_exposes_web_push_subscription() {
        assert!(PWA_SW.contains("addEventListener('push'"));
        assert!(PWA_HTML.contains("subscribePush"));
        assert!(PWA_HTML.contains("/v1/push/subscribe"));
        assert!(PWA_HTML.contains("/v1/push/key"));
        assert!(PWA_HTML.contains("/v1/agent/approvals"));
        assert!(PWA_HTML.contains("fileInput"));
        assert!(PWA_HTML.contains("/stream"));
        assert!(PWA_HTML.contains("/v1/voice/transcribe"));
        assert!(PWA_HTML.contains("speechSynthesis"));
        assert!(PWA_SW.contains("notificationclick"));
    }
    #[test]
    fn shared_space_bridge_precedes_page_scripts() {
        let html = "<!doctype html><html><head><title>X</title></head><body><script>window.wroomSpace.state</script></body></html>";
        let inject = "<script>window.wroomSpace={state:{}};</script>";
        let doc = inject_space_bridge(html, inject, "Titre");
        let bridge_pos = doc.find("window.wroomSpace={state").unwrap();
        let script_pos = doc.find("window.wroomSpace.state").unwrap();
        assert!(bridge_pos < script_pos, "{doc}");
        let bare = "<div>bonjour</div>";
        let wrapped = inject_space_bridge(bare, inject, "Titre & Co");
        assert!(wrapped.contains("Titre &amp; Co"));
        assert!(
            wrapped.find("window.wroomSpace={state").unwrap() < wrapped.find("bonjour").unwrap()
        );
    }
    #[test]
    fn ed25519_interaction_signature_verification() {
        if !crate::sandbox::binary_available("openssl") {
            return;
        }
        let dir =
            std::env::temp_dir().join(format!("wroom-ed25519-{}", uuid::Uuid::new_v4().simple()));
        let _ = std::fs::create_dir_all(&dir);
        let key = dir.join("k.pem");
        let pubder = dir.join("p.der");
        let msg = dir.join("m.bin");
        let sig = dir.join("s.bin");
        let gen = std::process::Command::new("openssl")
            .args(["genpkey", "-algorithm", "ED25519", "-out"])
            .arg(&key)
            .output();
        let pubok = std::process::Command::new("openssl")
            .args(["pkey", "-in"])
            .arg(&key)
            .args(["-pubout", "-outform", "DER", "-out"])
            .arg(&pubder)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        std::fs::write(&msg, b"1710000000{\"type\":1}").unwrap();
        let signok = std::process::Command::new("openssl")
            .args(["pkeyutl", "-sign", "-inkey"])
            .arg(&key)
            .args(["-rawin", "-in"])
            .arg(&msg)
            .arg("-out")
            .arg(&sig)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if gen.map(|o| o.status.success()).unwrap_or(false) && pubok && signok {
            let der = std::fs::read(&pubder).unwrap();
            let raw_pub = &der[der.len() - 32..];
            let pub_hex = hex::encode(raw_pub);
            let sig_hex = hex::encode(std::fs::read(&sig).unwrap());
            assert!(verify_ed25519(
                &pub_hex,
                b"1710000000{\"type\":1}",
                &sig_hex
            ));
            assert!(!verify_ed25519(
                &pub_hex,
                b"1710000001{\"type\":1}",
                &sig_hex
            ));
            assert!(!verify_ed25519(&pub_hex, b"1710000000{\"type\":1}", "00"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
