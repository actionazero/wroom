use crate::jobs::{emit, get_b, get_opt_s, get_s, get_strs, new_id};
use crate::models::*;
use crate::store::*;
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

const HOME_FILES: [&str; 8] = [
    "IDENTITY.md",
    "SOUL.md",
    "MEMORY.md",
    "USER.md",
    "AGENTS.md",
    "TOOLS.md",
    "HEARTBEAT.md",
    "PROACTIVE_PREFERENCES.md",
];
const CARD_FILES: [&str; 3] = ["IDENTITY.md", "SOUL.md", "MEMORY.md"];
const HANDLE_FALLBACK: &str = "nhan-vien";

fn slugify(name: &str) -> String {
    // Vietnamese-aware, ASCII only: đ→d, strip diacritics via a small mapping using char::is_alphanumeric filter on ASCII.
    let replaced: String = name
        .replace(['đ', 'Đ'], "d")
        .chars()
        .map(|c| {
            // Map common accented Vietnamese/Latin letters to ASCII base letters.
            match c {
                'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ' | 'ă' | 'ằ'
                | 'ắ' | 'ặ' | 'ẳ' | 'ẵ' => 'a',
                'À' | 'Á' | 'Ạ' | 'Ả' | 'Ã' | 'Â' | 'Ầ' | 'Ấ' | 'Ậ' | 'Ẩ' | 'Ẫ' | 'Ă' | 'Ằ'
                | 'Ắ' | 'Ặ' | 'Ẳ' | 'Ẵ' => 'a',
                'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ' => {
                    'e'
                }
                'È' | 'É' | 'Ẹ' | 'Ẻ' | 'Ẽ' | 'Ê' | 'Ề' | 'Ế' | 'Ệ' | 'Ể' | 'Ễ' => {
                    'e'
                }
                'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' => 'i',
                'Ì' | 'Í' | 'Ị' | 'Ỉ' | 'Ĩ' => 'i',
                'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ờ'
                | 'ớ' | 'ợ' | 'ở' | 'ỡ' => 'o',
                'Ò' | 'Ó' | 'Ọ' | 'Ỏ' | 'Õ' | 'Ô' | 'Ồ' | 'Ố' | 'Ộ' | 'Ổ' | 'Ỗ' | 'Ơ' | 'Ờ'
                | 'Ớ' | 'Ợ' | 'Ở' | 'Ỡ' => 'o',
                'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ' => {
                    'u'
                }
                'Ù' | 'Ú' | 'Ụ' | 'Ủ' | 'Ũ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ự' | 'Ử' | 'Ữ' => {
                    'u'
                }
                'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' => 'y',
                'Ỳ' | 'Ý' | 'Ỵ' | 'Ỷ' | 'Ỹ' => 'y',
                c => c.to_ascii_lowercase(),
            }
        })
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let mut out = String::new();
    let mut last_dash = false;
    for c in replaced.chars() {
        if c == '-' {
            if !last_dash && !out.is_empty() {
                out.push('-');
            }
            last_dash = true;
        } else {
            out.push(c);
            last_dash = false;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn clip(s: &str, max: usize) -> String {
    let mut t: String = s.chars().take(max).collect();
    while t.ends_with('-') {
        t.pop();
    }
    t
}

fn make_handle(name: &str, taken: &[String]) -> String {
    let max = 40;
    let mut base = clip(&slugify(name), max);
    if base.len() < 2 {
        base = HANDLE_FALLBACK.to_string();
    }
    if !taken.iter().any(|t| t == &base) {
        return base;
    }
    for n in 2.. {
        let suffix = format!("-{}", n);
        let candidate = format!("{}{}", clip(&base, max - suffix.len()), suffix);
        if !taken.iter().any(|t| t == &candidate) {
            return candidate;
        }
    }
    base
}

fn norm_name(s: &str) -> String {
    s.trim()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn find_emp<'a>(db: &'a Db, id: &str) -> Result<&'a EmployeeRec, CmdError> {
    db.employees
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| CmdError::not_found("Không còn nhân viên này"))
}

fn snapshot_info(s: &EmployeeSnapshot) -> Value {
    json!({
        "id": s.id, "employeeId": s.employee_id, "kind": s.kind, "reason": s.reason,
        "accountId": s.account_id, "accountAlias": s.account_alias,
        "fileCount": s.file_count, "totalBytes": s.total_bytes, "swapId": s.swap_id, "createdAt": s.created_at
    })
}

fn profile_text(bytes: &[u8]) -> Option<String> {
    match std::str::from_utf8(bytes) {
        Ok(s) if !s.contains('\0') => Some(s.to_string()),
        _ => None,
    }
}

fn file_views(paths: &AppPaths, id: &str) -> Vec<Value> {
    list_employee_files(paths, id)
        .into_iter()
        .map(|f| {
            let group = profile_group(&f.path).unwrap_or("memory");
            json!({"path": f.path, "size": f.size, "sha256": f.sha256, "group": group, "restorable": group != "config"})
        })
        .collect()
}

fn make_employee_snapshot(
    db: &mut Db,
    paths: &AppPaths,
    employee_id: &str,
    kind: &str,
    reason: &str,
    account_id: Option<String>,
    account_alias: Option<String>,
    swap_id: Option<String>,
) -> EmployeeSnapshot {
    let files = list_employee_files(paths, employee_id);
    let snap_id = new_id("snp_", 12);
    let dir = paths.employee_snapshots_dir(employee_id).join(&snap_id);
    let _ = fs::create_dir_all(&dir);
    for f in &files {
        let src = paths.employee_files_dir(employee_id).join(&f.path);
        let dst = dir.join(&f.path);
        if let Some(p) = dst.parent() {
            let _ = fs::create_dir_all(p);
        }
        let _ = fs::copy(&src, &dst);
    }
    let total: i64 = files.iter().map(|f| f.size).sum();
    let snap = EmployeeSnapshot {
        id: snap_id,
        employee_id: employee_id.to_string(),
        kind: kind.to_string(),
        reason: reason.to_string(),
        account_id,
        account_alias,
        file_count: files.len() as i64,
        total_bytes: total,
        files,
        dirs: vec![],
        skipped: vec![],
        swap_id,
        created_at: now_ms(),
    };
    db.snapshots.push(snap.clone());
    snap
}

fn emit_employee(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    e: &EmployeeRec,
) -> Value {
    let v = employee_view(db, paths, e);
    let mut payload = v.clone();
    if let Some(o) = payload.as_object_mut() {
        o.insert("rev".into(), json!(db.rev + 1));
    }
    emit(db, events, "employee", payload);
    v
}

pub fn cmd_employee_detail(db: &Db, paths: &AppPaths, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let e = find_emp(db, &id)?;
    let files = file_views(paths, &id);
    let mut snapshots: Vec<&EmployeeSnapshot> = db
        .snapshots
        .iter()
        .filter(|s| s.employee_id == id)
        .collect();
    snapshots.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    let swaps: Vec<&SwapRec> = db.swaps.iter().filter(|s| s.employee_id == id).collect();
    let cards: Vec<Value> = CARD_FILES
        .iter()
        .map(|p| match read_employee_file(paths, &id, p) {
            Ok(bytes) => {
                let text = profile_text(&bytes).unwrap_or_default();
                let chars: Vec<char> = text.chars().collect();
                let truncated = chars.len() > 1200;
                let head: String = chars.into_iter().take(1200).collect();
                json!({"path": p, "exists": true, "text": head, "truncated": truncated})
            }
            Err(_) => json!({"path": p, "exists": false, "text": "", "truncated": false}),
        })
        .collect();
    Ok(json!({
        "employee": employee_view(db, paths, e),
        "files": files,
        "skills": [],
        "snapshots": snapshots.iter().map(|s| snapshot_info(s)).collect::<Vec<_>>(),
        "swaps": swaps,
        "cards": cards
    }))
}

pub fn cmd_employee_create(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let raw_name = get_s(input, "name");
    let name = raw_name
        .trim()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if name.is_empty() {
        return Err(CmdError::validation("Nhập tên nhân viên"));
    }
    if name.chars().count() > 60 {
        return Err(CmdError::validation("Tên tối đa 60 ký tự"));
    }
    let nk = norm_name(&name);
    if db.employees.iter().any(|e| norm_name(&e.name) == nk) {
        return Err(CmdError::validation("Tên đã có"));
    }
    let desc = get_opt_s(input, "description").unwrap_or_default();
    if desc.chars().count() > 280 {
        return Err(CmdError::validation("Mô tả tối đa 280 ký tự"));
    }
    let avatar = input
        .get("avatar")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .clamp(0, 7);
    let account_id = get_opt_s(input, "accountId");
    if let Some(aid) = &account_id {
        let acc = db
            .accounts
            .iter()
            .find(|a| &a.id == aid)
            .ok_or_else(|| CmdError::not_found("Không còn tài khoản này"))?;
        if db
            .employees
            .iter()
            .any(|e| e.account_id.as_deref() == Some(aid.as_str()))
        {
            return Err(CmdError::new(
                format!("Tài khoản {} đã gắn với nhân viên khác", acc.alias),
                "busy",
            ));
        }
    }
    let taken: Vec<String> = db.employees.iter().map(|e| e.handle.clone()).collect();
    let handle = make_handle(&name, &taken);
    let now = now_ms();
    let rev = db.rev + 1;
    let e = EmployeeRec {
        id: format!("em_{}", uuid::Uuid::new_v4().simple().to_string()),
        name,
        handle,
        description: desc,
        avatar,
        account_id,
        swap_mode: "merge".into(),
        auto_swap: false,
        synced_at: None,
        sync_error: None,
        sync_error_at: None,
        skipped: vec![],
        created_at: now,
        updated_at: now,
        rev,
    };
    let _ = fs::create_dir_all(paths.employee_files_dir(&e.id));
    db.employees.push(e.clone());
    Ok(emit_employee(db, events, paths, &e))
}

pub fn cmd_employee_update(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let existing = find_emp(db, &id)?.clone();
    let mut e = existing.clone();
    if let Some(name_raw) = get_opt_s(input, "name") {
        let name = name_raw
            .trim()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if name.is_empty() {
            return Err(CmdError::validation("Nhập tên nhân viên"));
        }
        if name.chars().count() > 60 {
            return Err(CmdError::validation("Tên tối đa 60 ký tự"));
        }
        let nk = norm_name(&name);
        if db
            .employees
            .iter()
            .any(|x| x.id != id && norm_name(&x.name) == nk)
        {
            return Err(CmdError::validation("Tên đã có"));
        }
        e.name = name;
    }
    if let Some(h) = get_opt_s(input, "handle") {
        let h = h.trim().to_string();
        if !(2..=40).contains(&h.len())
            || !h
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            || h.starts_with('-')
            || h.ends_with('-')
        {
            return Err(CmdError::validation(
                "Tên gọi chỉ gồm chữ thường không dấu, số và gạch nối",
            ));
        }
        if db.employees.iter().any(|x| x.id != id && x.handle == h) {
            return Err(CmdError::validation("Tên gọi đã có"));
        }
        e.handle = h;
    }
    if let Some(d) = get_opt_s(input, "description") {
        if d.chars().count() > 280 {
            return Err(CmdError::validation("Mô tả tối đa 280 ký tự"));
        }
        e.description = d;
    }
    if let Some(a) = input.get("avatar").and_then(|v| v.as_i64()) {
        e.avatar = a.clamp(0, 7);
    }
    if let Some(m) = get_opt_s(input, "swapMode") {
        if m == "merge" || m == "clean" {
            e.swap_mode = m;
        }
    }
    if let Some(b) = input.get("autoSwap").and_then(|v| v.as_bool()) {
        e.auto_swap = b;
    }
    e.updated_at = now_ms();
    let rev = db.rev + 1;
    e.rev = rev;
    let idx = db.employees.iter().position(|x| x.id == id).unwrap();
    db.employees[idx] = e.clone();
    Ok(emit_employee(db, events, paths, &e))
}

pub fn cmd_employee_remove(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let e = find_emp(db, &id)?.clone();
    if get_s(input, "confirmName") != e.name {
        return Err(CmdError::new("Gõ đúng tên nhân viên để xoá", "confirm"));
    }
    let now = now_ms();
    // Cancel open tasks.
    let open: Vec<usize> = db
        .tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            t.employee_id == id
                && matches!(t.state.as_str(), "queued" | "running" | "waiting_account")
        })
        .map(|(i, _)| i)
        .collect();
    for i in open {
        db.tasks[i].state = "cancelled".into();
        db.tasks[i].ended_at = Some(now);
        db.tasks[i].error = Some("Nhân viên đã bị xoá".into());
        db.tasks[i].updated_at = now;
        let tc = db.tasks[i].clone();
        let rev = db.bump();
        let _ = rev;
        emit(
            db,
            events,
            "task",
            serde_json::to_value(&tc).unwrap_or(json!({})),
        );
    }
    db.employees.retain(|x| x.id != id);
    db.snapshots.retain(|s| s.employee_id != id);
    db.swaps.retain(|s| s.employee_id != id);
    let _ = fs::remove_dir_all(paths.employees_dir.join(&id));
    emit(db, events, "employee.deleted", json!({"id": id}));
    Ok(Value::Null)
}

