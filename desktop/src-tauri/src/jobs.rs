use crate::models::*;
use crate::store::*;
use base64::Engine;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub fn get_s(input: &Value, key: &str) -> String {
    input
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}
pub fn get_opt_s(input: &Value, key: &str) -> Option<String> {
    input
        .get(key)
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}
pub fn get_b(input: &Value, key: &str) -> bool {
    input.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}
pub fn get_i(input: &Value, key: &str) -> i64 {
    input.get(key).and_then(|v| v.as_i64()).unwrap_or(0)
}
pub fn get_strs(input: &Value, key: &str) -> Vec<String> {
    input
        .get(key)
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

pub fn new_id(prefix: &str, len: usize) -> String {
    let u = uuid::Uuid::new_v4().simple().to_string();
    format!("{}{}", prefix, &u[..len.min(u.len())])
}

pub fn emit(db: &mut Db, events: &mut Vec<EventItem>, kind: &str, payload: Value) {
    let rev = db.bump();
    events.push(EventItem {
        kind: kind.to_string(),
        payload,
        rev,
    });
}

fn emit_counts(db: &mut Db, events: &mut Vec<EventItem>) {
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
    emit(
        db,
        events,
        "counts",
        json!({"unfinished": unfinished, "review": review, "failedUnseen": failed_unseen}),
    );
}

fn job_event(db: &mut Db, events: &mut Vec<EventItem>, j: &Job) {
    let mut payload = serde_json::to_value(j).unwrap_or(json!({}));
    if let Some(o) = payload.as_object_mut() {
        o.insert("rev".into(), json!(db.rev + 1));
    }
    emit(db, events, "job", payload);
}

// ---------------------------------------------------------------- jobs

pub fn cmd_job_create(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let kind = get_s(input, "kind");
    let mode = get_s(input, "mode");
    let prompt = get_s(input, "prompt");
    if prompt.trim().is_empty() {
        return Err(CmdError::validation("Thiếu prompt"));
    }
    let repeat = get_i(input, "repeat").clamp(1, 4);
    let account_pref = {
        let p = get_opt_s(input, "accountPref").unwrap_or_else(|| "auto".into());
        p
    };
    let reference_ids = get_strs(input, "referenceIds");
    let client_request_id = get_s(input, "clientRequestId");
    let mut ids = Vec::new();
    for _ in 0..repeat {
        db.next_job_seq += 1;
        let mut j = Job::new(
            db.next_job_seq,
            &kind,
            &mode,
            &prompt,
            &account_pref,
            reference_ids.clone(),
            if client_request_id.is_empty() {
                None
            } else {
                Some(client_request_id.clone())
            },
            None,
            None,
        );
        if kind == "video" {
            j.video_duration_s = input.get("durationS").and_then(|v| v.as_i64());
            j.video_resolution = get_opt_s(input, "resolution");
            j.video_aspect = get_opt_s(input, "aspectRatio");
        }
        let rev = db.bump();
        j.rev = rev;
        db.jobs.push(j.clone());
        job_event(db, events, &j);
        ids.push(j.id);
    }
    emit_counts(db, events);
    Ok(json!(ids))
}

fn find_job_mut<'a>(db: &'a mut Db, id: &str) -> Result<&'a mut Job, CmdError> {
    db.jobs
        .iter_mut()
        .find(|j| j.id == id)
        .ok_or_else(|| CmdError::not_found("Không còn lượt này"))
}

pub fn cmd_job_cancel(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "jobId");
    let now = now_ms();
    {
        let j = find_job_mut(db, &id)?;
        if !is_job_terminal(&j.state) {
            j.state = "cancelled".into();
            j.completed_at = Some(now);
            j.updated_at = now;
        }
    }
    let j = db.jobs.iter().find(|j| j.id == id).cloned().unwrap();
    job_event(db, events, &j);
    emit_counts(db, events);
    Ok(json!(j))
}

fn retry_job(db: &mut Db, events: &mut Vec<EventItem>, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "jobId");
    let now = now_ms();
    {
        let j = find_job_mut(db, &id)?;
        if !is_job_terminal(&j.state) {
            return Err(CmdError::validation("Lượt này chưa kết thúc"));
        }
        j.state = "queued".into();
        j.error_class = None;
        j.error_message = None;
        j.state_until = None;
        j.completed_at = None;
        j.attempt_no += 1;
        j.updated_at = now;
        j.seen = true;
    }
    let j = db.jobs.iter().find(|j| j.id == id).cloned().unwrap();
    job_event(db, events, &j);
    emit_counts(db, events);
    Ok(json!(j))
}

pub fn cmd_job_retry(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    retry_job(db, events, input)
}
pub fn cmd_job_retry_now(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    retry_job(db, events, input)
}

pub fn cmd_job_prioritize(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "jobId");
    {
        let j = find_job_mut(db, &id)?;
        j.priority += 1;
        j.updated_at = now_ms();
    }
    let j = db.jobs.iter().find(|j| j.id == id).cloned().unwrap();
    job_event(db, events, &j);
    Ok(json!(j))
}

pub fn cmd_job_change_account(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "jobId");
    let pref = get_s(input, "accountPref");
    {
        let j = find_job_mut(db, &id)?;
        if !matches!(j.state.as_str(), "queued" | "held") {
            return Err(CmdError::validation("Chỉ đổi tài khoản cho lượt đang chờ"));
        }
        j.account_pref = pref;
        j.updated_at = now_ms();
    }
    let j = db.jobs.iter().find(|j| j.id == id).cloned().unwrap();
    job_event(db, events, &j);
    Ok(json!(j))
}

pub fn cmd_job_resolve_review(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "jobId");
    let resolution = get_s(input, "resolution");
    let now = now_ms();
    {
        let j = find_job_mut(db, &id)?;
        match resolution.as_str() {
            "import" => {
                j.state = "completed".into();
                j.completed_at = Some(now);
            }
            "resend" => {
                j.state = "queued".into();
                j.completed_at = None;
            }
            _ => {
                j.state = "cancelled".into();
                j.completed_at = Some(now);
            }
        }
        j.updated_at = now;
    }
    let j = db.jobs.iter().find(|j| j.id == id).cloned().unwrap();
    job_event(db, events, &j);
    emit_counts(db, events);
    Ok(json!(j))
}

pub fn job_detail(db: &Db, id: &str) -> Result<Value, CmdError> {
    let j = db
        .jobs
        .iter()
        .find(|j| j.id == id)
        .ok_or_else(|| CmdError::not_found("Không còn lượt này"))?;
    let assets: Vec<Value> = db
        .assets
        .iter()
        .filter(|a| a.job_id == j.id)
        .map(|a| serde_json::to_value(a).unwrap_or(json!({})))
        .collect();
    Ok(json!({
        "job": serde_json::to_value(j).unwrap_or(json!({})),
        "attempts": [],
        "assets": assets
    }))
}

pub fn cmd_job_get(db: &Db, input: &Value) -> Result<Value, CmdError> {
    job_detail(db, &get_s(input, "jobId"))
}

fn job_deletable(db: &Db, j: &Job) -> Result<(), String> {
    if !matches!(j.state.as_str(), "completed" | "failed" | "cancelled") {
        return Err(
            "Seules les tâches terminées (réussies, en échec ou annulées) peuvent être supprimées."
                .into(),
        );
    }
    if is_task_turn_job(j) {
        return Err("Cette entrée appartient à une tâche d'employé et ne peut pas être supprimée depuis la file.".into());
    }
    if let Some(cid) = &j.chain_id {
        if let Some(ch) = db.chains.iter().find(|c| &c.id == cid) {
            if ch.status == "running" {
                return Err(
                    "Impossible de supprimer une étape d'une prolongation en cours.".into(),
                );
            }
        }
    }
    Ok(())
}

fn is_task_turn_job(j: &Job) -> bool {
    j.client_request_id
        .as_deref()
        .map(|s| s.starts_with("staff-turn:"))
        .unwrap_or(false)
}

/// Deletes one finished job from the queue (generated library files are kept).
pub fn cmd_job_delete(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "jobId");
    let Some(idx) = db.jobs.iter().position(|j| j.id == id) else {
        return Err(CmdError::not_found("Tâche introuvable"));
    };
    let job = db.jobs[idx].clone();
    if let Err(msg) = job_deletable(db, &job) {
        return Err(CmdError::validation(msg));
    }
    let kept_assets = db
        .assets
        .iter()
        .filter(|a| a.job_id == id && a.trashed_at.is_none())
        .count();
    db.jobs.remove(idx);
    emit(db, events, "job.deleted", json!({"id": id}));
    emit_counts(db, events);
    Ok(json!({"deleted": true, "jobId": id, "assetsKept": kept_assets}))
}

/// Deletes all finished jobs (completed, failed, cancelled) from the queue, optionally matching a prompt search.
/// Generated library files are kept. Protected task-turn jobs and running chain steps are skipped.
pub fn cmd_job_clear_finished(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let search = get_opt_s(input, "search").map(|s| s.to_lowercase());
    let mut deleted_ids: Vec<String> = Vec::new();
    let mut skipped = 0i64;
    let mut kept = Vec::with_capacity(db.jobs.len());
    let chain_running: std::collections::HashSet<String> = db
        .chains
        .iter()
        .filter(|c| c.status == "running")
        .map(|c| c.id.clone())
        .collect();
    for j in db.jobs.drain(..) {
        let matches = search
            .as_deref()
            .map(|s| j.prompt.to_lowercase().contains(s))
            .unwrap_or(true);
        if !matches {
            kept.push(j);
            continue;
        }
        let finished = matches!(j.state.as_str(), "completed" | "failed" | "cancelled");
        if !finished {
            kept.push(j);
            continue;
        }
        let protected = is_task_turn_job(&j)
            || j.chain_id
                .as_ref()
                .map(|cid| chain_running.contains(cid))
                .unwrap_or(false);
        if protected {
            skipped += 1;
            kept.push(j);
            continue;
        }
        deleted_ids.push(j.id);
    }
    db.jobs = kept;
    for id in &deleted_ids {
        emit(db, events, "job.deleted", json!({"id": id}));
    }
    emit_counts(db, events);
    Ok(json!({
        "deleted": deleted_ids.len(),
        "skipped": skipped,
        "jobIds": deleted_ids
    }))
}

