// Local + API AI engine: runs queued jobs against the configured providers (Ollama local, OpenRouter, OpenAI-compatible).
use crate::jobs::{emit, new_id};
use crate::models::*;
use crate::store::*;
use base64::Engine as _;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

fn http_timeout(secs: u64) -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(secs))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

pub fn norm_base(u: &str) -> String {
    u.trim().trim_end_matches('/').to_string()
}

fn short(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() > n {
        format!("{}…", c.into_iter().take(n).collect::<String>())
    } else {
        s.to_string()
    }
}

fn err_text(v: &Value) -> String {
    if let Some(m) = v.pointer("/error/message").and_then(|x| x.as_str()) {
        return short(m, 300);
    }
    if let Some(m) = v.get("message").and_then(|x| x.as_str()) {
        return short(m, 300);
    }
    if let Some(m) = v.get("error").and_then(|x| x.as_str()) {
        return short(m, 300);
    }
    short(&v.to_string(), 300)
}

// ---------------------------------------------------------------- providers (test)

pub async fn test_provider(p: &Provider) -> (bool, Option<i64>, Option<String>) {
    let started = std::time::Instant::now();
    let base = norm_base(&p.base_url);
    if base.is_empty() {
        return (false, None, Some("URL de base manquante".into()));
    }
    if p.kind == "ollama" {
        match http_timeout(8).get(format!("{}/api/tags", base)).send().await {
            Ok(resp) if resp.status().is_success() => {
                let v: Value = resp.json().await.unwrap_or(json!({}));
                let names: Vec<String> = v.get("models").and_then(|m| m.as_array()).map(|a| a.iter().filter_map(|x| x.pointer("/name").and_then(|n| n.as_str()).map(|s| s.to_string())).collect()).unwrap_or_default();
                let wanted = if p.chat_model.is_empty() { None } else { Some(p.chat_model.as_str()) };
                let ok_model = match wanted {
                    None => true,
                    Some(w) => names.iter().any(|n| n == w || n == &format!("{}:latest", w) || n.split(':').next() == Some(w)),
                };
                let ms = started.elapsed().as_millis() as i64;
                if !ok_model {
                    return (false, Some(ms), Some(format!("Modèle « {} » absent d'Ollama (disponibles : {})", p.chat_model, if names.is_empty() { "aucun".into() } else { names.join(", ") })));
                }
                (true, Some(ms), None)
            }
            Ok(resp) => {
                let st = resp.status();
                let t = resp.text().await.unwrap_or_default();
                (false, Some(started.elapsed().as_millis() as i64), Some(format!("Ollama a répondu {} : {}", st, short(&t, 160))))
            }
            Err(e) => (false, None, Some(format!("Ollama injoignable ({}) — vérifiez qu'ollama serve tourne.", short(&e.to_string(), 120)))),
        }
    } else {
        if p.api_key.trim().is_empty() {
            return (false, None, Some("Clé API manquante".into()));
        }
        let url = if p.kind == "openrouter" { format!("{}/models", base) } else { format!("{}/models", base) };
        match http_timeout(12).get(&url).bearer_auth(&p.api_key).send().await {
            Ok(resp) if resp.status().is_success() => (true, Some(started.elapsed().as_millis() as i64), None),
            Ok(resp) => {
                let st = resp.status();
                let t = resp.text().await.unwrap_or_default();
                let msg = serde_json::from_str::<Value>(&t).map(|v| err_text(&v)).unwrap_or_else(|_| short(&t, 160));
                (false, Some(started.elapsed().as_millis() as i64), Some(format!("Erreur {} : {}", st, msg)))
            }
            Err(e) => (false, None, Some(format!("Connexion impossible : {}", short(&e.to_string(), 160)))),
        }
    }
}

// ---------------------------------------------------------------- chat

async fn chat_ollama(p: &Provider, messages: &[Value]) -> Result<String, String> {
    let url = format!("{}/api/chat", norm_base(&p.base_url));
    let body = json!({"model": p.chat_model, "messages": messages, "stream": false});
    let resp = http_timeout(300)
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("{} : {}", p.label, short(&e.to_string(), 140)))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let msg = serde_json::from_str::<Value>(&text).map(|v| err_text(&v)).unwrap_or_else(|_| short(&text, 200));
        return Err(format!("{} ({}) : {}", p.label, status.as_u16(), msg));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
    v.pointer("/message/content")
        .and_then(|c| c.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("{} : réponse vide", p.label))
}