pub fn cmd_employee_detach(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    {
        let idx = db
            .employees
            .iter()
            .position(|e| e.id == id)
            .ok_or_else(|| CmdError::not_found("Không còn nhân viên này"))?;
        db.employees[idx].account_id = None;
        db.employees[idx].updated_at = now_ms();
        let rev = db.rev + 1;
        db.employees[idx].rev = rev;
    }
    let e = db.employees.iter().find(|e| e.id == id).unwrap().clone();
    Ok(emit_employee(db, events, paths, &e))
}

pub fn cmd_employee_sync(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let e = find_emp(db, &id)?.clone();
    let account_alias = e
        .account_id
        .as_ref()
        .and_then(|a| db.accounts.iter().find(|x| &x.id == a))
        .map(|a| a.alias.clone());
    make_employee_snapshot(
        db,
        paths,
        &id,
        "profile",
        "Sao lưu",
        e.account_id.clone(),
        account_alias,
        None,
    );
    let idx = db.employees.iter().position(|x| x.id == id).unwrap();
    db.employees[idx].synced_at = Some(now_ms());
    db.employees[idx].updated_at = now_ms();
    db.employees[idx].sync_error = None;
    let rev = db.rev + 1;
    db.employees[idx].rev = rev;
    let e2 = db.employees[idx].clone();
    emit_employee(db, events, paths, &e2);
    Ok(json!({"changed": 0}))
}