pub fn cmd_job_query(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let states: Vec<String> = get_strs(input, "states");
    let chain_id = get_opt_s(input, "chainId");
    let batch_id_present = input.get("batchId").map(|v| !v.is_null()).unwrap_or(false)
        || input.get("batchId").map(|v| v.is_null()).unwrap_or(false);
    let batch_id = get_opt_s(input, "batchId");
    let account_id = get_opt_s(input, "accountId");
    let kind = get_opt_s(input, "kind");
    let search = get_opt_s(input, "search").map(|s| s.to_lowercase());
    let standalone_only = get_b(input, "standaloneOnly");
    let cursor = input.get("cursor").and_then(|v| v.as_i64());
    let limit = input
        .get("limit")
        .and_then(|v| v.as_i64())
        .unwrap_or(20)
        .clamp(1, 500) as usize;
    let order = get_opt_s(input, "order").unwrap_or_else(|| "desc".into());

    let mut jobs: Vec<&Job> = db
        .jobs
        .iter()
        .filter(|j| {
            if !states.is_empty() && !states.contains(&j.state) {
                return false;
            }
            if let Some(c) = &chain_id {
                if j.chain_id.as_deref() != Some(c.as_str()) {
                    return false;
                }
            }
            if batch_id_present {
                if j.batch_id != batch_id {
                    return false;
                }
            }
            if let Some(a) = &account_id {
                if j.account_id.as_deref() != Some(a.as_str()) {
                    return false;
                }
            }
            if let Some(k) = &kind {
                if &j.kind != k {
                    return false;
                }
            }
            if standalone_only && j.batch_id.is_some() {
                return false;
            }
            if let Some(s) = &search {
                if !j.prompt.to_lowercase().contains(s) {
                    return false;
                }
            }
            true
        })
        .collect();
    jobs.sort_by(|a, b| {
        if order == "asc" {
            a.seq.cmp(&b.seq)
        } else {
            b.seq.cmp(&a.seq)
        }
    });
    let total = jobs.len();
    let filtered: Vec<&Job> = match cursor {
        Some(c) => jobs
            .into_iter()
            .filter(|j| if order == "asc" { j.seq > c } else { j.seq < c })
            .collect(),
        None => jobs,
    };
    let has_more = filtered.len() > limit;
    let page: Vec<Value> = filtered
        .into_iter()
        .take(limit)
        .map(|j| {
            let mut v = job_public(j);
            if let Some(o) = v.as_object_mut() {
                let assets: Vec<Value> = db
                    .assets
                    .iter()
                    .filter(|a| a.job_id == j.id && a.trashed_at.is_none())
                    .map(|a| serde_json::to_value(a).unwrap_or(json!({})))
                    .collect();
                o.insert("assets".into(), Value::Array(assets));
            }
            v
        })
        .collect();
    let next_cursor = if has_more {
        page.last()
            .and_then(|v| v.get("seq"))
            .and_then(|v| v.as_i64())
    } else {
        None
    };
    Ok(json!({ "items": page, "nextCursor": next_cursor, "total": total }))
}

pub fn cmd_job_state_counts(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let batch_id = get_opt_s(input, "batchId");
    let search = get_opt_s(input, "search").map(|s| s.to_lowercase());
    let mut map = serde_json::Map::new();
    for j in &db.jobs {
        if let Some(b) = &batch_id {
            if j.batch_id.as_deref() != Some(b.as_str()) {
                continue;
            }
        }
        if let Some(s) = &search {
            if !j.prompt.to_lowercase().contains(s) {
                continue;
            }
        }
        let n = map.get(&j.state).and_then(|v| v.as_i64()).unwrap_or(0) + 1;
        map.insert(j.state.clone(), json!(n));
        let all = map.get("all").and_then(|v| v.as_i64()).unwrap_or(0) + 1;
        map.insert("all".into(), json!(all));
    }
    Ok(Value::Object(map))
}

pub fn cmd_job_mark_failed_seen(
    db: &mut Db,
    events: &mut Vec<EventItem>,
) -> Result<Value, CmdError> {
    for j in db.jobs.iter_mut().filter(|j| j.state == "failed") {
        j.seen = true;
    }
    emit_counts(db, events);
    Ok(Value::Null)
}

// ---------------------------------------------------------------- batches

fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let t = text.trim_start_matches('\u{feff}');
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut q = false;
    let chars: Vec<char> = t.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if q {
            if c == '"' {
                if i + 1 < chars.len() && chars[i + 1] == '"' {
                    cell.push('"');
                    i += 1;
                } else {
                    q = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' {
            q = true;
        } else if c == ',' {
            row.push(std::mem::take(&mut cell));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && i + 1 < chars.len() && chars[i + 1] == '\n' {
                i += 1;
            }
            row.push(std::mem::take(&mut cell));
            rows.push(std::mem::take(&mut row));
        } else {
            cell.push(c);
        }
        i += 1;
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.into_iter()
        .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
        .collect()
}

fn looks_like_csv(text: &str, file_name: Option<&str>) -> bool {
    if let Some(n) = file_name {
        if n.to_lowercase().ends_with(".csv") {
            return true;
        }
    }
    let first = text
        .trim_start_matches('\u{feff}')
        .lines()
        .next()
        .unwrap_or("")
        .to_lowercase();
    let first = first.trim_start_matches('"');
    first.starts_with("prompt")
        && (first.len() == 6
            || first
                .as_bytes()
                .get(6)
                .map(|b| *b == b'"' || *b == b',')
                .unwrap_or(false))
}

fn summarize_rows(rows: Vec<BatchRow>) -> Value {
    let valid: i64 = rows.iter().filter(|r| r.error.is_none()).count() as i64;
    let total_jobs: i64 = rows
        .iter()
        .filter(|r| r.error.is_none())
        .map(|r| r.repeat)
        .sum();
    let errors = rows.len() as i64 - valid;
    let batch_error = if total_jobs > 1000 {
        Some(format!("Tối đa 1.000 lượt/lô (đang là {})", total_jobs))
    } else {
        None
    };
    json!({ "rows": rows, "validCount": valid, "errorCount": errors, "totalJobs": total_jobs, "batchError": batch_error })
}

pub fn cmd_batch_parse(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let text = get_s(input, "text");
    let file_name = get_opt_s(input, "fileName");
    let base_dir = get_opt_s(input, "baseDir");
    let defaults = input.get("defaults").cloned().unwrap_or(json!({}));
    let def_kind = get_opt_s(&defaults, "kind").unwrap_or_else(|| "image".into());
    let def_mode = get_opt_s(&defaults, "mode").unwrap_or_else(|| "text".into());
    let def_repeat = input
        .get("defaults")
        .and_then(|d| d.get("repeat"))
        .and_then(|v| v.as_i64())
        .unwrap_or(1);
    let resolve = |p: &str| -> String {
        if let Some(base) = &base_dir {
            let pb = Path::new(p);
            if pb.is_absolute() {
                return p.to_string();
            }
            return Path::new(base).join(p).to_string_lossy().to_string();
        }
        p.to_string()
    };
    let mut rows: Vec<BatchRow> = Vec::new();
    if looks_like_csv(&text, file_name.as_deref()) {
        let table = parse_csv(&text);
        let mut iter = table.into_iter();
        let header: Vec<String> = iter
            .next()
            .unwrap_or_default()
            .into_iter()
            .map(|h| h.trim().to_lowercase())
            .collect();
        let idx = |n: &str| header.iter().position(|h| h == n);
        if idx("prompt").is_none() {
            return Ok(
                json!({"rows": [], "validCount": 0, "errorCount": 0, "totalJobs": 0, "batchError": "Tệp CSV cần cột “prompt” ở dòng tiêu đề"}),
            );
        }
        for (i, cells) in iter.enumerate() {
            let get = |n: &str| {
                idx(n)
                    .and_then(|k| cells.get(k))
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default()
            };
            let kind_raw = get("kind").to_lowercase();
            let mode_raw = get("mode").to_lowercase();
            let repeat_raw = get("repeat");
            let kind = if kind_raw == "video" {
                "video".to_string()
            } else if kind_raw == "image" || kind_raw.is_empty() {
                if kind_raw.is_empty() {
                    def_kind.clone()
                } else {
                    "image".into()
                }
            } else {
                def_kind.clone()
            };
            let refp = get("reference");
            let reference = if refp.is_empty() {
                None
            } else {
                Some(resolve(&refp))
            };
            let mode = if mode_raw == "reference" {
                "reference".to_string()
            } else if mode_raw == "text" {
                "text".to_string()
            } else if reference.is_some() {
                "reference".to_string()
            } else {
                def_mode.clone()
            };
            let repeat = if repeat_raw.is_empty() {
                def_repeat
            } else {
                repeat_raw.parse::<i64>().unwrap_or(def_repeat)
            };
            let prompt = get("prompt");
            let mut error: Option<String> = None;
            if prompt.trim().is_empty() {
                error = Some("Thiếu prompt".into());
            } else if prompt.chars().count() > 4000 {
                error = Some("Prompt dài quá 4.000 ký tự".into());
            } else if !(1..=4).contains(&repeat) {
                error = Some("Số lần lặp phải từ 1 đến 4".into());
            } else if mode == "reference" && reference.is_none() {
                error = Some("Chế độ “Từ ảnh” cần đường dẫn ảnh tham chiếu".into());
            } else if let Some(r) = &reference {
                if !Path::new(r).exists() {
                    error = Some("Không tìm thấy ảnh tham chiếu".into());
                }
            }
            if !kind_raw.is_empty() && kind_raw != "image" && kind_raw != "video" {
                error = Some("Cột kind chỉ nhận image hoặc video".into());
            }
            if !mode_raw.is_empty() && mode_raw != "text" && mode_raw != "reference" {
                error = Some("Cột mode chỉ nhận text hoặc reference".into());
            }
            rows.push(BatchRow {
                line: i as i64 + 2,
                prompt: prompt.trim().to_string(),
                kind,
                mode,
                reference,
                repeat,
                error,
            });
        }
    } else {
        for (i, raw) in text.trim_start_matches('\u{feff}').split('\n').enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let prompt = line.to_string();
            let error = if prompt.chars().count() > 4000 {
                Some("Prompt dài quá 4.000 ký tự".to_string())
            } else if !(1..=4).contains(&def_repeat) {
                Some("Số lần lặp phải từ 1 đến 4".into())
            } else {
                None
            };
            rows.push(BatchRow {
                line: i as i64 + 1,
                prompt,
                kind: def_kind.clone(),
                mode: def_mode.clone(),
                reference: None,
                repeat: def_repeat,
                error,
            });
        }
    }
    let _ = db;
    Ok(summarize_rows(rows))
}

pub fn cmd_batch_pick_file(input: &Value) -> Result<Value, CmdError> {
    let _ = input;
    let file = rfd::FileDialog::new()
        .add_filter("Batch", &["txt", "csv"])
        .pick_file();
    let Some(file) = file else {
        return Ok(Value::Null);
    };
    let meta = fs::metadata(&file).map_err(|e| CmdError::internal(e.to_string()))?;
    if meta.len() > 5 * 1024 * 1024 {
        return Err(CmdError::validation("Tệp lớn hơn 5 MB"));
    }
    let text = fs::read_to_string(&file).map_err(|e| CmdError::internal(e.to_string()))?;
    Ok(json!({
        "text": text,
        "fileName": file.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
        "baseDir": file.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
    }))
}