async fn chat_openai(p: &Provider, messages: &[Value]) -> Result<String, String> {
    let url = format!("{}/chat/completions", norm_base(&p.base_url));
    let body = json!({"model": p.chat_model, "messages": messages, "stream": false});
    let mut rb = http_timeout(240).post(&url).json(&body);
    if !p.api_key.is_empty() {
        rb = rb.bearer_auth(&p.api_key);
    }
    let resp = rb.send().await.map_err(|e| format!("{} : {}", p.label, short(&e.to_string(), 140)))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let msg = serde_json::from_str::<Value>(&text).map(|v| err_text(&v)).unwrap_or_else(|_| short(&text, 200));
        return Err(format!("{} ({}) : {}", p.label, status.as_u16(), msg));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
    let content = v.pointer("/choices/0/message/content").cloned().unwrap_or(Value::Null);
    let out = if let Some(s) = content.as_str() {
        s.trim().to_string()
    } else if let Some(arr) = content.as_array() {
        arr.iter().filter_map(|x| x.get("text").and_then(|t| t.as_str())).collect::<Vec<_>>().join("\n")
    } else {
        String::new()
    };
    if out.is_empty() {
        Err(format!("{} : réponse vide", p.label))
    } else {
        Ok(out)
    }
}

pub fn chat_order(providers: &[Provider]) -> Vec<&Provider> {
    let mut list: Vec<&Provider> = providers.iter().filter(|p| provider_can_chat(p)).collect();
    list.sort_by_key(|p| match p.kind.as_str() {
        "ollama" => 0,
        "openrouter" => 1,
        "openai" => 2,
        _ => 3,
    });
    list
}

pub async fn chat_completion(providers: &[Provider], messages: &[Value]) -> Result<String, String> {
    let cands = chat_order(providers);
    if cands.is_empty() {
        return Err("Aucun fournisseur de chat configuré — ouvrez Fournisseurs pour en ajouter un.".into());
    }
    let mut errors = Vec::new();
    for p in cands {
        let r = if p.kind == "ollama" { chat_ollama(p, messages).await } else { chat_openai(p, messages).await };
        match r {
            Ok(text) => return Ok(text),
            Err(e) => errors.push(e),
        }
    }
    Err(format!("Aucun fournisseur n'a pu répondre : {}", errors.join(" · ")))
}

// ---------------------------------------------------------------- image

fn decode_data_url(url: &str) -> Option<(Vec<u8>, String)> {
    if let Some(rest) = url.strip_prefix("data:") {
        let (meta, data) = rest.split_once(',')?;
        let mime = meta.split(';').next().unwrap_or("image/jpeg").to_string();
        let bytes = if meta.contains(";base64") {
            base64::engine::general_purpose::STANDARD.decode(data.trim()).ok()?
        } else {
            data.as_bytes().to_vec()
        };
        return Some((bytes, mime));
    }
    None
}