pub fn cmd_employee_read_file(db: &Db, paths: &AppPaths, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let _ = find_emp(db, &id)?;
    let path = get_s(input, "path");
    let rel = safe_rel_path(&path)?;
    let group = profile_group(&rel).ok_or_else(|| CmdError::validation("Tệp ngoài hồ sơ"))?;
    let bytes = read_employee_file(paths, &id, &rel)?;
    let text = profile_text(&bytes);
    Ok(json!({
        "path": rel, "size": bytes.len(), "sha256": sha256_hex(&bytes), "group": group,
        "editable": group != "config", "text": text
    }))
}

pub fn cmd_employee_write_file(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let e = find_emp(db, &id)?.clone();
    let path = get_s(input, "path");
    let rel = safe_rel_path(&path)?;
    let group = profile_group(&rel).ok_or_else(|| CmdError::validation("Tệp ngoài hồ sơ"))?;
    if group == "config" {
        return Err(CmdError::validation(
            "Tệp thiết lập chỉ được sao lưu, không sửa",
        ));
    }
    if input.get("baseSha256").is_some() {
        let current = read_employee_file(paths, &id, &rel)
            .ok()
            .map(|b| sha256_hex(&b));
        let base = input
            .get("baseSha256")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        if current != base {
            return Err(CmdError::new(
                "Tệp đã đổi từ lúc mở — tải lại bản mới rồi sửa tiếp",
                "conflict",
            ));
        }
    }
    let text = get_s(input, "text");
    let bytes = text.as_bytes();
    if bytes.len() > 4 * 1024 * 1024 {
        return Err(CmdError::validation("Tệp lớn hơn 4 MB"));
    }
    write_employee_file_bytes(paths, &id, &rel, bytes)?;
    let now = now_ms();
    let account_alias = e
        .account_id
        .as_ref()
        .and_then(|a| db.accounts.iter().find(|x| &x.id == a))
        .map(|a| a.alias.clone());
    make_employee_snapshot(
        db,
        paths,
        &id,
        "profile",
        "Sửa tệp",
        e.account_id.clone(),
        account_alias,
        None,
    );
    {
        let idx = db.employees.iter().position(|x| x.id == id).unwrap();
        db.employees[idx].synced_at = Some(now);
        db.employees[idx].updated_at = now;
        let rev = db.rev + 1;
        db.employees[idx].rev = rev;
    }
    let e2 = db.employees.iter().find(|x| x.id == id).unwrap().clone();
    emit_employee(db, events, paths, &e2);
    let bytes2 = read_employee_file(paths, &id, &rel)?;
    Ok(json!({
        "path": rel, "size": bytes2.len(), "sha256": sha256_hex(&bytes2), "group": group,
        "editable": true, "text": profile_text(&bytes2)
    }))
}