pub fn cmd_batch_save_draft(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_opt_s(input, "id");
    let name = get_s(input, "name");
    let settings: BatchSettings =
        serde_json::from_value(input.get("settings").cloned().unwrap_or(json!({})))
            .map_err(|_| CmdError::validation("Dữ liệu gửi lên không hợp lệ"))?;
    let rows: Vec<BatchRow> =
        serde_json::from_value(input.get("rows").cloned().unwrap_or(json!([])))
            .map_err(|_| CmdError::validation("Dữ liệu gửi lên không hợp lệ"))?;
    let now = now_ms();
    if let Some(id) = id {
        {
            let b = db
                .batches
                .iter_mut()
                .find(|b| b.id == id)
                .ok_or_else(|| CmdError::not_found("Không còn lô này"))?;
            if b.state != "draft" {
                return Err(CmdError::validation("Lô này đã bắt đầu"));
            }
            b.name = if name.trim().is_empty() {
                b.name.clone()
            } else {
                name
            };
            b.settings = settings;
            b.rows = rows;
            let rev = db.rev + 1;
            b.rev = rev;
        }
        let bc = db.batches.iter().find(|b| b.id == id).unwrap().clone();
        let bv = batch_view(db, &bc);
        emit(db, events, "batch", bv.clone());
        Ok(bv)
    } else {
        let rev = db.rev + 1;
        let b = Batch {
            id: new_id("bat_", 12),
            name: if name.trim().is_empty() {
                format!("Lô {}", db.batches.len() + 1)
            } else {
                name
            },
            created_at: now,
            state: "draft".into(),
            settings,
            rows,
            rev,
        };
        db.batches.push(b.clone());
        let bv = batch_view(db, &b);
        emit(db, events, "batch", bv.clone());
        Ok(bv)
    }
}

pub fn cmd_batch_start(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let batch = db
        .batches
        .iter()
        .find(|b| b.id == id)
        .cloned()
        .ok_or_else(|| CmdError::not_found("Không còn lô này"))?;
    if batch.state != "draft" && batch.state != "paused" {
        return Err(CmdError::validation("Lô này không ở trạng thái nháp"));
    }
    if batch.rows.iter().any(|r| r.error.is_none()) == false {
        return Err(CmdError::validation("Lô không có dòng hợp lệ"));
    }
    let mut created = Vec::new();
    for row in &batch.rows {
        if row.error.is_some() {
            continue;
        }
        let mut ref_ids = Vec::new();
        if let Some(r) = &row.reference {
            if let Ok(rv) = add_reference_path(db, paths, r) {
                if let Some(rid) = rv.get("id").and_then(|v| v.as_str()) {
                    ref_ids.push(rid.to_string());
                }
            }
        }
        for _ in 0..row.repeat.clamp(1, 4) {
            db.next_job_seq += 1;
            let mut j = Job::new(
                db.next_job_seq,
                &row.kind,
                &row.mode,
                &row.prompt,
                &batch.settings.account_pref,
                ref_ids.clone(),
                None,
                Some(batch.id.clone()),
                None,
            );
            let rev = db.bump();
            j.rev = rev;
            db.jobs.push(j.clone());
            job_event(db, events, &j);
            created.push(j.id);
        }
    }
    {
        let b = db.batches.iter_mut().find(|b| b.id == id).unwrap();
        b.state = "running".into();
        let rev = db.rev + 1;
        b.rev = rev;
    }
    let bc = db.batches.iter().find(|b| b.id == id).unwrap().clone();
    let bv = batch_view(db, &bc);
    emit(db, events, "batch", bv);
    emit_counts(db, events);
    let b = db.batches.iter().find(|b| b.id == id).unwrap().clone();
    Ok(batch_view(db, &b))
}

fn set_batch_state(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    id: &str,
    state: &str,
) -> Result<Value, CmdError> {
    {
        let b = db
            .batches
            .iter_mut()
            .find(|b| b.id == id)
            .ok_or_else(|| CmdError::not_found("Không còn lô này"))?;
        b.state = state.to_string();
        let rev = db.rev + 1;
        b.rev = rev;
    }
    let bc = db.batches.iter().find(|b| b.id == id).unwrap().clone();
    let bv = batch_view(db, &bc);
    emit(db, events, "batch", bv.clone());
    Ok(bv)
}

pub fn cmd_batch_pause(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    set_batch_state(db, events, &get_s(input, "id"), "paused")
}
pub fn cmd_batch_resume(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    set_batch_state(db, events, &get_s(input, "id"), "running")
}

pub fn cmd_batch_cancel_remaining(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let now = now_ms();
    let positions: Vec<usize> = db
        .jobs
        .iter()
        .enumerate()
        .filter(|(_, j)| {
            j.batch_id.as_deref() == Some(id.as_str())
                && matches!(j.state.as_str(), "queued" | "held")
        })
        .map(|(i, _)| i)
        .collect();
    for i in positions {
        db.jobs[i].state = "cancelled".into();
        db.jobs[i].completed_at = Some(now);
        db.jobs[i].updated_at = now;
        let jc = db.jobs[i].clone();
        job_event(db, events, &jc);
    }
    set_batch_state(db, events, &id, "cancelled")
}

pub fn cmd_batch_retry_failed(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let now = now_ms();
    let positions: Vec<usize> = db
        .jobs
        .iter()
        .enumerate()
        .filter(|(_, j)| j.batch_id.as_deref() == Some(id.as_str()) && j.state == "failed")
        .map(|(i, _)| i)
        .collect();
    for i in positions {
        db.jobs[i].state = "queued".into();
        db.jobs[i].error_class = None;
        db.jobs[i].error_message = None;
        db.jobs[i].completed_at = None;
        db.jobs[i].attempt_no += 1;
        db.jobs[i].updated_at = now;
        let jc = db.jobs[i].clone();
        job_event(db, events, &jc);
    }
    set_batch_state(db, events, &id, "running")
}

pub fn cmd_batch_delete(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let Some(pos) = db.batches.iter().position(|b| b.id == id) else {
        return Ok(Value::Null);
    };
    if db.batches[pos].state != "draft" {
        return Err(CmdError::validation("Chỉ xoá được lô nháp"));
    }
    db.batches.remove(pos);
    emit(db, events, "batch.deleted", json!({"id": id}));
    Ok(Value::Null)
}

pub fn cmd_batch_export_csv(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let b = db
        .batches
        .iter()
        .find(|b| b.id == id)
        .ok_or_else(|| CmdError::not_found("Không còn lô này"))?;
    let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut csv = String::from("line,prompt,kind,mode,state,error\n");
    for row in &b.rows {
        let jobs: Vec<&Job> = db
            .jobs
            .iter()
            .filter(|j| j.batch_id.as_deref() == Some(id.as_str()) && j.prompt == row.prompt)
            .collect();
        let state = jobs
            .first()
            .map(|j| j.state.clone())
            .unwrap_or_else(|| "queued".into());
        csv.push_str(&format!(
            "{},{},{},{},{},{}\n",
            row.line,
            esc(&row.prompt),
            row.kind,
            row.mode,
            state,
            esc(row.error.as_deref().unwrap_or(""))
        ));
    }
    let name = format!("{}.csv", b.name.replace(['/', '\\'], "_"));
    let Some(file) = rfd::FileDialog::new()
        .set_file_name(&name)
        .add_filter("CSV", &["csv"])
        .save_file()
    else {
        return Ok(Value::Null);
    };
    fs::write(&file, csv).map_err(|e| CmdError::internal(format!("Không ghi được tệp: {e}")))?;
    Ok(json!({"path": file.to_string_lossy()}))
}

pub fn cmd_batch_open_folder(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let _ = db
        .batches
        .iter()
        .find(|b| b.id == id)
        .ok_or_else(|| CmdError::not_found("Không còn lô này"))?;
    let _ = open::that(db.settings.library_dir.clone());
    Ok(Value::Null)
}

pub fn cmd_batch_from_assets(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let ids = get_strs(input, "assetIds");
    let mut rows = Vec::new();
    let mut line = 1;
    for id in ids {
        let Some(a) = db.assets.iter().find(|a| a.id == id) else {
            continue;
        };
        let kind = if a.kind == "video" { "video" } else { "image" };
        for _ in 0..1 {
            rows.push(BatchRow {
                line,
                prompt: a.prompt.clone(),
                kind: kind.into(),
                mode: if a.kind == "video" {
                    "reference"
                } else {
                    "text"
                }
                .into(),
                reference: Some(a.path.clone()),
                repeat: 1,
                error: None,
            });
            line += 1;
        }
    }
    let now = now_ms();
    let rev = db.rev + 1;
    let b = Batch {
        id: new_id("bat_", 12),
        name: "Từ thư viện".into(),
        created_at: now,
        state: "draft".into(),
        settings: BatchSettings {
            kind: "image".into(),
            mode: "text".into(),
            account_pref: "auto".into(),
            repeat: 1,
        },
        rows,
        rev,
    };
    db.batches.push(b.clone());
    let bv = batch_view(db, &b);
    emit(db, events, "batch", bv.clone());
    Ok(bv)
}

// ---------------------------------------------------------------- media / references / library

pub fn detect_media(bytes: &[u8], name: &str) -> (String, String, i64, i64) {
    // returns (kind, mime, width, height)
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        let (w, h) = image_dimensions(bytes);
        return ("image".into(), "image/png".into(), w, h);
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let (w, h) = image_dimensions(bytes);
        return ("image".into(), "image/jpeg".into(), w, h);
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let (w, h) = image_dimensions(bytes);
        return ("image".into(), "image/webp".into(), w, h);
    }
    if ext == "mp4" || (bytes.len() >= 12 && &bytes[4..8] == b"ftyp") {
        return ("video".into(), "video/mp4".into(), 0, 0);
    }
    let mime = match ext.as_str() {
        "csv" => "text/csv",
        "txt" => "text/plain",
        "md" => "text/markdown",
        "json" => "application/json",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "mp4" => "video/mp4",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    };
    ("file".into(), mime.into(), 0, 0)
}

fn image_dimensions(bytes: &[u8]) -> (i64, i64) {
    match image::load_from_memory(bytes) {
        Ok(img) => (img.width() as i64, img.height() as i64),
        Err(_) => (0, 0),
    }
}