pub async fn generate_image(p: &Provider, prompt: &str, refs: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let url = format!("{}/chat/completions", norm_base(&p.base_url));
    let content = if refs.is_empty() {
        json!(prompt)
    } else {
        let mut parts = vec![json!({"type": "text", "text": prompt})];
        for (mime, bytes) in refs {
            let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
            parts.push(json!({"type": "image_url", "image_url": {"url": format!("data:{};base64,{}", mime, b64)}}));
        }
        Value::Array(parts)
    };
    let body = json!({
        "model": p.image_model,
        "messages": [{"role": "user", "content": content}],
        "modalities": ["image", "text"]
    });
    let resp = http_timeout(300)
        .post(&url)
        .bearer_auth(&p.api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("{} : {}", p.label, short(&e.to_string(), 160)))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let msg = serde_json::from_str::<Value>(&text).map(|v| err_text(&v)).unwrap_or_else(|_| short(&text, 200));
        return Err(format!("{} ({}) : {}", p.label, status.as_u16(), msg));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
    let msg = v.pointer("/choices/0/message").cloned().unwrap_or(Value::Null);
    // Images may come as message.images[].image_url.url (OpenRouter) or inline content parts.
    let mut urls: Vec<String> = Vec::new();
    if let Some(arr) = msg.get("images").and_then(|x| x.as_array()) {
        for it in arr {
            if let Some(u) = it.pointer("/image_url/url").and_then(|x| x.as_str()) {
                urls.push(u.to_string());
            } else if let Some(u) = it.get("url").and_then(|x| x.as_str()) {
                urls.push(u.to_string());
            }
        }
    }
    if urls.is_empty() {
        if let Some(arr) = msg.get("content").and_then(|x| x.as_array()) {
            for it in arr {
                if let Some(u) = it.pointer("/image_url/url").and_then(|x| x.as_str()) {
                    urls.push(u.to_string());
                }
            }
        }
    }
    let Some(first) = urls.first() else {
        return Err(format!("{} : aucune image reçue ({}).", p.label, short(&msg.get("content").and_then(|c| c.as_str()).unwrap_or(""), 160)));
    };
    if let Some((bytes, _mime)) = decode_data_url(first) {
        return Ok(bytes);
    }
    if first.starts_with("http://") || first.starts_with("https://") {
        let r = http_timeout(120).get(first).send().await.map_err(|e| format!("Téléchargement de l'image impossible : {}", short(&e.to_string(), 140)))?;
        if !r.status().is_success() {
            return Err(format!("Téléchargement de l'image impossible ({})", r.status().as_u16()));
        }
        let b = r.bytes().await.map_err(|e| format!("Téléchargement de l'image impossible : {}", short(&e.to_string(), 140)))?;
        return Ok(b.to_vec());
    }
    Err("Format d'image inconnu".into())
}

// ---------------------------------------------------------------- video

pub async fn generate_video(p: &Provider, prompt: &str, refs: &[(String, Vec<u8>)], duration_s: i32) -> Result<Vec<u8>, String> {
    let base = norm_base(&p.base_url);
    let mut body = json!({
        "model": p.video_model,
        "prompt": prompt,
        "duration": duration_s,
        "resolution": "720p",
        "aspect_ratio": "16:9"
    });
    if let Some((mime, bytes)) = refs.first() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        body["frame_images"] = json!([{
            "type": "image_url",
            "image_url": {"url": format!("data:{};base64,{}", mime, b64)},
            "frame_type": "first_frame"
        }]);
    }
    let submit = http_timeout(60)
        .post(format!("{}/videos", base))
        .bearer_auth(&p.api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("{} : {}", p.label, short(&e.to_string(), 160)))?;
    let st = submit.status();
    let text = submit.text().await.unwrap_or_default();
    if !(st.is_success()) {
        let msg = serde_json::from_str::<Value>(&text).map(|v| err_text(&v)).unwrap_or_else(|_| short(&text, 200));
        return Err(format!("{} ({}) : {}", p.label, st.as_u16(), msg));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
    let job_id = v.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
    if job_id.is_empty() {
        return Err(format!("{} : identifiant de génération vidéo manquant", p.label));
    }
    let mut poll_url = v.get("polling_url").and_then(|x| x.as_str()).map(|s| s.to_string()).unwrap_or_else(|| format!("{}/videos/{}", base, job_id));
    if poll_url.starts_with('/') {
        poll_url = format!("https://openrouter.ai{}", poll_url);
    }
    for _ in 0..150 {
        tokio::time::sleep(Duration::from_secs(4)).await;
        let resp = http_timeout(30)
            .get(&poll_url)
            .bearer_auth(&p.api_key)
            .send()
            .await
            .map_err(|e| format!("{} : suivi vidéo impossible ({})", p.label, short(&e.to_string(), 120)))?;
        let s: Value = resp.json().await.unwrap_or(json!({}));
        let status = s.get("status").and_then(|x| x.as_str()).unwrap_or("");
        if status == "completed" {
            let content_url = format!("{}/videos/{}/content", base, job_id);
            let r = http_timeout(180).get(&content_url).bearer_auth(&p.api_key).send().await.map_err(|e| format!("Téléchargement de la vidéo impossible : {}", short(&e.to_string(), 140)))?;
            if !r.status().is_success() {
                // fall back on the first unsigned url if present
                if let Some(u) = s.get("unsigned_urls").and_then(|u| u.as_array()).and_then(|a| a.first()).and_then(|x| x.as_str()) {
                    let r2 = http_timeout(180).get(u).bearer_auth(&p.api_key).send().await.map_err(|e| format!("Téléchargement de la vidéo impossible : {}", short(&e.to_string(), 140)))?;
                    if !r2.status().is_success() {
                        return Err(format!("Téléchargement de la vidéo impossible ({})", r2.status().as_u16()));
                    }
                    let b = r2.bytes().await.map_err(|e| e.to_string())?;
                    return Ok(b.to_vec());
                }
                return Err(format!("Téléchargement de la vidéo impossible ({})", r.status().as_u16()));
            }
            let b = r.bytes().await.map_err(|e| format!("Téléchargement de la vidéo impossible : {}", short(&e.to_string(), 140)))?;
            return Ok(b.to_vec());
        }
        if status == "failed" || status == "cancelled" {
            return Err(format!("{} : génération vidéo échouée — {}", p.label, err_text(&s)));
        }
    }
    Err(format!("{} : la génération vidéo a expiré", p.label))
}