pub fn cmd_employee_restore(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let e = find_emp(db, &id)?.clone();
    let snap_id = get_s(input, "snapshotId");
    let snap = db
        .snapshots
        .iter()
        .find(|s| s.id == snap_id && s.employee_id == id)
        .cloned()
        .ok_or_else(|| CmdError::not_found("Không còn bản sao lưu này"))?;
    let account_alias = e
        .account_id
        .as_ref()
        .and_then(|a| db.accounts.iter().find(|x| &x.id == a))
        .map(|a| a.alias.clone());
    make_employee_snapshot(
        db,
        paths,
        &id,
        "profile",
        "Trước khi khôi phục",
        e.account_id.clone(),
        account_alias,
        None,
    );
    let files_root = paths.employee_files_dir(&id);
    // Remove current restorable files.
    for f in list_employee_files(paths, &id) {
        if let Some(g) = profile_group(&f.path) {
            if g != "config" {
                let _ = fs::remove_file(files_root.join(&f.path));
            }
        }
    }
    let snap_dir = paths.employee_snapshots_dir(&id).join(&snap.id);
    for f in &snap.files {
        if let Some(g) = profile_group(&f.path) {
            if g != "config" {
                let src = snap_dir.join(&f.path);
                if let Ok(bytes) = fs::read(&src) {
                    let _ = write_employee_file_bytes(paths, &id, &f.path, &bytes);
                }
            }
        }
    }
    {
        let idx = db.employees.iter().position(|x| x.id == id).unwrap();
        db.employees[idx].synced_at = Some(now_ms());
        db.employees[idx].updated_at = now_ms();
        let rev = db.rev + 1;
        db.employees[idx].rev = rev;
    }
    let e2 = db.employees.iter().find(|x| x.id == id).unwrap().clone();
    let v = emit_employee(db, events, paths, &e2);
    Ok(v)
}

pub fn cmd_employee_export_zip(
    db: &mut Db,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let e = find_emp(db, &id)?.clone();
    let file_name = format!("{}-wroom-employee.zip", e.handle);
    let files = list_employee_files(paths, &id);
    let Some(dest) = rfd::FileDialog::new()
        .set_file_name(&file_name)
        .add_filter("ZIP", &["zip"])
        .save_file()
    else {
        return Ok(
            json!({"saved": false, "fileName": file_name, "files": files.iter().filter(|f| profile_group(&f.path) != Some("config")).count(), "ageMs": null}),
        );
    };
    let file = fs::File::create(&dest).map_err(|err| {
        CmdError::new(
            format!("Không ghi được tệp ZIP vào thư mục đã chọn: {err}"),
            "io",
        )
    })?;
    let mut zipw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let meta = json!({"name": e.name, "handle": e.handle, "description": e.description, "avatar": e.avatar});
    zipw.start_file("wroom/employee.json", opts)
        .map_err(|err| CmdError::internal(err.to_string()))?;
    let _ = zipw.write_all(meta.to_string().as_bytes());
    let mut count = 0;
    for f in &files {
        if profile_group(&f.path) == Some("config") {
            continue;
        }
        if let Ok(bytes) = read_employee_file(paths, &id, &f.path) {
            zipw.start_file(format!("wroom/files/{}", f.path), opts)
                .map_err(|err| CmdError::internal(err.to_string()))?;
            let _ = zipw.write_all(&bytes);
            count += 1;
        }
    }
    zipw.finish()
        .map_err(|err| CmdError::internal(err.to_string()))?;
    let _ = db;
    Ok(json!({"saved": true, "fileName": file_name, "files": count, "ageMs": null}))
}