pub fn add_reference_bytes(
    db: &mut Db,
    paths: &AppPaths,
    bytes: &[u8],
    name: &str,
    allow_docs: bool,
) -> Result<Value, CmdError> {
    if bytes.len() > 20 * 1024 * 1024 {
        return Err(CmdError::new(
            "Tệp tham chiếu lớn hơn 20 MB",
            "attachment_limit",
        ));
    }
    let (kind, mime, w, h) = detect_media(bytes, name);
    if kind == "file" && !allow_docs {
        return Err(CmdError::validation("Đây không phải tệp media"));
    }
    if kind == "file"
        && !matches!(
            mime.as_str(),
            "text/csv" | "text/plain" | "text/markdown" | "application/json" | "application/pdf"
        )
    {
        return Err(CmdError::new(
            "Tệp này không đính kèm được",
            "unsupported_file",
        ));
    }
    let sha = sha256_hex(bytes);
    if let Some(existing) = db.refs.iter().find(|r| r.sha256 == sha) {
        return Ok(ref_view(existing, Some(name.to_string()), None));
    }
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin")
        .to_lowercase();
    let safe_ext: String = ext
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect();
    let file_path = paths.refs_dir.join(format!(
        "{}.{}",
        sha,
        if safe_ext.is_empty() {
            "bin".into()
        } else {
            safe_ext
        }
    ));
    fs::write(&file_path, bytes)
        .map_err(|e| CmdError::internal(format!("Không lưu được tệp: {e}")))?;
    let rec = ReferenceRec {
        id: new_id("ref_", 12),
        sha256: sha,
        path: file_path.to_string_lossy().to_string(),
        mime,
        width: w,
        height: h,
        bytes: bytes.len() as i64,
        kind: if kind == "file" {
            Some("document".into())
        } else {
            Some(kind)
        },
        filename: Some(name.to_string()),
        created_at: now_ms(),
    };
    db.refs.push(rec.clone());
    Ok(ref_view(&rec, Some(name.to_string()), None))
}

pub fn add_reference_path(
    db: &mut Db,
    paths: &AppPaths,
    file_path: &str,
) -> Result<Value, CmdError> {
    let p = Path::new(file_path);
    let meta =
        fs::metadata(p).map_err(|_| CmdError::validation("Không tìm thấy tệp tham chiếu"))?;
    if !meta.is_file() {
        return Err(CmdError::validation("Đây không phải tệp media"));
    }
    if meta.len() > 20 * 1024 * 1024 {
        return Err(CmdError::validation("Tệp tham chiếu lớn hơn 20 MB"));
    }
    let bytes = fs::read(p).map_err(|_| CmdError::validation("Không đọc được tệp"))?;
    let name = p
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "tệp".into());
    add_reference_bytes(db, paths, &bytes, &name, false)
}

pub fn add_chat_attachment_bytes(
    db: &mut Db,
    paths: &AppPaths,
    bytes: &[u8],
    name: &str,
) -> Result<Value, CmdError> {
    add_reference_bytes(db, paths, bytes, name, true)
}

pub fn cmd_reference_pick(db: &mut Db, paths: &AppPaths, input: &Value) -> Result<Value, CmdError> {
    let _ = input;
    let Some(file) = rfd::FileDialog::new()
        .add_filter("Media", &["png", "jpg", "jpeg", "webp", "mp4"])
        .pick_file()
    else {
        return Ok(Value::Null);
    };
    add_reference_path(db, paths, &file.to_string_lossy())
}

pub fn cmd_reference_add_path(
    db: &mut Db,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    add_reference_path(db, paths, &get_s(input, "filePath"))
}

pub fn decode_data_url(data: &str) -> Vec<u8> {
    let b64 = match data.find("base64,") {
        Some(i) => &data[i + 7..],
        None => data,
    };
    base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .unwrap_or_default()
}

pub fn cmd_reference_add_bytes(
    db: &mut Db,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let bytes = decode_data_url(&get_s(input, "data"));
    let name = get_opt_s(input, "name").unwrap_or_else(|| "Ảnh dán".into());
    add_reference_bytes(db, paths, &bytes, &name, false)
}

pub fn cmd_reference_from_asset(
    db: &mut Db,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let path = db
        .assets
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| CmdError::not_found("Không còn tệp này"))?
        .path
        .clone();
    add_reference_path(db, paths, &path)
}

pub fn cmd_chat_pick_attachment(
    db: &mut Db,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let _ = input;
    let Some(file) = rfd::FileDialog::new()
        .add_filter(
            "Tệp",
            &[
                "png", "jpg", "jpeg", "webp", "mp4", "csv", "txt", "md", "json", "pdf",
            ],
        )
        .pick_file()
    else {
        return Ok(Value::Null);
    };
    let _p = file.to_string_lossy().to_string();
    let meta = fs::metadata(&file).map_err(|_| CmdError::validation("Không tìm thấy tệp"))?;
    if meta.len() > 20 * 1024 * 1024 {
        return Err(CmdError::new(
            "Tệp đính kèm lớn hơn 20 MB",
            "attachment_limit",
        ));
    }
    let bytes = fs::read(&file).map_err(|_| CmdError::validation("Không đọc được tệp"))?;
    let name = file
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "tệp".into());
    add_chat_attachment_bytes(db, paths, &bytes, &name)
}

pub fn cmd_chat_attach_path(
    db: &mut Db,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let p = get_s(input, "filePath");
    let pb = Path::new(&p);
    let meta = fs::metadata(pb).map_err(|_| CmdError::validation("Không tìm thấy tệp"))?;
    if meta.len() > 20 * 1024 * 1024 {
        return Err(CmdError::new(
            "Tệp đính kèm lớn hơn 20 MB",
            "attachment_limit",
        ));
    }
    let bytes = fs::read(pb).map_err(|_| CmdError::validation("Không đọc được tệp"))?;
    let name = pb
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "tệp".into());
    add_chat_attachment_bytes(db, paths, &bytes, &name)
}

pub fn cmd_chat_attach_bytes(
    db: &mut Db,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let bytes = decode_data_url(&get_s(input, "data"));
    let name = get_s(input, "name");
    add_chat_attachment_bytes(
        db,
        paths,
        &bytes,
        if name.is_empty() { "Tệp dán" } else { &name },
    )
}

pub fn cmd_chat_create(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let prompt = get_s(input, "prompt");
    if prompt.trim().is_empty() {
        return Err(CmdError::validation("Thiếu câu hỏi"));
    }
    let reference_ids = get_strs(input, "referenceIds");
    let account_pref = get_opt_s(input, "accountPref").unwrap_or_else(|| "auto".into());
    let client_request_id = get_s(input, "clientRequestId");
    let conversation_id = get_opt_s(input, "conversationId");
    db.next_job_seq += 1;
    let mut j = Job::new(
        db.next_job_seq,
        "chat",
        if reference_ids.is_empty() {
            "text"
        } else {
            "reference"
        },
        &prompt,
        &account_pref,
        reference_ids,
        if client_request_id.is_empty() {
            None
        } else {
            Some(client_request_id)
        },
        None,
        None,
    );
    if let Some(c) = conversation_id {
        j.conversation_id = Some(c);
    }
    j.provider_id = get_opt_s(input, "providerId");
    j.model = get_opt_s(input, "model");
    let rev = db.bump();
    j.rev = rev;
    db.jobs.push(j.clone());
    job_event(db, events, &j);
    emit_counts(db, events);
    job_detail(db, &j.id)
}