// ---------------------------------------------------------------- task helpers

fn task_of_job(db: &mut Db, job_id: &str) -> Option<usize> {
    for (i, t) in db.tasks.iter().enumerate() {
        if t.job_id.as_deref() == Some(job_id) {
            return Some(i);
        }
        if let Some(turns) = db.task_turns.get(&t.code) {
            if turns.iter().any(|tr| tr.job_id.as_deref() == Some(job_id)) {
                return Some(i);
            }
        }
    }
    None
}

fn add_task_event(db: &mut Db, task_seq: i64, kind: &str, data: Value) {
    db.next_task_event_id += 1;
    let ev = TaskEventRec { id: db.next_task_event_id, task_seq, at: now_ms(), kind: kind.to_string(), data };
    db.task_events.push(ev);
}

fn mark_task_started(db: &mut Db, job: &Job, events: &mut Vec<EventItem>) {
    let Some(idx) = task_of_job(db, &job.id) else { return };
    let now = now_ms();
    let code = db.tasks[idx].code.clone();
    let seq = db.tasks[idx].seq;
    db.tasks[idx].state = "running".into();
    if db.tasks[idx].started_at.is_none() {
        db.tasks[idx].started_at = Some(now);
    }
    db.tasks[idx].updated_at = now;
    db.tasks[idx].job_id = Some(job.id.clone());
    let rev = db.rev + 1;
    db.tasks[idx].rev = rev;
    if let Some(turns) = db.task_turns.get_mut(&code) {
        for tr in turns.iter_mut() {
            if tr.job_id.as_deref() == Some(job.id.as_str()) {
                tr.state = "running".into();
                if tr.started_at.is_none() {
                    tr.started_at = Some(now);
                }
            }
        }
    }
    let task = db.tasks[idx].clone();
    add_task_event(db, seq, "started", json!({}));
    emit(db, events, "task", serde_json::to_value(&task).unwrap_or(json!({})));
}

fn finish_task(db: &mut Db, job: &Job, ok: bool, error: Option<&str>, events: &mut Vec<EventItem>) {
    let Some(idx) = task_of_job(db, &job.id) else { return };
    let now = now_ms();
    let code = db.tasks[idx].code.clone();
    let seq = db.tasks[idx].seq;
    db.tasks[idx].state = if ok { "done".into() } else { "failed".into() };
    db.tasks[idx].ended_at = Some(now);
    db.tasks[idx].updated_at = now;
    db.tasks[idx].error = error.map(|e| e.to_string());
    db.tasks[idx].note = None;
    let rev = db.rev + 1;
    db.tasks[idx].rev = rev;
    if let Some(turns) = db.task_turns.get_mut(&code) {
        for tr in turns.iter_mut() {
            if tr.job_id.as_deref() == Some(job.id.as_str()) {
                tr.state = if ok { "done".into() } else { "failed".into() };
                tr.ended_at = Some(now);
                tr.error = error.map(|e| e.to_string());
            }
        }
    }
    let task = db.tasks[idx].clone();
    if ok {
        add_task_event(db, seq, "answered", json!({"files": 0}));
    } else {
        add_task_event(db, seq, "failed", json!({"reason": error.unwrap_or("")}));
    }
    emit(db, events, "task", serde_json::to_value(&task).unwrap_or(json!({})));
}