pub fn cmd_employee_import_zip(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let Some(src) = rfd::FileDialog::new()
        .add_filter("ZIP", &["zip"])
        .pick_file()
    else {
        return Ok(Value::Null);
    };
    let file =
        fs::File::open(&src).map_err(|_| CmdError::validation("Không đọc được tệp ZIP đã chọn"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|_| CmdError::validation("Không đọc được tệp ZIP đã chọn"))?;
    let mut meta: Value = json!({});
    let mut profile_files: Vec<(String, Vec<u8>)> = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|_| CmdError::validation("Không đọc được tệp ZIP đã chọn"))?;
        let name = entry.name().to_string();
        let mut bytes = Vec::new();
        let _ = entry.read_to_end(&mut bytes);
        if name.ends_with("employee.json") {
            if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
                meta = v;
            }
        } else if let Some(rel) = name
            .strip_prefix("wroom/files/")
            .or_else(|| name.strip_prefix("wroom/"))
            .or_else(|| {
                // Also accept plain profile paths, or a single leading folder.
                profile_group(&name).map(|_| name.as_str()).or_else(|| {
                    name.split_once('/')
                        .map(|(_, r)| r)
                        .filter(|r| profile_group(r).is_some())
                })
            })
        {
            let rel = rel.trim_start_matches('/');
            if profile_group(rel).is_some() {
                profile_files.push((rel.to_string(), bytes));
            }
        }
    }
    let name = get_opt_s(input, "name")
        .or_else(|| {
            meta.get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .or_else(|| src.file_stem().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| "Nhân viên".into());
    let mut create_input = json!({
        "name": name,
        "description": meta.get("description").and_then(|v| v.as_str()).unwrap_or(""),
        "avatar": meta.get("avatar").and_then(|v| v.as_i64()).unwrap_or(0)
    });
    let view = cmd_employee_create(db, events, paths, &create_input)?;
    let id = view
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    for (rel, bytes) in profile_files {
        let _ = write_employee_file_bytes(paths, &id, &rel, &bytes);
    }
    let now = now_ms();
    let e = find_emp(db, &id)?.clone();
    if !e.skipped.is_empty() {
        let _ = &mut create_input;
    }
    make_employee_snapshot(db, paths, &id, "profile", "Nhập từ ZIP", None, None, None);
    {
        let idx = db.employees.iter().position(|x| x.id == id).unwrap();
        db.employees[idx].synced_at = Some(now);
        db.employees[idx].updated_at = now;
        let rev = db.rev + 1;
        db.employees[idx].rev = rev;
    }
    let e2 = db.employees.iter().find(|x| x.id == id).unwrap().clone();
    Ok(emit_employee(db, events, paths, &e2))
}

pub fn cmd_employee_preview_swap(
    db: &Db,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let _e = find_emp(db, &id)?;
    let to = get_s(input, "toAccountId");
    let acc = db
        .accounts
        .iter()
        .find(|a| a.id == to)
        .ok_or_else(|| CmdError::not_found("Không còn tài khoản này"))?;
    if db
        .employees
        .iter()
        .any(|x| x.id != id && x.account_id.as_deref() == Some(to.as_str()))
    {
        return Err(CmdError::new(
            format!("Tài khoản {} đã gắn với nhân viên khác", acc.alias),
            "busy",
        ));
    }
    let mode = get_opt_s(input, "mode").unwrap_or_else(|| "merge".into());
    let files = list_employee_files(paths, &id);
    let written = files
        .iter()
        .filter(|f| matches!(profile_group(&f.path), Some("home" | "memory" | "skills")))
        .count();
    Ok(json!({
        "toAccountId": to, "toAlias": acc.alias, "mode": mode,
        "written": written, "deleted": 0, "matched": 0, "kept": 0,
        "deletePaths": [], "skipped": []
    }))
}

pub fn cmd_employee_swap(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let e = find_emp(db, &id)?.clone();
    let to = get_s(input, "toAccountId");
    let acc = db
        .accounts
        .iter()
        .find(|a| a.id == to)
        .ok_or_else(|| CmdError::not_found("Không còn tài khoản này"))?
        .clone();
    if db
        .employees
        .iter()
        .any(|x| x.id != id && x.account_id.as_deref() == Some(to.as_str()))
    {
        return Err(CmdError::new(
            format!("Tài khoản {} đã gắn với nhân viên khác", acc.alias),
            "busy",
        ));
    }
    let mode = get_opt_s(input, "mode").unwrap_or_else(|| e.swap_mode.clone());
    if mode == "clean" {
        if input
            .get("confirmAlias")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .unwrap_or("")
            != acc.alias.trim()
        {
            return Err(CmdError::new(
                "Gõ đúng tên tài khoản đích để xác nhận làm sạch",
                "confirm",
            ));
        }
    }
    let now = now_ms();
    let from_account_id = e.account_id.clone();
    let from_alias = from_account_id
        .as_ref()
        .and_then(|a| db.accounts.iter().find(|x| &x.id == a))
        .map(|a| a.alias.clone());
    let files = list_employee_files(paths, &id);
    let written = files
        .iter()
        .filter(|f| matches!(profile_group(&f.path), Some("home" | "memory" | "skills")))
        .count() as i64;
    let rev = db.rev + 1;
    let swap = SwapRec {
        id: new_id("swp_", 12),
        employee_id: id.clone(),
        from_account_id,
        from_alias,
        to_account_id: to.clone(),
        to_alias: acc.alias.clone(),
        mode,
        reason: "manual".into(),
        state: "done".into(),
        step: 7,
        source_snapshot_id: None,
        source_age_ms: None,
        dest_snapshot_id: None,
        written,
        deleted: 0,
        matched: 0,
        kept: 0,
        error: None,
        error_path: None,
        started_at: now,
        ended_at: Some(now),
        undone_at: None,
        rev,
    };
    db.swaps.push(swap.clone());
    {
        let idx = db.employees.iter().position(|x| x.id == id).unwrap();
        db.employees[idx].account_id = Some(to);
        db.employees[idx].updated_at = now;
        let rev = db.rev + 1;
        db.employees[idx].rev = rev;
    }
    emit(
        db,
        events,
        "employee.swap",
        serde_json::to_value(&swap).unwrap_or(json!({})),
    );
    let e2 = db.employees.iter().find(|x| x.id == id).unwrap().clone();
    emit_employee(db, events, paths, &e2);
    Ok(serde_json::to_value(&swap).unwrap_or(json!({})))
}

pub fn cmd_employee_retry_swap(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let swap_id = get_s(input, "swapId");
    let swap = db
        .swaps
        .iter()
        .find(|s| s.id == swap_id)
        .cloned()
        .ok_or_else(|| CmdError::not_found("Không còn lần đổi này"))?;
    if swap.state != "failed" {
        return Err(CmdError::validation("Chỉ thử lại được lần đổi đã lỗi"));
    }
    let idx = db.swaps.iter().position(|s| s.id == swap_id).unwrap();
    db.swaps[idx].state = "done".into();
    db.swaps[idx].step = 7;
    db.swaps[idx].error = None;
    db.swaps[idx].ended_at = Some(now_ms());
    let rev = db.rev + 1;
    db.swaps[idx].rev = rev;
    let s = db.swaps[idx].clone();
    // Attach destination account if free.
    if let Some(eidx) = db.employees.iter().position(|e| e.id == s.employee_id) {
        if !db.employees.iter().any(|x| {
            x.id != s.employee_id && x.account_id.as_deref() == Some(s.to_account_id.as_str())
        }) {
            db.employees[eidx].account_id = Some(s.to_account_id.clone());
            db.employees[eidx].updated_at = now_ms();
            let rev = db.rev + 1;
            db.employees[eidx].rev = rev;
            let e2 = db.employees[eidx].clone();
            // moved out of borrow
            let _ = e2;
        }
    }
    emit(
        db,
        events,
        "employee.swap",
        serde_json::to_value(&s).unwrap_or(json!({})),
    );
    if let Some(sidx) = db.employees.iter().position(|e| e.id == s.employee_id) {
        let ev = serde_json::to_value(&db.employees[sidx]).unwrap_or(json!({}));
        emit(db, events, "employee", ev);
    }
    Ok(serde_json::to_value(&s).unwrap_or(json!({})))
}

pub fn cmd_employee_undo_swap(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let swap_id = get_s(input, "swapId");
    let idx = db
        .swaps
        .iter()
        .position(|s| s.id == swap_id)
        .ok_or_else(|| CmdError::not_found("Không còn lần đổi này"))?;
    if db.swaps[idx].state != "done" {
        return Err(CmdError::validation("Chỉ hoàn tác được lần đổi đã xong"));
    }
    let s = db.swaps[idx].clone();
    {
        if let Some(eidx) = db.employees.iter().position(|e| e.id == s.employee_id) {
            db.employees[eidx].account_id = s.from_account_id.clone();
            db.employees[eidx].updated_at = now_ms();
            let rev = db.rev + 1;
            db.employees[eidx].rev = rev;
        }
    }
    db.swaps[idx].state = "undone".into();
    db.swaps[idx].undone_at = Some(now_ms());
    let rev = db.rev + 1;
    db.swaps[idx].rev = rev;
    let s2 = db.swaps[idx].clone();
    emit(
        db,
        events,
        "employee.swap",
        serde_json::to_value(&s2).unwrap_or(json!({})),
    );
    if let Some(eidx) = db.employees.iter().position(|e| e.id == s.employee_id) {
        let ev = serde_json::to_value(&db.employees[eidx]).unwrap_or(json!({}));
        emit(db, events, "employee", ev);
    }
    Ok(serde_json::to_value(&s2).unwrap_or(json!({})))
}

// ---------------------------------------------------------------- tasks

fn task_code(seq: i64) -> String {
    format!("V-{:04}", seq)
}

fn parse_task_code(raw: &str) -> Option<i64> {
    let t = raw.trim().to_lowercase();
    if let Some(rest) = t.strip_prefix("v-") {
        if rest.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty() {
            if let Ok(n) = rest.parse::<i64>() {
                if n >= 1 {
                    return Some(n);
                }
            }
        }
    } else if t.chars().all(|c| c.is_ascii_digit()) && !t.is_empty() {
        if let Ok(n) = t.parse::<i64>() {
            if n >= 1 {
                return Some(n);
            }
        }
    }
    None
}

fn auto_title(prompt: &str) -> String {
    let line = prompt
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let chars: Vec<char> = line.chars().collect();
    if chars.len() > 80 {
        let mut s: String = chars.into_iter().take(79).collect();
        s.push('…');
        s
    } else {
        line
    }
}

fn add_task_event(db: &mut Db, task_seq: i64, kind: &str, data: Value) -> TaskEventRec {
    db.next_task_event_id += 1;
    let ev = TaskEventRec {
        id: db.next_task_event_id,
        task_seq,
        at: now_ms(),
        kind: kind.to_string(),
        data,
    };
    db.task_events.push(ev.clone());
    ev
}

fn employee_system_prompt(paths: &AppPaths, emp: &EmployeeRec) -> String {
    let mut parts = vec![format!(
        "Tu es {}, un employé IA qui travaille dans Wroom. Ton identifiant public est @{}. Réponds toujours dans la langue de la demande, avec un résultat utile et concret.",
        emp.name, emp.handle
    )];
    if !emp.description.trim().is_empty() {
        parts.push(format!("Description : {}", emp.description));
    }
    for f in HOME_FILES {
        if let Ok(bytes) = read_employee_file(paths, &emp.id, f) {
            if let Some(txt) = profile_text(&bytes) {
                if !txt.trim().is_empty() {
                    parts.push(format!("--- {} ---\n{}", f, txt));
                }
            }
        }
    }
    for f in list_employee_files(paths, &emp.id) {
        if f.path.starts_with("memory/") || f.path.starts_with("workspace/custom-skills/") {
            if let Ok(bytes) = read_employee_file(paths, &emp.id, &f.path) {
                if let Some(txt) = profile_text(&bytes) {
                    if !txt.trim().is_empty() && txt.len() < 20000 {
                        parts.push(format!("--- {} ---\n{}", f.path, txt));
                    }
                }
            }
        }
    }
    parts.join("\n\n")
}

fn make_task_job(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    emp: Option<&EmployeeRec>,
    prompt: &str,
    conversation_id: &str,
    tag: &str,
) -> Job {
    db.next_job_seq += 1;
    let seq = db.next_job_seq;
    let mut j = Job::new(
        seq,
        "chat",
        "text",
        prompt,
        "auto",
        vec![],
        Some(format!("staff-turn:{}-{}", seq, tag)),
        None,
        None,
    );
    j.conversation_id = Some(conversation_id.to_string());
    if let Some(e) = emp {
        j.system_prompt = Some(employee_system_prompt(paths, e));
    }
    let rev = db.bump();
    j.rev = rev;
    db.jobs.push(j.clone());
    emit(
        db,
        events,
        "job",
        serde_json::to_value(&j).unwrap_or(json!({})),
    );
    j
}

pub fn cmd_task_assign(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let client_request_id = get_s(input, "clientRequestId");
    if !client_request_id.is_empty() {
        if let Some(code) = db.task_idem.get(&client_request_id) {
            if let Some(t) = db.tasks.iter().find(|t| &t.code == code) {
                return Ok(serde_json::to_value(t).unwrap_or(json!({})));
            }
        }
    }
    let employee_ref = get_s(input, "employee");
    let emp = db
        .employees
        .iter()
        .find(|e| {
            e.id == employee_ref
                || e.handle == employee_ref.to_lowercase()
                || norm_name(&e.name) == norm_name(&employee_ref)
        })
        .cloned()
        .ok_or_else(|| CmdError::not_found("Không tìm thấy nhân viên này"))?;
    let prompt = get_s(input, "prompt");
    if prompt.trim().is_empty() {
        return Err(CmdError::validation("Nhập việc cần giao"));
    }
    if prompt.chars().count() > 32000 {
        return Err(CmdError::validation("Việc dài quá 32.000 ký tự"));
    }
    let title = match get_opt_s(input, "title") {
        Some(t) => {
            let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
            if t.chars().count() > 120 {
                return Err(CmdError::validation("Tiêu đề tối đa 120 ký tự"));
            }
            if t.is_empty() {
                auto_title(&prompt)
            } else {
                t
            }
        }
        None => auto_title(&prompt),
    };
    db.next_task_seq += 1;
    let seq = db.next_task_seq;
    let code = task_code(seq);
    let now = now_ms();
    let conv_id = format!("mc_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let job = make_task_job(db, events, paths, Some(&emp), &prompt, &conv_id, "1");
    let rev = db.rev + 1;
    let task = Task {
        seq,
        code: code.clone(),
        employee_id: emp.id.clone(),
        employee_name: emp.name.clone(),
        employee_handle: emp.handle.clone(),
        title,
        prompt: prompt.clone(),
        state: "queued".into(),
        owner_id: None,
        owner_label: None,
        turn_count: 1,
        autonomous: get_b(input, "autonomous"),
        auto_reply_count: 0,
        account_id: None,
        conversation_id: Some(conv_id),
        job_id: Some(job.id.clone()),
        error: None,
        note: None,
        created_at: now,
        updated_at: now,
        started_at: None,
        ended_at: None,
        rev,
    };
    db.tasks.push(task.clone());
    let turn = TaskTurn {
        no: 1,
        origin: "user".into(),
        message: prompt,
        state: "queued".into(),
        job_id: Some(job.id.clone()),
        account_id: None,
        carried: false,
        error: None,
        created_at: now,
        started_at: None,
        ended_at: None,
    };
    db.task_turns.insert(code.clone(), vec![turn]);
    add_task_event(db, seq, "assigned", json!({"by": null}));
    if !client_request_id.is_empty() {
        db.task_idem.insert(client_request_id, code);
    }
    let task_json = serde_json::to_value(&task).unwrap_or(json!({}));
    emit(db, events, "task", task_json.clone());
    Ok(task_json)
}

pub fn cmd_task_list(db: &Db, input: &Value) -> Result<Value, CmdError> {
    if let Some(code_raw) = get_opt_s(input, "code") {
        let Some(seq) = parse_task_code(&code_raw) else {
            return Ok(json!({"items": [], "next": null}));
        };
        return match db.tasks.iter().find(|t| t.seq == seq) {
            Some(t) => Ok(json!({"items": [t], "next": null})),
            None => Ok(json!({"items": [], "next": null})),
        };
    }
    let employee = get_opt_s(input, "employee");
    let states = get_strs(input, "states");
    let before_seq = get_opt_s(input, "before").and_then(|c| parse_task_code(&c));
    let limit = input
        .get("limit")
        .and_then(|v| v.as_i64())
        .unwrap_or(50)
        .clamp(1, 200) as usize;
    let mut tasks: Vec<&Task> = db
        .tasks
        .iter()
        .filter(|t| {
            if let Some(e) = &employee {
                if &t.employee_id != e && t.employee_handle != e.to_lowercase() {
                    return false;
                }
            }
            if !states.is_empty() && !states.contains(&t.state) {
                return false;
            }
            if let Some(b) = before_seq {
                if t.seq >= b {
                    return false;
                }
            }
            true
        })
        .collect();
    tasks.sort_by(|a, b| b.seq.cmp(&a.seq));
    let more = tasks.len() > limit;
    let page: Vec<&Task> = tasks.into_iter().take(limit).collect();
    let next = if more {
        page.last().map(|t| t.code.clone())
    } else {
        None
    };
    Ok(json!({"items": page, "next": next}))
}

pub fn cmd_task_detail(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let code = get_s(input, "code").to_uppercase();
    let t = db
        .tasks
        .iter()
        .find(|t| t.code.to_uppercase() == code)
        .ok_or_else(|| CmdError::not_found("Không còn việc này"))?;
    let turns = db.task_turns.get(&t.code).cloned().unwrap_or_default();
    let turns_val: Vec<Value> = turns
        .iter()
        .map(|tr| {
            let job = tr
                .job_id
                .as_ref()
                .and_then(|jid| db.jobs.iter().find(|j| &j.id == jid));
            let answer = job.and_then(|j| {
                j.result_text
                    .as_ref()
                    .map(|txt| json!({"text": txt, "truncated": j.result_text_truncated}))
            });
            let job_state = job.map(|j| j.state.clone());
            let mut v = serde_json::to_value(tr).unwrap_or(json!({}));
            if let Some(o) = v.as_object_mut() {
                o.insert("answer".into(), answer.unwrap_or(Value::Null));
                o.insert("files".into(), json!([]));
                o.insert("jobState".into(), json!(job_state));
            }
            v
        })
        .collect();
    let events: Vec<&TaskEventRec> = db
        .task_events
        .iter()
        .filter(|e| e.task_seq == t.seq)
        .collect();
    Ok(json!({"task": t, "turns": turns_val, "events": events}))
}

fn push_task_turn_job(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    code: &str,
    message: String,
) -> Result<Task, CmdError> {
    let idx = db
        .tasks
        .iter()
        .position(|t| t.code.to_uppercase() == code)
        .ok_or_else(|| CmdError::not_found("Không còn việc này"))?;
    let emp = db
        .employees
        .iter()
        .find(|e| e.id == db.tasks[idx].employee_id)
        .cloned();
    let conv_id = match db.tasks[idx].conversation_id.clone() {
        Some(c) => c,
        None => {
            let c = format!("mc_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
            db.tasks[idx].conversation_id = Some(c.clone());
            c
        }
    };
    let seq = db.tasks[idx].seq;
    let tc = db.tasks[idx].code.clone();
    db.tasks[idx].turn_count += 1;
    let turn_no = db.tasks[idx].turn_count;
    let now = now_ms();
    let job = make_task_job(
        db,
        events,
        paths,
        emp.as_ref(),
        &message,
        &conv_id,
        &format!("{}", turn_no),
    );
    db.tasks[idx].state = "queued".into();
    db.tasks[idx].note = None;
    db.tasks[idx].error = None;
    db.tasks[idx].ended_at = None;
    db.tasks[idx].updated_at = now;
    db.tasks[idx].job_id = Some(job.id.clone());
    let rev = db.rev + 1;
    db.tasks[idx].rev = rev;
    let task = db.tasks[idx].clone();
    db.task_turns.entry(tc).or_default().push(TaskTurn {
        no: turn_no,
        origin: "user".into(),
        message,
        state: "queued".into(),
        job_id: Some(job.id.clone()),
        account_id: None,
        carried: false,
        error: None,
        created_at: now,
        started_at: None,
        ended_at: None,
    });
    let _ = seq;
    let task_json = serde_json::to_value(&task).unwrap_or(json!({}));
    emit(db, events, "task", task_json.clone());
    Ok(task)
}

pub fn cmd_task_reply(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let code = get_s(input, "code").to_uppercase();
    let message = get_s(input, "message");
    if message.trim().is_empty() {
        return Err(CmdError::validation("Nhập nội dung cần nhắn"));
    }
    let idx = db
        .tasks
        .iter()
        .position(|t| t.code.to_uppercase() == code)
        .ok_or_else(|| CmdError::not_found("Không còn việc này"))?;
    if db.tasks[idx].state != "done" {
        return Err(CmdError::validation("Việc này chưa xong"));
    }
    let seq = db.tasks[idx].seq;
    let tc = db.tasks[idx].code.clone();
    let task = push_task_turn_job(db, events, paths, &tc, message)?;
    add_task_event(db, seq, "replied", json!({"by": null}));
    Ok(serde_json::to_value(&task).unwrap_or(json!({})))
}

pub fn cmd_task_rerun(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    paths: &AppPaths,
    input: &Value,
) -> Result<Value, CmdError> {
    let code = get_s(input, "code").to_uppercase();
    let idx = db
        .tasks
        .iter()
        .position(|t| t.code.to_uppercase() == code)
        .ok_or_else(|| CmdError::not_found("Không còn việc này"))?;
    if !matches!(db.tasks[idx].state.as_str(), "failed" | "cancelled") {
        return Err(CmdError::validation(
            "Chỉ chạy lại được việc đã lỗi hoặc đã huỷ",
        ));
    }
    let seq = db.tasks[idx].seq;
    let tc = db.tasks[idx].code.clone();
    let last_msg = db
        .task_turns
        .get(&tc)
        .and_then(|t| t.last())
        .map(|t| t.message.clone())
        .unwrap_or_else(|| db.tasks[idx].prompt.clone());
    let task = push_task_turn_job(db, events, paths, &tc, last_msg)?;
    add_task_event(db, seq, "rerun", json!({"by": null}));
    Ok(serde_json::to_value(&task).unwrap_or(json!({})))
}

pub fn cmd_task_cancel(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let code = get_s(input, "code").to_uppercase();
    let idx = db
        .tasks
        .iter()
        .position(|t| t.code.to_uppercase() == code)
        .ok_or_else(|| CmdError::not_found("Không còn việc này"))?;
    let state = db.tasks[idx].state.clone();
    if !matches!(state.as_str(), "queued" | "running" | "waiting_account") {
        return Err(CmdError::validation("Việc này đã kết thúc"));
    }
    let now = now_ms();
    let seq = db.tasks[idx].seq;
    let tc = db.tasks[idx].code.clone();
    db.tasks[idx].state = "cancelled".into();
    db.tasks[idx].ended_at = Some(now);
    db.tasks[idx].updated_at = now;
    db.tasks[idx].note = None;
    let rev = db.rev + 1;
    db.tasks[idx].rev = rev;
    let task = db.tasks[idx].clone();
    if let Some(turns) = db.task_turns.get_mut(&tc) {
        for t in turns.iter_mut() {
            if matches!(t.state.as_str(), "queued" | "running") {
                t.state = "cancelled".into();
                t.ended_at = Some(now);
            }
        }
    }
    add_task_event(db, seq, "cancelled", json!({}));
    emit(
        db,
        events,
        "task",
        serde_json::to_value(&task).unwrap_or(json!({})),
    );
    Ok(serde_json::to_value(&task).unwrap_or(json!({})))
}

pub fn cmd_task_remove(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let code = get_s(input, "code").to_uppercase();
    let idx = db
        .tasks
        .iter()
        .position(|t| t.code.to_uppercase() == code)
        .ok_or_else(|| CmdError::not_found("Không còn việc này"))?;
    let state = db.tasks[idx].state.clone();
    if matches!(state.as_str(), "queued" | "running" | "waiting_account") {
        return Err(CmdError::validation("Huỷ việc trước khi xoá"));
    }
    let seq = db.tasks[idx].seq;
    let code = db.tasks[idx].code.clone();
    db.tasks.remove(idx);
    db.task_turns.remove(&code);
    db.task_events.retain(|e| e.task_seq != seq);
    emit(
        db,
        events,
        "task.deleted",
        json!({"seq": seq, "code": code}),
    );
    Ok(Value::Null)
}

#[allow(dead_code)]
pub fn _unused(_p: &Path) {}