/// Comparateur de modèles : lance le même prompt (mêmes pièces jointes) sur deux fournisseurs/modèles
/// dans deux conversations séparées partageant un identifiant de comparaison.
pub fn cmd_chat_compare(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let prompt = get_s(input, "prompt");
    if prompt.trim().is_empty() {
        return Err(CmdError::validation("Thiếu câu hỏi"));
    }
    let reference_ids = get_strs(input, "referenceIds");
    let account_pref = get_opt_s(input, "accountPref").unwrap_or_else(|| "auto".into());
    let client_request_id = get_opt_s(input, "clientRequestId");
    let provider_a = input
        .get("providerIdA")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let model_a = input
        .get("modelA")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let provider_b = input
        .get("providerIdB")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let model_b = input
        .get("modelB")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if provider_a.is_none() || model_a.is_none() || provider_b.is_none() || model_b.is_none() {
        return Err(CmdError::validation(
            "Deux fournisseurs/modèles doivent être choisis pour comparer.",
        ));
    }
    let compare_id = format!("cmp_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let mut ids: Vec<(String, String)> = Vec::new();
    for (pid, model, suffix) in [(provider_a, model_a, "a"), (provider_b, model_b, "b")] {
        db.next_job_seq += 1;
        let mut j = Job::new(
            db.next_job_seq,
            "chat",
            if reference_ids.is_empty() {
                "text"
            } else {
                "reference"
            },
            &prompt,
            &account_pref,
            reference_ids.clone(),
            client_request_id
                .as_ref()
                .map(|id| format!("{id}:{suffix}")),
            None,
            None,
        );
        j.provider_id = pid.clone();
        j.model = model.clone();
        j.compare_id = Some(compare_id.clone());
        let rev = db.bump();
        j.rev = rev;
        db.jobs.push(j.clone());
        job_event(db, events, &j);
        ids.push((j.id.clone(), suffix.to_string()));
    }
    emit_counts(db, events);
    let (a, b) = (ids[0].0.clone(), ids[1].0.clone());
    Ok(json!({"comparisonId": compare_id, "a": a, "b": b}))
}

pub fn cmd_chat_comparison(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let cid = get_s(input, "comparisonId");
    let jobs: Vec<Value> = db
        .jobs
        .iter()
        .filter(|j| j.compare_id.as_deref() == Some(cid.as_str()))
        .map(job_public)
        .collect();
    Ok(json!({"comparisonId": cid, "jobs": jobs}))
}

pub fn cmd_chat_conversation(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let cid = get_s(input, "conversationId");
    let jobs: Vec<Value> = db
        .jobs
        .iter()
        .filter(|j| j.conversation_id.as_deref() == Some(cid.as_str()))
        .map(job_public)
        .collect();
    Ok(json!({"conversationId": cid, "jobs": jobs}))
}

pub fn cmd_chat_read_text(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let a = db
        .assets
        .iter()
        .find(|a| a.id == id && a.trashed_at.is_none())
        .ok_or_else(|| CmdError::new("Không còn tệp này", "not_found"))?;
    if a.bytes > 2 * 1024 * 1024 {
        return Err(CmdError::new(
            "Tệp này xem trước được — mở bằng ứng dụng khác",
            "unsupported_file",
        ));
    }
    let text = fs::read_to_string(&a.path).map_err(|_| {
        CmdError::new(
            "Tệp này không xem trước được — mở bằng ứng dụng khác",
            "unsupported_file",
        )
    })?;
    Ok(
        json!({"text": text, "filename": a.filename.clone().unwrap_or_else(|| Path::new(&a.path).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())}),
    )
}

// ---------------------------------------------------------------- extend chains

fn extend_prompt(mode: &str, directive: &Option<String>) -> String {
    if mode == "directive" {
        if let Some(d) = directive.as_deref() {
            if !d.trim().is_empty() {
                return d.to_string();
            }
        }
    }
    "Continue naturellement la vidéo : même style, même sujet, mouvement fluide.".to_string()
}

pub fn cmd_extend_start(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let asset_id = get_s(input, "assetId");
    let asset = db
        .assets
        .iter()
        .find(|a| a.id == asset_id)
        .ok_or_else(|| CmdError::not_found("Không còn tệp này"))?
        .clone();
    if asset.kind != "video" {
        return Err(CmdError::validation("Chỉ kéo dài được video"));
    }
    let mode = get_opt_s(input, "mode").unwrap_or_else(|| "auto".into());
    let directive = get_opt_s(input, "directive");
    let plan: ChainPlan = serde_json::from_value(
        input
            .get("plan")
            .cloned()
            .unwrap_or(json!({"type":"steps","value":1})),
    )
    .unwrap_or(ChainPlan {
        kind: "steps".into(),
        value: 1,
    });
    let client_request_id = get_s(input, "clientRequestId");
    if let Some(existing) = db.jobs.iter().find(|j| {
        j.client_request_id.as_deref() == Some(client_request_id.as_str())
            && j.operation == "extend"
    }) {
        if let Some(cid) = &existing.chain_id {
            if let Some(ch) = db.chains.iter().find(|c| &c.id == cid) {
                return Ok(json!({"chain": ch, "replayed": true}));
            }
        }
    }
    if !db.providers.iter().any(provider_can_video) {
        return Err(CmdError::validation(
            "Aucun fournisseur vidéo configuré — ajoutez une clé OpenRouter dans Fournisseurs.",
        ));
    }
    let src_job = db.jobs.iter().find(|j| j.id == asset.job_id).cloned();
    if src_job
        .as_ref()
        .and_then(|j| j.remote_ref.as_ref())
        .is_none()
    {
        return Err(CmdError::validation(
            "Cette vidéo ne peut pas être étendue : elle n'a pas été générée via OpenRouter.",
        ));
    }
    let now = now_ms();
    let chain_id = new_id("chn_", 12);
    let max_steps = db.settings.extend_max_steps.clamp(1, 60);
    let seg_s = crate::engine::chain_segment_seconds(&plan, asset.duration_ms);
    let rev = db.bump();
    let chain = ExtendChain {
        id: chain_id.clone(),
        site: Some(asset.site.clone()),
        account_id: None,
        account_alias: None,
        root_asset_id: asset.id.clone(),
        mode: mode.clone(),
        directive: directive.clone(),
        plan: plan.clone(),
        max_steps,
        steps_done: 0,
        status: "running".into(),
        reason: None,
        last_asset_id: Some(asset.id.clone()),
        last_duration_ms: asset.duration_ms,
        current_job_id: None,
        api_key_id: None,
        created_at: now,
        updated_at: now,
        rev,
    };
    db.chains.push(chain.clone());
    db.next_job_seq += 1;
    let prompt = extend_prompt(&mode, &directive);
    let mut j = Job::new(
        db.next_job_seq,
        "video",
        "reference",
        &prompt,
        "auto",
        vec![],
        Some(client_request_id),
        None,
        None,
    );
    j.operation = "extend".into();
    j.chain_id = Some(chain_id.clone());
    j.step_index = Some(1);
    j.source_asset_id = Some(asset.id.clone());
    j.extend_mode = Some(mode);
    j.directive = directive;
    j.video_duration_s = Some(seg_s);
    let rev = db.bump();
    j.rev = rev;
    db.jobs.push(j.clone());
    {
        let c = db.chains.iter_mut().find(|c| c.id == chain_id).unwrap();
        c.current_job_id = Some(j.id.clone());
        let rev = db.rev + 1;
        c.rev = rev;
    }
    job_event(db, events, &j);
    let c = db.chains.iter().find(|c| c.id == chain_id).unwrap().clone();
    emit(
        db,
        events,
        "chain",
        serde_json::to_value(&c).unwrap_or(json!({})),
    );
    emit_counts(db, events);
    Ok(json!({"chain": c, "replayed": false}))
}

pub fn cmd_chain_get(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let c = db
        .chains
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| CmdError::not_found("Không còn chuỗi này"))?;
    let jobs: Vec<&Job> = db
        .jobs
        .iter()
        .filter(|j| j.chain_id.as_deref() == Some(id.as_str()))
        .collect();
    let steps: Vec<Value> = jobs
        .iter()
        .map(|j| {
            let asset = db.assets.iter().find(|a| a.job_id == j.id && a.kind == "video");
            json!({"step": j.step_index.unwrap_or(1), "jobId": j.id, "state": j.state, "assetId": asset.map(|a| a.id.clone()), "durationMs": asset.and_then(|a| a.duration_ms), "at": j.completed_at.or(Some(j.created_at))})
        })
        .collect();
    let root = db.assets.iter().find(|a| a.id == c.root_asset_id);
    Ok(json!({"chain": c, "steps": steps, "root": root}))
}

pub fn cmd_chain_list(db: &Db) -> Result<Value, CmdError> {
    let mut chains: Vec<&ExtendChain> = db.chains.iter().collect();
    chains.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(json!(chains))
}

pub fn cmd_chain_cancel(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let now = now_ms();
    let current_job: Option<String>;
    let c = {
        let c = db
            .chains
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| CmdError::not_found("Không còn chuỗi này"))?;
        current_job = c.current_job_id.clone();
        c.status = "cancelled".into();
        c.reason = None;
        c.current_job_id = None;
        c.updated_at = now;
        let rev = db.rev + 1;
        c.rev = rev;
        c.clone()
    };
    if let Some(jid) = current_job {
        if let Some(j) = db.jobs.iter_mut().find(|j| j.id == jid) {
            if !is_job_terminal(&j.state) {
                j.state = "cancelled".into();
                j.completed_at = Some(now);
                j.updated_at = now;
                let jc = j.clone();
                job_event(db, events, &jc);
                emit_counts(db, events);
            }
        }
    }
    emit(
        db,
        events,
        "chain",
        serde_json::to_value(&c).unwrap_or(json!({})),
    );
    Ok(serde_json::to_value(&c).unwrap_or(json!({})))
}

pub fn cmd_chain_continue(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    if !db.providers.iter().any(provider_can_video) {
        return Err(CmdError::validation(
            "Aucun fournisseur vidéo configuré — ajoutez une clé OpenRouter dans Fournisseurs.",
        ));
    }
    let chain = db
        .chains
        .iter()
        .find(|c| c.id == id)
        .cloned()
        .ok_or_else(|| CmdError::not_found("Không còn chuỗi này"))?;
    if chain.steps_done >= chain.max_steps
        || (chain.plan.kind == "steps" && chain.steps_done >= chain.plan.value)
    {
        return Err(CmdError::validation("Cette chaîne est déjà terminée"));
    }
    let src_asset_id = chain
        .last_asset_id
        .clone()
        .unwrap_or_else(|| chain.root_asset_id.clone());
    let asset = db
        .assets
        .iter()
        .find(|a| a.id == src_asset_id)
        .ok_or_else(|| CmdError::not_found("Vidéo source introuvable."))?
        .clone();
    let src_job = db.jobs.iter().find(|j| j.id == asset.job_id).cloned();
    if src_job
        .as_ref()
        .and_then(|j| j.remote_ref.as_ref())
        .is_none()
    {
        return Err(CmdError::validation(
            "Cette vidéo ne peut pas être étendue : elle n'a pas été générée via OpenRouter.",
        ));
    }
    let now = now_ms();
    let next_step = chain.steps_done + 1;
    let seg_s = crate::engine::chain_segment_seconds(&chain.plan, asset.duration_ms);
    let prompt = extend_prompt(&chain.mode, &chain.directive);
    db.next_job_seq += 1;
    let mut j = Job::new(
        db.next_job_seq,
        "video",
        "reference",
        &prompt,
        "auto",
        vec![],
        Some(format!("chain:{}:{}:{}", chain.id, next_step, now)),
        None,
        None,
    );
    j.operation = "extend".into();
    j.chain_id = Some(chain.id.clone());
    j.step_index = Some(next_step);
    j.source_asset_id = Some(asset.id.clone());
    j.extend_mode = Some(chain.mode.clone());
    j.directive = chain.directive.clone();
    j.video_duration_s = Some(seg_s);
    let rev = db.bump();
    j.rev = rev;
    db.jobs.push(j.clone());
    let c = {
        let c = db.chains.iter_mut().find(|c| c.id == id).unwrap();
        c.status = "running".into();
        c.reason = None;
        c.current_job_id = Some(j.id.clone());
        c.updated_at = now;
        let rev = db.rev + 1;
        c.rev = rev;
        c.clone()
    };
    job_event(db, events, &j);
    emit(
        db,
        events,
        "chain",
        serde_json::to_value(&c).unwrap_or(json!({})),
    );
    emit_counts(db, events);
    Ok(serde_json::to_value(&c).unwrap_or(json!({})))
}

// ---------------------------------------------------------------- library

pub fn asset_view(db: &Db, a: &Asset) -> Value {
    let mut v = serde_json::to_value(a).unwrap_or(json!({}));
    if let Some(o) = v.as_object_mut() {
        if let Some(cid) = &a.chain_id {
            let count = db
                .assets
                .iter()
                .filter(|x| x.chain_id.as_ref() == Some(cid) && x.trashed_at.is_none())
                .count();
            if count > 0 {
                o.insert("chainCount".into(), json!(count));
            }
        }
    }
    v
}