fn emit_counts(db: &mut Db, events: &mut Vec<EventItem>) {
    let unfinished = db.jobs.iter().filter(|j| !is_job_terminal(&j.state) && j.state != "needs_review").count() as i64;
    let review = db.jobs.iter().filter(|j| j.state == "needs_review").count() as i64;
    let failed_unseen = db.jobs.iter().filter(|j| j.state == "failed" && !j.seen).count() as i64;
    emit(db, events, "counts", json!({"unfinished": unfinished, "review": review, "failedUnseen": failed_unseen}));
}

// ---------------------------------------------------------------- worker

pub fn spawn_worker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(700)).await;
            let state = app.state::<AppState>();
            let mut picked: Option<(Job, Vec<Provider>)> = None;
            let mut out_events: Vec<EventItem> = Vec::new();
            {
                let mut db = state.db.lock().await;
                let running = db.jobs.iter().filter(|j| is_job_running(&j.state)).count();
                if running < 4 {
                    let mut best: Option<(i64, i64, usize)> = None;
                    for (i, j) in db.jobs.iter().enumerate() {
                        if j.state == "queued" {
                            if best.map(|(bp, bs, _)| (j.priority > bp) || (j.priority == bp && j.seq < bs)).unwrap_or(true) {
                                best = Some((j.priority, j.seq, i));
                            }
                        }
                    }
                    if let Some((_, _, i)) = best {
                        let now = now_ms();
                        db.jobs[i].state = "generating".into();
                        db.jobs[i].started_at = Some(now);
                        db.jobs[i].updated_at = now;
                        db.jobs[i].attempt_no += 1;
                        let rev = db.bump();
                        db.jobs[i].rev = rev;
                        let job = db.jobs[i].clone();
                        let providers = db.providers.clone();
                        emit(&mut db, &mut out_events, "job", serde_json::to_value(&job).unwrap_or(json!({})));
                        mark_task_started(&mut db, &job, &mut out_events);
                        save_db(&state.paths, &db);
                        picked = Some((job, providers));
                    }
                }
            }
            if !out_events.is_empty() {
                let _ = app.emit("muse:events", &out_events);
            }
            if let Some((job, providers)) = picked {
                let app2 = app.clone();
                let paths = state.paths.clone();
                tokio::spawn(async move {
                    process_job(app2, paths, job, providers).await;
                });
            }
        }
    });
}

async fn gather_refs(app: &AppHandle, job: &Job) -> Vec<(String, Vec<u8>)> {
    if job.reference_ids.is_empty() {
        return Vec::new();
    }
    let state = app.state::<AppState>();
    let mut out = Vec::new();
    for rid in &job.reference_ids {
        let meta = {
            let db = state.db.lock().await;
            db.refs.iter().find(|r| &r.id == rid).map(|r| (r.path.clone(), r.mime.clone()))
        };
        if let Some((path, mime)) = meta {
            if let Ok(bytes) = fs::read(&path) {
                out.push((mime, bytes));
            }
        }
    }
    out
}

async fn build_chat_messages(app: &AppHandle, job: &Job) -> Vec<Value> {
    let mut messages: Vec<Value> = Vec::new();
    if let Some(sys) = &job.system_prompt {
        if !sys.trim().is_empty() {
            messages.push(json!({"role": "system", "content": sys}));
        }
    }
    // Conversation history: earlier completed chat jobs in the same conversation.
    if let Some(cid) = &job.conversation_id {
        let history: Vec<(String, Option<String>)> = {
            let state = app.state::<AppState>();
            let db = state.db.lock().await;
            db.jobs
                .iter()
                .filter(|j| j.kind == "chat" && j.conversation_id.as_deref() == Some(cid.as_str()) && j.seq < job.seq && j.state == "completed")
                .map(|j| (j.prompt.clone(), j.result_text.clone()))
                .collect()
        };
        for (q, a) in history {
            messages.push(json!({"role": "user", "content": q}));
            if let Some(ans) = a {
                messages.push(json!({"role": "assistant", "content": ans}));
            }
        }
    }
    messages.push(json!({"role": "user", "content": job.prompt}));
    messages
}