pub fn cmd_library_query(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let kind = get_opt_s(input, "kind");
    let collapse = get_b(input, "collapseChains");
    let batch_filter = get_opt_s(input, "batchId");
    let account = get_opt_s(input, "accountAlias");
    let collection_filter = get_opt_s(input, "collectionId");
    let tag_filter = get_opt_s(input, "tag").map(|s| s.to_lowercase());
    let dup_only = get_b(input, "duplicates");
    let fav = input.get("favorite").and_then(|v| v.as_bool());
    let search = get_opt_s(input, "search").map(|s| s.to_lowercase());
    let from_date = input.get("fromDate").and_then(|v| v.as_i64());
    let to_date = input.get("toDate").and_then(|v| v.as_i64());
    let cursor = input.get("cursor").and_then(|v| v.as_i64());
    let sort = get_opt_s(input, "sort").unwrap_or_else(|| "newest".into());
    let limit = input
        .get("limit")
        .and_then(|v| v.as_i64())
        .unwrap_or(60)
        .clamp(1, 500) as usize;

    let mut items: Vec<&Asset> = db
        .assets
        .iter()
        .filter(|a| {
            if a.trashed_at.is_some() {
                return false;
            }
            if let Some(k) = &kind {
                if &a.kind != k {
                    return false;
                }
            }
            if let Some(b) = &batch_filter {
                if b == "__standalone" {
                    if a.batch_id.is_some() {
                        return false;
                    }
                } else if a.batch_id.as_deref() != Some(b.as_str()) {
                    return false;
                }
            }
            if let Some(acc) = &account {
                if a.account_alias.as_deref() != Some(acc.as_str()) {
                    return false;
                }
            }
            if let Some(c) = &collection_filter {
                if c == "__none" {
                    if a.collection_id.is_some() {
                        return false;
                    }
                } else if a.collection_id.as_deref() != Some(c.as_str()) {
                    return false;
                }
            }
            if let Some(tag) = &tag_filter {
                if !a.tags.iter().any(|x| x.to_lowercase() == *tag) {
                    return false;
                }
            }
            if dup_only {
                if a.sha256.is_empty()
                    || db
                        .assets
                        .iter()
                        .filter(|x| x.trashed_at.is_none() && x.sha256 == a.sha256)
                        .count()
                        < 2
                {
                    return false;
                }
            }
            if let Some(f) = fav {
                if a.favorite != f {
                    return false;
                }
            }
            if let Some(s) = &search {
                if !a.prompt.to_lowercase().contains(s) {
                    return false;
                }
            }
            if let Some(fd) = from_date {
                if a.created_at < fd {
                    return false;
                }
            }
            if let Some(td) = to_date {
                if a.created_at > td {
                    return false;
                }
            }
            true
        })
        .collect();
    match sort.as_str() {
        "oldest" => items.sort_by(|a, b| a.created_at.cmp(&b.created_at)),
        "largest" => items.sort_by(|a, b| {
            b.bytes
                .cmp(&a.bytes)
                .then_with(|| b.created_at.cmp(&a.created_at))
        }),
        "smallest" => items.sort_by(|a, b| {
            a.bytes
                .cmp(&b.bytes)
                .then_with(|| b.created_at.cmp(&a.created_at))
        }),
        "longest" => items.sort_by(|a, b| {
            b.duration_ms
                .unwrap_or(0)
                .cmp(&a.duration_ms.unwrap_or(0))
                .then_with(|| b.created_at.cmp(&a.created_at))
        }),
        "shortest" => items.sort_by(|a, b| {
            a.duration_ms
                .unwrap_or(0)
                .cmp(&b.duration_ms.unwrap_or(0))
                .then_with(|| b.created_at.cmp(&a.created_at))
        }),
        _ => items.sort_by(|a, b| b.created_at.cmp(&a.created_at)),
    }
    if collapse {
        let mut seen = std::collections::HashSet::new();
        items.retain(|a| match &a.chain_id {
            Some(c) => seen.insert(c.clone()),
            None => true,
        });
    }
    let total = items.len();
    let offset_sort = !matches!(sort.as_str(), "newest" | "oldest");
    let (page_refs, next_cursor): (Vec<&Asset>, Option<i64>) = if offset_sort {
        let skip = match cursor {
            Some(c) if c < 0 => ((-c - 1) as usize).min(total),
            _ => 0,
        };
        let page_refs: Vec<&Asset> = items.iter().skip(skip).take(limit).copied().collect();
        let end = skip + page_refs.len();
        let next = if end < total {
            Some(-((end as i64) + 1))
        } else {
            None
        };
        (page_refs, next)
    } else if sort == "oldest" {
        let filtered: Vec<&Asset> = match cursor {
            Some(c) => items.into_iter().filter(|a| a.created_at > c).collect(),
            None => items,
        };
        let has_more = filtered.len() > limit;
        let page_refs: Vec<&Asset> = filtered.into_iter().take(limit).collect();
        let next = if has_more {
            page_refs.last().map(|a| a.created_at)
        } else {
            None
        };
        (page_refs, next)
    } else {
        let filtered: Vec<&Asset> = match cursor {
            Some(c) => items.into_iter().filter(|a| a.created_at < c).collect(),
            None => items,
        };
        let has_more = filtered.len() > limit;
        let page_refs: Vec<&Asset> = filtered.into_iter().take(limit).collect();
        let next = if has_more {
            page_refs.last().map(|a| a.created_at)
        } else {
            None
        };
        (page_refs, next)
    };
    let page: Vec<Value> = page_refs.into_iter().map(|a| asset_view(db, a)).collect();
    Ok(json!({"items": page, "nextCursor": next_cursor, "total": total}))
}

pub fn cmd_library_facets(db: &Db) -> Result<Value, CmdError> {
    let mut batch_ids: Vec<String> = Vec::new();
    let mut accounts: Vec<String> = Vec::new();
    for a in db.assets.iter().filter(|a| a.trashed_at.is_none()) {
        if let Some(b) = &a.batch_id {
            if !batch_ids.contains(b) {
                batch_ids.push(b.clone());
            }
        }
        if let Some(al) = &a.account_alias {
            if !accounts.contains(al) {
                accounts.push(al.clone());
            }
        }
    }
    let batches: Vec<Value> = batch_ids
        .iter()
        .map(|id| {
            let name = db
                .batches
                .iter()
                .find(|b| &b.id == id)
                .map(|b| b.name.clone())
                .unwrap_or_else(|| "Lô".into());
            json!({"id": id, "name": name})
        })
        .collect();
    let collections: Vec<Value> = db
        .collections
        .iter()
        .map(|c| {
            let count = db
                .assets
                .iter()
                .filter(|a| a.trashed_at.is_none() && a.collection_id.as_deref() == Some(c.id.as_str()))
                .count();
            json!({"id": c.id, "name": c.name, "count": count, "createdAt": c.created_at, "updatedAt": c.updated_at})
        })
        .collect();
    let mut tag_counts: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
    for a in db.assets.iter().filter(|a| a.trashed_at.is_none()) {
        for t in &a.tags {
            *tag_counts.entry(t.to_lowercase()).or_insert(0) += 1;
        }
    }
    let tags: Vec<Value> = tag_counts
        .into_iter()
        .map(|(tag, count)| json!({"tag": tag, "count": count}))
        .collect();
    Ok(json!({"batches": batches, "accounts": accounts, "collections": collections, "tags": tags}))
}

pub fn cmd_library_collections(db: &Db) -> Result<Value, CmdError> {
    let items: Vec<Value> = db
        .collections
        .iter()
        .map(|c| {
            let count = db
                .assets
                .iter()
                .filter(|a| a.trashed_at.is_none() && a.collection_id.as_deref() == Some(c.id.as_str()))
                .count();
            json!({"id": c.id, "name": c.name, "count": count, "createdAt": c.created_at, "updatedAt": c.updated_at})
        })
        .collect();
    Ok(json!({"items": items}))
}

pub fn cmd_library_collection_save(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let name = get_s(input, "name").trim().to_string();
    if name.is_empty() {
        return Err(CmdError::validation("Nom de collection requis"));
    }
    if name.chars().count() > 80 {
        return Err(CmdError::validation(
            "Nom de collection trop long (80 caractères max)",
        ));
    }
    let now = now_ms();
    let id = get_opt_s(input, "id");
    let collection = if let Some(id) = id {
        let c = db
            .collections
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| CmdError::not_found("Collection introuvable"))?;
        c.name = name;
        c.updated_at = now;
        c.clone()
    } else {
        let c = CollectionRec {
            id: new_id("col_", 12),
            name,
            created_at: now,
            updated_at: now,
        };
        db.collections.push(c.clone());
        c
    };
    let rev = db.bump();
    let view = json!({"id": collection.id, "name": collection.name, "createdAt": collection.created_at, "updatedAt": collection.updated_at, "rev": rev});
    emit(db, events, "collections", view.clone());
    Ok(json!({"collection": view}))
}

pub fn cmd_library_collection_delete(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let before = db.collections.len();
    db.collections.retain(|c| c.id != id);
    if db.collections.len() == before {
        return Err(CmdError::not_found("Collection introuvable"));
    }
    let mut changed = 0;
    for i in 0..db.assets.len() {
        if db.assets[i].collection_id.as_deref() == Some(id.as_str()) {
            db.assets[i].collection_id = None;
            let rev = db.rev + 1;
            db.assets[i].rev = rev;
            let av = serde_json::to_value(&db.assets[i]).unwrap_or(json!({}));
            emit(db, events, "asset", av);
            changed += 1;
        }
    }
    emit(db, events, "collections", json!({"deleted": id}));
    Ok(json!({"deleted": true, "assetsUpdated": changed}))
}

pub fn sanitize_tags(raw: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in raw {
        let tag = t.trim().to_lowercase().chars().take(30).collect::<String>();
        if !tag.is_empty() && !out.contains(&tag) {
            out.push(tag);
            if out.len() >= 20 {
                break;
            }
        }
    }
    out
}

pub fn cmd_library_set_meta(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let ids = get_strs(input, "assetIds");
    if ids.is_empty() {
        return Err(CmdError::validation("Aucun média sélectionné"));
    }
    let tags: Option<Vec<String>> = input.get("tags").and_then(|v| v.as_array()).map(|a| {
        sanitize_tags(
            &a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect::<Vec<_>>(),
        )
    });
    let collection_present = input.get("collectionId").is_some();
    let collection = input
        .get("collectionId")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    if let Some(cid) = &collection {
        if !db.collections.iter().any(|c| &c.id == cid) {
            return Err(CmdError::not_found("Collection introuvable"));
        }
    }
    let mut updated: Vec<Value> = Vec::new();
    for i in 0..db.assets.len() {
        if !ids.contains(&db.assets[i].id) {
            continue;
        }
        if let Some(t) = &tags {
            db.assets[i].tags = t.clone();
        }
        if collection_present {
            db.assets[i].collection_id = collection.clone();
        }
        let rev = db.rev + 1;
        db.assets[i].rev = rev;
        let av = serde_json::to_value(&db.assets[i]).unwrap_or(json!({}));
        emit(db, events, "asset", av.clone());
        updated.push(av);
    }
    Ok(json!({"updated": updated.len(), "assets": updated}))
}

pub fn cmd_library_duplicates(db: &Db) -> Result<Value, CmdError> {
    let mut groups: std::collections::BTreeMap<String, Vec<&Asset>> =
        std::collections::BTreeMap::new();
    for a in db
        .assets
        .iter()
        .filter(|a| a.trashed_at.is_none() && !a.missing && !a.sha256.is_empty())
    {
        groups.entry(a.sha256.clone()).or_default().push(a);
    }
    let mut out = Vec::new();
    let mut duplicate_count = 0usize;
    for (sha, list) in groups {
        if list.len() < 2 {
            continue;
        }
        let mut sorted = list;
        sorted.sort_by_key(|a| a.created_at);
        duplicate_count += sorted.len() - 1;
        out.push(json!({
            "sha256": sha,
            "count": sorted.len(),
            "items": sorted.into_iter().map(|a| asset_view(db, a)).collect::<Vec<_>>()
        }));
    }
    Ok(json!({"groups": out, "duplicateCount": duplicate_count}))
}

pub fn cmd_library_metadata(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let a = db
        .assets
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| CmdError::not_found("Média introuvable"))?;
    let path = Path::new(&a.path);
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut exif_out: Vec<Value> = Vec::new();
    if a.kind == "image" && path.is_file() {
        if let Ok(file) = std::fs::File::open(path) {
            let mut reader = std::io::BufReader::new(file);
            if let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) {
                for tag in [
                    exif::Tag::Make,
                    exif::Tag::Model,
                    exif::Tag::DateTimeOriginal,
                    exif::Tag::DateTime,
                    exif::Tag::Orientation,
                    exif::Tag::ExposureTime,
                    exif::Tag::FNumber,
                    exif::Tag::PhotographicSensitivity,
                    exif::Tag::FocalLength,
                    exif::Tag::LensModel,
                    exif::Tag::Software,
                ] {
                    if let Some(field) = exif.get_field(tag, exif::In::PRIMARY) {
                        let value = field.display_value().with_unit(&exif).to_string();
                        if !value.trim().is_empty() {
                            exif_out.push(json!({"tag": format!("{:?}", tag), "value": value}));
                        }
                    }
                }
            }
        }
    }
    Ok(json!({
        "asset": asset_view(db, a),
        "file": {
            "filename": filename,
            "extension": ext,
            "bytes": std::fs::metadata(path).map(|m| m.len()).unwrap_or(a.bytes as u64),
            "width": a.width,
            "height": a.height,
            "sha256": a.sha256,
            "exists": path.is_file(),
        },
        "exif": exif_out
    }))
}

pub fn cmd_library_export_zip(db: &Db, input: &Value, data_dir: &Path) -> Result<Value, CmdError> {
    let ids = get_strs(input, "assetIds");
    if ids.is_empty() {
        return Err(CmdError::validation("Aucun média sélectionné"));
    }
    if ids.len() > 200 {
        return Err(CmdError::validation("Export ZIP limité à 200 médias"));
    }
    let dir = data_dir.join("exports");
    std::fs::create_dir_all(&dir).map_err(|e| CmdError::internal(e.to_string()))?;
    let path = dir.join(format!("wroom-export-{}.zip", now_ms()));
    let file = std::fs::File::create(&path).map_err(|e| CmdError::internal(e.to_string()))?;
    let mut z = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut manifest = Vec::new();
    let mut count = 0usize;
    for (i, id) in ids.iter().enumerate() {
        let Some(a) = db.assets.iter().find(|a| &a.id == id) else {
            continue;
        };
        let src = Path::new(&a.path);
        if !src.is_file() {
            continue;
        }
        let orig = src.file_name().and_then(|n| n.to_str()).unwrap_or("media");
        let safe: String = orig
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let name = format!("{:03}-{}", i + 1, safe);
        let Ok(bytes) = std::fs::read(src) else {
            continue;
        };
        use std::io::Write;
        if z.start_file(&name, opts).is_err() || z.write_all(&bytes).is_err() {
            continue;
        }
        count += 1;
        manifest.push(json!({"file": name, "id": a.id, "kind": a.kind, "prompt": a.prompt, "sha256": a.sha256, "tags": a.tags}));
    }
    if count == 0 {
        drop(z);
        let _ = std::fs::remove_file(&path);
        return Err(CmdError::validation(
            "Aucun fichier exportable dans la sélection",
        ));
    }
    use std::io::Write;
    let manifest_bytes = serde_json::to_string_pretty(
        &json!({"exportedAt": now_ms(), "count": count, "items": manifest}),
    )
    .unwrap_or_default();
    let _ = z.start_file("manifest.json", opts);
    let _ = z.write_all(manifest_bytes.as_bytes());
    let _ = z.finish();
    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    Ok(json!({"path": path.to_string_lossy(), "count": count, "bytes": bytes}))
}

pub fn cmd_library_reveal(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let a = db
        .assets
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| CmdError::not_found("Không còn tệp này"))?;
    if let Some(parent) = Path::new(&a.path).parent() {
        let _ = open::that(parent);
    }
    Ok(Value::Null)
}

pub fn cmd_library_open(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let a = db
        .assets
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| CmdError::not_found("Không còn tệp này"))?;
    if a.kind == "file" {
        let name = a.filename.clone().unwrap_or_default().to_lowercase();
        let dangerous = [
            ".exe", ".bat", ".cmd", ".ps1", ".sh", ".msi", ".vbs", ".js", ".scr", ".com", ".lnk",
        ];
        if dangerous.iter().any(|e| name.ends_with(e)) {
            return Err(CmdError::new(
                "Loại tệp này có thể chạy chương trình nên app không mở — bấm “Mở thư mục” để xem",
                "unsupported_file",
            ));
        }
    }
    let _ = open::that(&a.path);
    Ok(Value::Null)
}

pub fn cmd_library_copy_file(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let a = db
        .assets
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| CmdError::not_found("Không còn tệp này"))?;
    // Best effort: try wl-copy then xclip on Linux.
    let bytes = fs::read(&a.path).map_err(|_| CmdError::not_found("Không còn tệp này"))?;
    use std::io::Write;
    use std::process::{Command, Stdio};
    let ok = Command::new("wl-copy")
        .arg("--type")
        .arg(&a.mime)
        .stdin(Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            if let Some(mut si) = c.stdin.take() {
                si.write_all(&bytes)?;
            }
            c.wait()
        })
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        let _ = Command::new("xclip")
            .args(["-selection", "clipboard", "-t", &a.mime, "-i", &a.path])
            .spawn()
            .and_then(|mut c| c.wait());
    }
    Ok(Value::Null)
}

pub fn cmd_library_trash(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let ids = get_strs(input, "assetIds");
    let now = now_ms();
    let mut n = 0;
    let positions: Vec<usize> = db
        .assets
        .iter()
        .enumerate()
        .filter(|(_, a)| ids.contains(&a.id) && a.trashed_at.is_none())
        .map(|(i, _)| i)
        .collect();
    for i in positions {
        db.assets[i].trashed_at = Some(now);
        let rev = db.rev + 1;
        db.assets[i].rev = rev;
        let av = serde_json::to_value(&db.assets[i]).unwrap_or(json!({}));
        emit(db, events, "asset", av);
        n += 1;
    }
    Ok(json!({"trashed": n}))
}

pub fn cmd_library_favorite(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let value = get_b(input, "value");
    let av = {
        let a = db
            .assets
            .iter_mut()
            .find(|a| a.id == id)
            .ok_or_else(|| CmdError::not_found("Không còn tệp này"))?;
        a.favorite = value;
        let rev = db.rev + 1;
        a.rev = rev;
        serde_json::to_value(&*a).unwrap_or(json!({}))
    };
    emit(db, events, "asset", av.clone());
    Ok(av)
}

pub fn cmd_library_rescan(db: &mut Db, events: &mut Vec<EventItem>) -> Result<Value, CmdError> {
    let mut missing = 0;
    for i in 0..db.assets.len() {
        let m = !Path::new(&db.assets[i].path).exists();
        if m != db.assets[i].missing {
            db.assets[i].missing = m;
            let rev = db.rev + 1;
            db.assets[i].rev = rev;
            let av = serde_json::to_value(&db.assets[i]).unwrap_or(json!({}));
            emit(db, events, "asset", av);
        }
        if m {
            missing += 1;
        }
    }
    Ok(json!({"missing": missing}))
}

pub fn cmd_library_get(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    match db.assets.iter().find(|a| a.id == id) {
        Some(a) => Ok(asset_view(db, a)),
        None => Ok(Value::Null),
    }
}