async fn process_job(app: AppHandle, paths: AppPaths, job: Job, providers: Vec<Provider>) {
    let result: Result<ProcessOutcome, String> = match job.kind.as_str() {
        "chat" => {
            let messages = build_chat_messages(&app, &job).await;
            match chat_completion(&providers, &messages).await {
                Ok(text) => Ok(ProcessOutcome::Chat(text)),
                Err(e) => Err(e),
            }
        }
        "image" => {
            if job.operation == "extend" {
                Err("L'extension vidéo n'est pas encore prise en charge.".into())
            } else {
                match providers.iter().find(|p| provider_can_image(p)) {
                    None => Err("Aucun fournisseur d'images configuré — ajoutez une clé OpenRouter dans Fournisseurs.".into()),
                    Some(p) => {
                        let refs = gather_refs(&app, &job).await;
                        match generate_image(p, &job.prompt, &refs).await {
                            Ok(bytes) => Ok(ProcessOutcome::Image(bytes)),
                            Err(e) => Err(e),
                        }
                    }
                }
            }
        }
        "video" => {
            if job.operation == "extend" {
                Err("L'extension vidéo n'est pas encore prise en charge.".into())
            } else {
                match providers.iter().find(|p| provider_can_video(p)) {
                    None => Err("Aucun fournisseur vidéo configuré — ajoutez une clé OpenRouter dans Fournisseurs.".into()),
                    Some(p) => {
                        let refs = if job.mode == "reference" { gather_refs(&app, &job).await } else { Vec::new() };
                        match generate_video(p, &job.prompt, &refs, 5).await {
                            Ok(bytes) => Ok(ProcessOutcome::Video(bytes)),
                            Err(e) => Err(e),
                        }
                    }
                }
            }
        }
        _ => Err("Type de tâche inconnu".into()),
    };

    let state = app.state::<AppState>();
    let mut events: Vec<EventItem> = Vec::new();
    {
        let mut db = state.db.lock().await;
        let now = now_ms();
        let Some(idx) = db.jobs.iter().position(|j| j.id == job.id) else {
            return;
        };
        match result {
            Ok(ProcessOutcome::Chat(text)) => {
                db.jobs[idx].state = "completed".into();
                db.jobs[idx].result_text = Some(text);
                db.jobs[idx].result_text_truncated = false;
                db.jobs[idx].completed_at = Some(now);
                db.jobs[idx].updated_at = now;
                let rev = db.rev + 1;
                db.jobs[idx].rev = rev;
                let jc = db.jobs[idx].clone();
                emit(&mut db, &mut events, "job", serde_json::to_value(&jc).unwrap_or(json!({})));
                finish_task(&mut db, &jc, true, None, &mut events);
                emit_counts(&mut db, &mut events);
            }
            Ok(ProcessOutcome::Image(bytes)) => match save_media(&mut db, &paths, &job, &bytes, "image") {
                Ok(asset) => {
                    db.jobs[idx].state = "completed".into();
                    db.jobs[idx].completed_at = Some(now);
                    db.jobs[idx].updated_at = now;
                    let rev = db.rev + 1;
                    db.jobs[idx].rev = rev;
                    let jc = db.jobs[idx].clone();
                    let av = crate::jobs::asset_view(&db, &asset);
                    emit(&mut db, &mut events, "job", serde_json::to_value(&jc).unwrap_or(json!({})));
                    emit(&mut db, &mut events, "asset", av);
                    emit_counts(&mut db, &mut events);
                }
                Err(e) => fail_job(&mut db, idx, &e, &mut events),
            },
            Ok(ProcessOutcome::Video(bytes)) => match save_media(&mut db, &paths, &job, &bytes, "video") {
                Ok(asset) => {
                    db.jobs[idx].state = "completed".into();
                    db.jobs[idx].completed_at = Some(now);
                    db.jobs[idx].updated_at = now;
                    let rev = db.rev + 1;
                    db.jobs[idx].rev = rev;
                    let jc = db.jobs[idx].clone();
                    let av = crate::jobs::asset_view(&db, &asset);
                    emit(&mut db, &mut events, "job", serde_json::to_value(&jc).unwrap_or(json!({})));
                    emit(&mut db, &mut events, "asset", av);
                    emit_counts(&mut db, &mut events);
                }
                Err(e) => fail_job(&mut db, idx, &e, &mut events),
            },
            Err(e) => fail_job(&mut db, idx, &e, &mut events),
        }
        save_db(&paths, &db);
    }
    if !events.is_empty() {
        let _ = app.emit("muse:events", &events);
    }
}

enum ProcessOutcome {
    Chat(String),
    Image(Vec<u8>),
    Video(Vec<u8>),
}

fn fail_job(db: &mut Db, idx: usize, message: &str, events: &mut Vec<EventItem>) {
    let now = now_ms();
    db.jobs[idx].state = "failed".into();
    db.jobs[idx].error_class = Some("PROVIDER_ERROR".into());
    db.jobs[idx].error_message = Some(message.to_string());
    db.jobs[idx].completed_at = Some(now);
    db.jobs[idx].updated_at = now;
    let rev = db.rev + 1;
    db.jobs[idx].rev = rev;
    let jc = db.jobs[idx].clone();
    emit(db, events, "job", serde_json::to_value(&jc).unwrap_or(json!({})));
    finish_task(db, &jc, false, Some(message), events);
    if let Some(cid) = &jc.chain_id {
        if let Some(ci) = db.chains.iter().position(|c| &c.id == cid) {
            db.chains[ci].status = "stopped".into();
            db.chains[ci].reason = Some(message.to_string());
            db.chains[ci].updated_at = now;
            let rev = db.rev + 1;
            db.chains[ci].rev = rev;
            let ch = serde_json::to_value(&db.chains[ci]).unwrap_or(json!({}));
            emit(db, events, "chain", ch);
        }
    }
    emit_counts(db, events);
}

fn probe_duration_ms(path: &Path) -> Option<i64> {
    let out = Command::new("ffprobe").args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"]).arg(path).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().ok()?;
    Some((s * 1000.0) as i64)
}

fn make_video_thumb(path: &Path, thumbs_dir: &Path, asset_id: &str) -> Option<String> {
    let _ = fs::create_dir_all(thumbs_dir);
    let dest = thumbs_dir.join(format!("{}.jpg", asset_id));
    for ss in ["0.5", "0"] {
        let ok = Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-ss", ss, "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-vf", "scale=640:-1"])
            .arg(&dest)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok && dest.exists() {
            return Some(dest.to_string_lossy().to_string());
        }
    }
    None
}

fn save_media(db: &mut Db, paths: &AppPaths, job: &Job, bytes: &[u8], kind: &str) -> Result<Asset, String> {
    if bytes.is_empty() {
        return Err("Fichier généré vide".into());
    }
    let lib = db.settings.library_dir.clone();
    let now = now_ms();
    let now_dt = chrono::Local::now();
    let dir = Path::new(&lib).join(now_dt.format("%Y/%m").to_string());
    fs::create_dir_all(&dir).map_err(|e| format!("Impossible de créer le dossier de bibliothèque : {}", e))?;
    let (ext, mime) = if kind == "video" {
        ("mp4", "video/mp4")
    } else {
        // sniff image type
        if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
            ("png", "image/png")
        } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            ("webp", "image/webp")
        } else {
            ("jpg", "image/jpeg")
        }
    };
    let id = new_id("ast_", 14);
    let fname = format!("{}-{}-{}.{}", kind, now_dt.format("%Y%m%d-%H%M%S"), &id[4..10], ext);
    let path = dir.join(&fname);
    fs::write(&path, bytes).map_err(|e| format!("Impossible d'enregistrer le fichier : {}", e))?;
    let sha = sha256_hex(bytes);
    let (width, height) = if kind == "image" {
        image::image_dimensions(&path).unwrap_or((0, 0))
    } else {
        (0, 0)
    };
    let duration_ms = if kind == "video" { probe_duration_ms(&path) } else { None };
    if kind == "video" {
        make_video_thumb(&path, &paths.thumbs_dir, &id);
    }
    let rev = db.bump();
    let asset = Asset {
        id,
        job_id: job.id.clone(),
        batch_id: job.batch_id.clone(),
        path: path.to_string_lossy().to_string(),
        sha256: sha,
        kind: kind.to_string(),
        mime: mime.to_string(),
        width: width as i64,
        height: height as i64,
        duration_ms,
        filename: None,
        bytes: bytes.len() as i64,
        favorite: false,
        trashed_at: None,
        missing: false,
        account_alias: None,
        prompt: job.prompt.clone(),
        site: "muse".into(),
        parent_asset_id: job.source_asset_id.clone(),
        chain_id: job.chain_id.clone(),
        step_index: job.step_index,
        source_status: None,
        source_owner_id: None,
        source_via: None,
        created_at: now,
        rev,
    };
    db.assets.push(asset.clone());
    Ok(asset)
}