#[allow(dead_code)]
pub fn copy_dir_files(_src: &Path, _dst: &PathBuf) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_parse_csv_and_lines() {
        let db = Db::new("/tmp/lib".into());
        let csv = "prompt,kind,mode,reference,repeat\n\"Un chat\",image,text,,2\n\"Un chien\",video,text,,1\n\"\",image,text,,1\n";
        let out = cmd_batch_parse(&db, &json!({"text": csv, "fileName": "lot.csv", "defaults": {"kind": "image", "mode": "text", "repeat": 1}})).unwrap();
        assert_eq!(out["rows"].as_array().unwrap().len(), 3);
        assert_eq!(out["validCount"], 2);
        assert_eq!(out["errorCount"], 1);
        assert_eq!(out["totalJobs"], 3);
        let txt = "Premier prompt\n# commentaire\n\nDeuxieme prompt";
        let out2 = cmd_batch_parse(
            &db,
            &json!({"text": txt, "defaults": {"kind": "image", "mode": "text", "repeat": 2}}),
        )
        .unwrap();
        assert_eq!(out2["validCount"], 2);
        assert_eq!(out2["totalJobs"], 4);
    }

    #[test]
    fn job_create_query_cancel_counts() {
        let mut db = Db::new("/tmp/lib".into());
        seed_providers(&mut db);
        let mut events = Vec::new();
        let ids = cmd_job_create(&mut db, &mut events, &json!({"kind": "image", "mode": "text", "prompt": "Un chat", "repeat": 2, "accountPref": "auto", "clientRequestId": "req-12345678"})).unwrap();
        assert_eq!(ids.as_array().unwrap().len(), 2);
        assert_eq!(db.jobs.len(), 2);
        let page = cmd_job_query(&db, &json!({"limit": 10})).unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 2);
        let id = ids[0].as_str().unwrap();
        cmd_job_cancel(&mut db, &mut events, &json!({"jobId": id})).unwrap();
        let counts = cmd_job_state_counts(&db, &json!({})).unwrap();
        assert_eq!(counts["cancelled"], 1);
        assert_eq!(counts["queued"], 1);
        let detail = cmd_job_get(&db, &json!({"jobId": id})).unwrap();
        assert_eq!(detail["job"]["state"], "cancelled");
    }

    #[test]
    fn job_create_video_options_are_stored() {
        let mut db = Db::new("/tmp/lib".into());
        let mut events = Vec::new();
        let ids = cmd_job_create(&mut db, &mut events, &json!({"kind": "video", "mode": "text", "prompt": "Un robot", "repeat": 1, "accountPref": "auto", "clientRequestId": "req-video-1", "durationS": 8, "resolution": "1080p", "aspectRatio": "9:16"})).unwrap();
        let id = ids[0].as_str().unwrap();
        let j = db.jobs.iter().find(|j| j.id == id).unwrap();
        assert_eq!(j.video_duration_s, Some(8));
        assert_eq!(j.video_resolution.as_deref(), Some("1080p"));
        assert_eq!(j.video_aspect.as_deref(), Some("9:16"));
    }
    #[test]
    fn job_delete_and_clear_only_finished() {
        let mut db = Db::new("/tmp/lib".into());
        seed_providers(&mut db);
        let mut events = Vec::new();
        let ids = cmd_job_create(&mut db, &mut events, &json!({"kind": "image", "mode": "text", "prompt": "A", "repeat": 3, "accountPref": "auto", "clientRequestId": "req-del-1"})).unwrap();
        let ids: Vec<String> = ids
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect();
        // Cannot delete a queued job.
        assert!(cmd_job_delete(&mut db, &mut events, &json!({"jobId": ids[1]})).is_err());
        // Mark one completed and cancel another.
        if let Some(j) = db.jobs.iter_mut().find(|j| j.id == ids[0]) {
            j.state = "completed".into();
        }
        cmd_job_cancel(&mut db, &mut events, &json!({"jobId": ids[2]})).unwrap();
        let del = cmd_job_delete(&mut db, &mut events, &json!({"jobId": ids[0]})).unwrap();
        assert_eq!(del["deleted"], true);
        assert_eq!(db.jobs.len(), 2);
        // Clear finished removes the cancelled job and keeps the queued one.
        let cleared =
            cmd_job_clear_finished(&mut db, &mut events, &json!({"search": "a"})).unwrap();
        assert_eq!(cleared["deleted"], 1);
        assert_eq!(db.jobs.len(), 1);
        assert_eq!(db.jobs[0].id, ids[1]);
        // Protected employee task turns are skipped.
        if let Some(j) = db.jobs.iter_mut().find(|j| j.id == ids[1]) {
            j.state = "completed".into();
            j.client_request_id = Some("staff-turn:1-1-x".into());
        }
        let cleared2 = cmd_job_clear_finished(&mut db, &mut events, &json!({})).unwrap();
        assert_eq!(cleared2["deleted"], 0);
        assert_eq!(cleared2["skipped"], 1);
        assert_eq!(db.jobs.len(), 1);
    }
    fn test_asset(id: &str, path: &Path, sha: &str) -> Asset {
        Asset {
            id: id.into(),
            job_id: "job_test".into(),
            batch_id: None,
            path: path.to_string_lossy().to_string(),
            sha256: sha.into(),
            kind: "image".into(),
            mime: "image/png".into(),
            width: 10,
            height: 10,
            duration_ms: None,
            filename: None,
            bytes: std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0),
            favorite: false,
            trashed_at: None,
            missing: false,
            account_alias: None,
            prompt: "Prompt test".into(),
            site: "muse".into(),
            parent_asset_id: None,
            chain_id: None,
            step_index: None,
            source_status: None,
            source_owner_id: None,
            source_via: None,
            tags: Vec::new(),
            collection_id: None,
            created_at: now_ms(),
            rev: 1,
        }
    }

    #[test]
    fn library_collections_tags_duplicates_export_and_metadata() {
        let base =
            std::env::temp_dir().join(format!("wroom-lib32-{}-{}", std::process::id(), now_ms()));
        let lib = base.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        let a = lib.join("a.png");
        let b = lib.join("b.png");
        std::fs::write(&a, b"meme-contenu").unwrap();
        std::fs::write(&b, b"meme-contenu").unwrap();
        let mut db = Db::new(lib.to_string_lossy().to_string());
        db.assets.push(test_asset("ast_a", &a, "abc123"));
        db.assets.push(test_asset("ast_b", &b, "abc123"));
        let mut events = Vec::new();
        let col =
            cmd_library_collection_save(&mut db, &mut events, &json!({"name": "Clients"})).unwrap();
        let cid = col["collection"]["id"].as_str().unwrap().to_string();
        let meta = cmd_library_set_meta(&mut db, &mut events, &json!({"assetIds": ["ast_a", "ast_b"], "tags": ["Paysage", "paysage", "Client"], "collectionId": cid})).unwrap();
        assert_eq!(meta["updated"], 2);
        assert_eq!(
            db.assets[0].tags,
            vec!["paysage".to_string(), "client".to_string()]
        );
        let q = cmd_library_query(&db, &json!({"collectionId": cid})).unwrap();
        assert_eq!(q["total"], 2);
        let qtag = cmd_library_query(&db, &json!({"tag": "paysage"})).unwrap();
        assert_eq!(qtag["total"], 2);
        let facets = cmd_library_facets(&db).unwrap();
        assert_eq!(facets["collections"][0]["count"], 2);
        assert_eq!(facets["tags"].as_array().unwrap().len(), 2);
        let dups = cmd_library_duplicates(&db).unwrap();
        assert_eq!(dups["duplicateCount"], 1);
        assert_eq!(dups["groups"].as_array().unwrap().len(), 1);
        let exported =
            cmd_library_export_zip(&db, &json!({"assetIds": ["ast_a", "ast_b"]}), &base).unwrap();
        assert_eq!(exported["count"], 2);
        let zpath = exported["path"].as_str().unwrap();
        let zf = std::fs::File::open(zpath).unwrap();
        let mut zr = zip::ZipArchive::new(zf).unwrap();
        assert!(zr.by_name("manifest.json").is_ok());
        assert!(zr.file_names().any(|n| n.ends_with("a.png")));
        let md = cmd_library_metadata(&db, &json!({"assetId": "ast_a"})).unwrap();
        assert_eq!(md["file"]["filename"], "a.png");
        assert_eq!(md["file"]["sha256"], "abc123");
        let del = cmd_library_collection_delete(&mut db, &mut events, &json!({"id": cid})).unwrap();
        assert_eq!(del["assetsUpdated"], 2);
        assert!(db.assets.iter().all(|x| x.collection_id.is_none()));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn chat_compare_creates_two_jobs_on_the_same_prompt() {
        let base = std::env::temp_dir().join(format!("wroom-compare-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&base);
        let mut db = Db::new(base.to_string_lossy().to_string());
        let mut events = Vec::new();
        let res = cmd_chat_compare(
            &mut db,
            &mut events,
            &json!({
                "prompt": "Explique la photosynthèse",
                "providerIdA": "ollama",
                "modelA": "gemma4:e2b",
                "providerIdB": "deepseek",
                "modelB": "deepseek-flash"
            }),
        )
        .unwrap();
        let cid = res["comparisonId"].as_str().unwrap().to_string();
        assert_eq!(db.jobs.len(), 2);
        assert_eq!(db.jobs[0].kind, "chat");
        assert_eq!(db.jobs[1].kind, "chat");
        assert_eq!(db.jobs[0].prompt, "Explique la photosynthèse");
        assert_eq!(db.jobs[1].prompt, "Explique la photosynthèse");
        assert_eq!(db.jobs[0].provider_id.as_deref(), Some("ollama"));
        assert_eq!(db.jobs[1].provider_id.as_deref(), Some("deepseek"));
        assert_eq!(db.jobs[0].model.as_deref(), Some("gemma4:e2b"));
        assert_eq!(db.jobs[1].model.as_deref(), Some("deepseek-flash"));
        assert_eq!(db.jobs[0].compare_id.as_deref(), Some(cid.as_str()));
        assert_eq!(db.jobs[1].compare_id.as_deref(), Some(cid.as_str()));
        assert_ne!(db.jobs[0].conversation_id, db.jobs[1].conversation_id);
        let list = cmd_chat_comparison(&db, &json!({"comparisonId": cid})).unwrap();
        assert_eq!(list["jobs"].as_array().unwrap().len(), 2);
        let bad = cmd_chat_compare(
            &mut db,
            &mut events,
            &json!({"prompt": "Test", "providerIdA": "ollama"}),
        );
        assert!(bad.is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn library_query_sorts_and_paginates_by_offset() {
        let mut db = Db::new("/tmp/lib".into());
        let mk = |id: &str, created: i64, bytes: i64, duration: Option<i64>| Asset {
            id: id.into(),
            job_id: "j".into(),
            batch_id: None,
            path: format!("/tmp/{id}.png"),
            sha256: id.into(),
            kind: if duration.is_some() {
                "video".into()
            } else {
                "image".into()
            },
            mime: "image/png".into(),
            width: 100,
            height: 100,
            duration_ms: duration,
            filename: None,
            bytes,
            favorite: false,
            trashed_at: None,
            missing: false,
            account_alias: None,
            prompt: id.into(),
            site: "local".into(),
            parent_asset_id: None,
            chain_id: None,
            step_index: None,
            source_status: None,
            source_owner_id: None,
            source_via: None,
            tags: vec![],
            collection_id: None,
            created_at: created,
            rev: 1,
        };
        db.assets.push(mk("a", 100, 50, None));
        db.assets.push(mk("b", 200, 500, Some(8000)));
        db.assets.push(mk("c", 300, 10, Some(2000)));
        let newest = cmd_library_query(&db, &json!({"sort": "newest"})).unwrap();
        assert_eq!(newest["items"][0]["id"], "c");
        let oldest = cmd_library_query(&db, &json!({"sort": "oldest"})).unwrap();
        assert_eq!(oldest["items"][0]["id"], "a");
        let largest = cmd_library_query(&db, &json!({"sort": "largest"})).unwrap();
        assert_eq!(largest["items"][0]["id"], "b");
        let smallest = cmd_library_query(&db, &json!({"sort": "smallest"})).unwrap();
        assert_eq!(smallest["items"][0]["id"], "c");
        let longest = cmd_library_query(&db, &json!({"sort": "longest"})).unwrap();
        assert_eq!(longest["items"][0]["id"], "b");
        let shortest = cmd_library_query(&db, &json!({"sort": "shortest"})).unwrap();
        assert_eq!(shortest["items"][0]["id"], "a");
        // Offset cursor pagination for non-date sorts (negative cursor).
        let page1 = cmd_library_query(&db, &json!({"sort": "largest", "limit": 2})).unwrap();
        assert_eq!(page1["items"].as_array().unwrap().len(), 2);
        let cursor = page1["nextCursor"].as_i64().unwrap();
        assert!(cursor < 0);
        let page2 = cmd_library_query(
            &db,
            &json!({"sort": "largest", "limit": 2, "cursor": cursor}),
        )
        .unwrap();
        assert_eq!(page2["items"].as_array().unwrap().len(), 1);
        assert_eq!(page2["items"][0]["id"], "c");
        assert!(page2["nextCursor"].is_null());
    }
}
