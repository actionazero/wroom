//! Santé & performance (0.47): health score, storage breakdown, safe cache cleanup,
//! database maintenance, local benchmark and in-process command timing metrics.
use crate::agent_db::AgentStore;
use crate::models::now_ms;
use crate::store::AppState;
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Copy)]
struct CmdStat {
    count: u64,
    total_us: u64,
    max_us: u64,
    last_us: u64,
}

fn cmd_stats() -> &'static Mutex<HashMap<String, CmdStat>> {
    static STATS: OnceLock<Mutex<HashMap<String, CmdStat>>> = OnceLock::new();
    STATS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Records one IPC command execution (called by the dispatcher wrapper).
pub fn record_command(command: &str, duration: Duration) {
    let us = duration.as_micros().min(u64::MAX as u128) as u64;
    let mut map = cmd_stats().lock().unwrap_or_else(|e| e.into_inner());
    let entry = map.entry(command.to_string()).or_insert(CmdStat {
        count: 0,
        total_us: 0,
        max_us: 0,
        last_us: 0,
    });
    entry.count += 1;
    entry.total_us = entry.total_us.saturating_add(us);
    entry.max_us = entry.max_us.max(us);
    entry.last_us = us;
}

/// Slowest commands by cumulative time (bounded to 25 rows, no arguments or secrets).
pub fn command_stats() -> Value {
    let map = cmd_stats().lock().unwrap_or_else(|e| e.into_inner());
    let mut items: Vec<Value> = map
        .iter()
        .map(|(name, s)| {
            json!({
                "command": name,
                "count": s.count,
                "totalMs": round2(s.total_us as f64 / 1000.0),
                "avgMs": round2(s.total_us as f64 / 1000.0 / s.count.max(1) as f64),
                "maxMs": round2(s.max_us as f64 / 1000.0),
                "lastMs": round2(s.last_us as f64 / 1000.0),
            })
        })
        .collect();
    items.sort_by(|a, b| {
        b["totalMs"]
            .as_f64()
            .unwrap_or(0.0)
            .partial_cmp(&a["totalMs"].as_f64().unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    items.truncate(25);
    Value::Array(items)
}

fn read_status_field(status: &str, key: &str) -> Option<u64> {
    status.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if k.trim() != key {
            return None;
        }
        v.trim().split_whitespace().next()?.parse::<u64>().ok()
    })
}

fn read_cpu_ticks() -> Option<u64> {
    let stat = fs::read_to_string("/proc/self/stat").ok()?;
    let after = stat.rsplit_once(')')?.1;
    let fields: Vec<&str> = after.split_whitespace().collect();
    // After the comm field: fields[0] = state (field 3), utime = field 14 (index 11), stime = field 15 (index 12).
    let utime: u64 = fields.get(11)?.parse().ok()?;
    let stime: u64 = fields.get(12)?.parse().ok()?;
    Some(utime + stime)
}

/// Best-effort process metrics from /proc (zeroed on unsupported systems).
pub fn process_metrics() -> Value {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let rss = read_status_field(&status, "VmRSS").unwrap_or(0) * 1024;
    let peak = read_status_field(&status, "VmHWM").unwrap_or(0) * 1024;
    let threads = read_status_field(&status, "Threads").unwrap_or(0);
    let open_fds = fs::read_dir("/proc/self/fd")
        .map(|rd| rd.count() as u64)
        .unwrap_or(0);
    let load_avg: Vec<f64> = fs::read_to_string("/proc/loadavg")
        .ok()
        .map(|s| {
            s.split_whitespace()
                .take(3)
                .filter_map(|x| x.parse::<f64>().ok())
                .collect()
        })
        .unwrap_or_default();
    static CPU: OnceLock<Mutex<Option<(Instant, u64)>>> = OnceLock::new();
    let mut cpu_percent = 0.0;
    if let Some(ticks) = read_cpu_ticks() {
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
        let mut guard = CPU
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some((at, prev)) = *guard {
            let elapsed = at.elapsed().as_secs_f64();
            if elapsed > 0.05 {
                let delta = ticks.saturating_sub(prev) as f64;
                cpu_percent = (delta / hz / elapsed * 100.0).clamp(0.0, 6400.0);
            }
        }
        *guard = Some((Instant::now(), ticks));
    }
    json!({
        "rssBytes": rss,
        "peakRssBytes": peak,
        "threads": threads,
        "openFds": open_fds,
        "cpuPercent": round2(cpu_percent),
        "loadAvg": load_avg,
    })
}

/// Runtime & performance snapshot for the Diagnostics screen and /v1/health.
pub fn runtime_metrics(state: &AppState) -> Value {
    json!({
        "pid": std::process::id(),
        "uptimeSecs": state.started.elapsed().as_secs(),
        "startupMs": state.startup_ms.load(Ordering::Relaxed),
        "uiReadyMs": state.ui_ready_ms.load(Ordering::Relaxed),
        "uiScriptMs": state.ui_script_ms.load(Ordering::Relaxed),
        "uiSnapshotMs": state.ui_snapshot_ms.load(Ordering::Relaxed),
        "process": process_metrics(),
        "dbPool": crate::agent_db::connection_pool_stats(),
        "slowCommands": command_stats(),
    })
}

/// Recursively counts regular files and their bytes below a path.
pub fn dir_stats(path: &Path) -> (u64, u64) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return (0, 0);
    };
    if meta.is_file() {
        return (1, meta.len());
    }
    if !meta.is_dir() {
        return (0, 0);
    }
    let mut files = 0;
    let mut bytes = 0;
    if let Ok(rd) = fs::read_dir(path) {
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(m) = entry.metadata() else {
                continue;
            };
            if m.is_dir() {
                let (f, b) = dir_stats(&p);
                files += f;
                bytes += b;
            } else if m.is_file() {
                files += 1;
                bytes += m.len();
            }
        }
    }
    (files, bytes)
}

fn group_stats(paths: &[PathBuf]) -> (u64, u64) {
    paths.iter().fold((0, 0), |acc, p| {
        let (f, b) = dir_stats(p);
        (acc.0 + f, acc.1 + b)
    })
}

/// Disk usage breakdown of the Wroom data directory (databases, backups, models, browser profile, caches, logs, other).
pub fn storage_breakdown(data_dir: &Path) -> Value {
    let (total_files, total_bytes) = dir_stats(data_dir);
    let databases = group_stats(&[
        data_dir.join("agent.db"),
        data_dir.join("agent.db-wal"),
        data_dir.join("agent.db-shm"),
        data_dir.join("workspace.db"),
        data_dir.join("workspace.db-wal"),
        data_dir.join("workspace.db-shm"),
    ]);
    let backups = dir_stats(&data_dir.join("backups"));
    let models = dir_stats(&data_dir.join("models"));
    let browser = group_stats(&[
        data_dir.join("browser-profile"),
        data_dir.join("browser-profile.enc"),
    ]);
    let caches = group_stats(&[
        data_dir.join("thumbs"),
        data_dir.join("publish-cache"),
        data_dir.join("tmp"),
    ]);
    let logs = dir_stats(&data_dir.join("logs"));
    let known_files = databases.0 + backups.0 + models.0 + browser.0 + caches.0 + logs.0;
    let known_bytes = databases.1 + backups.1 + models.1 + browser.1 + caches.1 + logs.1;
    let other_files = total_files.saturating_sub(known_files);
    let other_bytes = total_bytes.saturating_sub(known_bytes);
    json!({
        "totalBytes": total_bytes,
        "totalFiles": total_files,
        "cacheBytes": caches.1,
        "items": [
            {"key": "databases", "files": databases.0, "bytes": databases.1},
            {"key": "backups", "files": backups.0, "bytes": backups.1},
            {"key": "models", "files": models.0, "bytes": models.1},
            {"key": "browserProfile", "files": browser.0, "bytes": browser.1},
            {"key": "caches", "files": caches.0, "bytes": caches.1},
            {"key": "logs", "files": logs.0, "bytes": logs.1},
            {"key": "other", "files": other_files, "bytes": other_bytes},
        ],
    })
}

fn collect_old_files(
    dir: &Path,
    min_age: Duration,
    now: SystemTime,
    out: &mut Vec<(PathBuf, u64)>,
) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(m) = entry.metadata() else {
            continue;
        };
        if m.is_dir() {
            collect_old_files(&p, min_age, now, out);
        } else if m.is_file() {
            let old_enough = if min_age.is_zero() {
                true
            } else {
                m.modified()
                    .ok()
                    .and_then(|t| now.duration_since(t).ok())
                    .map(|age| age >= min_age)
                    .unwrap_or(false)
            };
            if old_enough {
                out.push((p, m.len()));
            }
        }
    }
}

/// Lists (dry run) or removes safe regenerable caches and old temporary files.
/// Never touches databases, backups, the workspace, downloaded files or models.
pub fn cleanup_caches(data_dir: &Path, dry_run: bool) -> Value {
    let specs: [(&str, &str, u64); 5] = [
        ("thumbs", "thumbs", 0),
        ("tmp", "tmp", 24 * 3600),
        ("publishCache", "publish-cache", 24 * 3600),
        ("logs", "logs", 7 * 86400),
        ("screenshots", "screenshots", 30 * 86400),
    ];
    let now = SystemTime::now();
    let mut categories = Vec::new();
    let mut total_files = 0u64;
    let mut total_bytes = 0u64;
    for (key, sub, min_age_secs) in specs {
        let dir = data_dir.join(sub);
        let mut files = Vec::new();
        collect_old_files(&dir, Duration::from_secs(min_age_secs), now, &mut files);
        let mut removed_files = 0u64;
        let mut removed_bytes = 0u64;
        for (path, size) in files {
            if dry_run {
                removed_files += 1;
                removed_bytes += size;
            } else if fs::remove_file(&path).is_ok() {
                removed_files += 1;
                removed_bytes += size;
            }
        }
        total_files += removed_files;
        total_bytes += removed_bytes;
        categories.push(json!({"key": key, "files": removed_files, "bytes": removed_bytes}));
    }
    json!({
        "dryRun": dry_run,
        "files": total_files,
        "bytes": total_bytes,
        "categories": categories,
        "scannedAt": now_ms(),
    })
}

fn parse_history(store: &AgentStore) -> Vec<Value> {
    store
        .kv_get("maintenanceHistory")
        .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
        .unwrap_or_default()
}

pub fn append_history(store: &AgentStore, entry: Value) {
    let mut items = parse_history(store);
    items.push(entry);
    if items.len() > 20 {
        let start = items.len() - 20;
        items.drain(0..start);
    }
    let _ = store.kv_set("maintenanceHistory", &json!(items).to_string());
}

/// Records a completed cache cleanup and appends it to the maintenance history.
pub fn note_cleanup(store: &AgentStore, files: u64, bytes: u64) -> Value {
    let now = now_ms();
    let _ = store.kv_set("lastCleanupAt", &now.to_string());
    let _ = store.kv_set("lastCleanupBytes", &bytes.to_string());
    let _ = store.kv_set("lastCleanupFiles", &files.to_string());
    append_history(
        store,
        json!({"action": "cleanup", "at": now, "files": files, "bytes": bytes}),
    );
    json!(now)
}

fn check(id: &str, status: &str, critical: bool, extra: Value) -> Value {
    let mut v = json!({"id": id, "status": status, "critical": critical});
    if let (Some(dst), Some(src)) = (v.as_object_mut(), extra.as_object()) {
        for (k, val) in src {
            dst.insert(k.clone(), val.clone());
        }
    }
    v
}

fn db_file_bytes(data_dir: &Path) -> u64 {
    ["agent.db", "agent.db-wal", "agent.db-shm"]
        .iter()
        .map(|name| {
            fs::metadata(data_dir.join(name))
                .map(|m| m.len())
                .unwrap_or(0)
        })
        .sum()
}

/// Builds the global health report: score, checks, storage, runtime and maintenance history.
/// `audit_integrity` is passed in so callers do not verify the HMAC chain twice.
pub fn health_report(
    store: &AgentStore,
    data_dir: &Path,
    audit_integrity: &Value,
    worker_ok: bool,
    providers: usize,
    runtime: Value,
) -> Value {
    let now = now_ms();
    let db = store.health_stats();
    let storage = storage_breakdown(data_dir);
    let ws = crate::workspace::status(data_dir);
    let backups = crate::agent::list_backups(data_dir);
    let backups_count = backups.len();
    let latest_backup = backups.first().cloned().unwrap_or(Value::Null);
    let latest_modified = latest_backup["modifiedAt"].as_i64().unwrap_or(0);
    let latest_age_hours = if latest_modified > 0 {
        ((now - latest_modified).max(0) as f64 / 3_600_000.0).round()
    } else {
        -1.0
    };
    let disk_free = crate::agent::disk_free_bytes(data_dir);
    let last_optimize_at = store
        .kv_get("lastOptimizeAt")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    let last_vacuum_at = store
        .kv_get("lastVacuumAt")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    let last_cleanup_at = store
        .kv_get("lastCleanupAt")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    let last_cleanup_bytes = store
        .kv_get("lastCleanupBytes")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let last_cleanup_files = store
        .kv_get("lastCleanupFiles")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let last_benchmark = store
        .kv_get("lastBenchmark")
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or(Value::Null);

    let mut checks: Vec<Value> = Vec::new();
    let db_ok = db["ok"].as_bool().unwrap_or(false);
    checks.push(check(
        "database",
        if db_ok { "ok" } else { "critical" },
        true,
        json!({
            "bytes": db_file_bytes(data_dir),
            "quickCheck": db["quickCheck"],
            "freeRatio": db["freeRatio"].as_f64().unwrap_or(0.0),
            "tables": db["tables"],
        }),
    ));
    let audit_ok = audit_integrity["ok"].as_bool().unwrap_or(false);
    checks.push(check(
        "audit",
        if audit_ok { "ok" } else { "critical" },
        true,
        json!({"checked": audit_integrity["checked"]}),
    ));
    let backup_status = if backups_count == 0 || latest_age_hours > 7.0 * 24.0 {
        "warn"
    } else {
        "ok"
    };
    checks.push(check(
        "backups",
        backup_status,
        false,
        json!({
            "count": backups_count,
            "latestAgeHours": if latest_age_hours < 0.0 { Value::Null } else { json!(latest_age_hours) },
        }),
    ));
    let disk_status = match disk_free {
        None => "warn",
        Some(free) if free < 500 * 1024 * 1024 => "critical",
        Some(free) if free < 2 * 1024 * 1024 * 1024 => "warn",
        Some(_) => "ok",
    };
    checks.push(check(
        "disk",
        disk_status,
        true,
        json!({"freeBytes": disk_free}),
    ));
    let ws_files = ws["files"].as_u64().unwrap_or(0);
    let ws_bytes = ws["bytes"].as_u64().unwrap_or(0);
    let ws_skipped = ws["skipped"].as_u64().unwrap_or(0);
    let ws_conflicts = ws["conflicts"].as_u64().unwrap_or(0);
    let ws_encrypted = ws["encrypted"].as_bool().unwrap_or(false);
    let ws_status = if !ws_encrypted || ws_skipped > 0 || ws_conflicts > 0 {
        "warn"
    } else {
        "ok"
    };
    checks.push(check(
        "workspace",
        ws_status,
        false,
        json!({
            "files": ws_files,
            "bytes": ws_bytes,
            "skipped": ws_skipped,
            "conflicts": ws_conflicts,
            "encrypted": ws_encrypted,
        }),
    ));
    checks.push(check(
        "worker",
        if worker_ok { "ok" } else { "warn" },
        false,
        json!({"running": worker_ok}),
    ));
    let connections_vault = crate::connections_vault::status();
    let cv_backend = connections_vault["backend"].as_str().unwrap_or("os");
    let cv_available = connections_vault["available"].as_bool().unwrap_or(true);
    let cv_status = if !cv_available || cv_backend == "file" {
        "warn"
    } else {
        "ok"
    };
    checks.push(check(
        "connectionsVault",
        cv_status,
        false,
        json!({
            "available": cv_available,
            "mode": connections_vault["mode"],
            "locked": connections_vault["locked"],
            "backend": cv_backend,
            "entries": connections_vault["entries"],
        }),
    ));
    let free_ratio = db["freeRatio"].as_f64().unwrap_or(0.0);
    let optimize_stale = last_optimize_at == 0 || now - last_optimize_at > 30 * 86_400_000;
    let maintenance_status = if optimize_stale || free_ratio > 0.25 {
        "warn"
    } else {
        "ok"
    };
    checks.push(check(
        "maintenance",
        maintenance_status,
        false,
        json!({
            "lastOptimizeAt": last_optimize_at,
            "lastVacuumAt": last_vacuum_at,
            "lastCleanupAt": last_cleanup_at,
            "freeRatio": free_ratio,
        }),
    ));
    let rss = runtime["process"]["rssBytes"].as_u64().unwrap_or(0);
    let memory_status = if rss > 2 * 1024 * 1024 * 1024 {
        "warn"
    } else {
        "ok"
    };
    checks.push(check(
        "memory",
        memory_status,
        false,
        json!({"rssBytes": rss}),
    ));
    checks.push(check(
        "providers",
        if providers == 0 { "warn" } else { "ok" },
        false,
        json!({"providers": providers}),
    ));

    let mut score: i32 = 100;
    for c in &checks {
        let critical = c["critical"].as_bool().unwrap_or(false);
        match c["status"].as_str() {
            Some("critical") => score -= if critical { 40 } else { 25 },
            Some("warn") => score -= if critical { 15 } else { 8 },
            _ => {}
        }
    }
    let score = score.clamp(0, 100);
    let has_critical = checks.iter().any(|c| c["status"] == "critical");
    let has_warn = checks.iter().any(|c| c["status"] == "warn");
    let status = if has_critical {
        "critical"
    } else if has_warn {
        "attention"
    } else {
        "ok"
    };

    json!({
        "generatedAt": now,
        "score": score,
        "status": status,
        "checks": checks,
        "storage": storage,
        "runtime": runtime,
        "database": db,
        "backups": {"count": backups_count, "latest": latest_backup, "latestAgeHours": if latest_age_hours < 0.0 { Value::Null } else { json!(latest_age_hours) }},
        "maintenance": {
            "lastOptimizeAt": last_optimize_at,
            "lastVacuumAt": last_vacuum_at,
            "lastCleanupAt": last_cleanup_at,
            "lastCleanupBytes": last_cleanup_bytes,
            "lastCleanupFiles": last_cleanup_files,
            "lastBenchmark": last_benchmark,
            "history": parse_history(store),
        }
    })
}

/// Optimises the encrypted SQLite database (ANALYZE + PRAGMA optimize, optional VACUUM) and records it.
pub fn optimize_database(
    store: &AgentStore,
    data_dir: &Path,
    vacuum: bool,
) -> Result<Value, String> {
    let before = db_file_bytes(data_dir);
    let started = Instant::now();
    let res = store.optimize(vacuum)?;
    let elapsed = started.elapsed();
    let after = db_file_bytes(data_dir);
    let saved = before.saturating_sub(after);
    let now = now_ms();
    let _ = store.kv_set("lastOptimizeAt", &now.to_string());
    if vacuum {
        let _ = store.kv_set("lastVacuumAt", &now.to_string());
    }
    append_history(
        store,
        json!({
            "action": if vacuum { "vacuum" } else { "optimize" },
            "at": now,
            "durationMs": elapsed.as_millis() as u64,
            "savedBytes": saved,
        }),
    );
    let last_vacuum = if vacuum {
        now
    } else {
        store
            .kv_get("lastVacuumAt")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0)
    };
    Ok(json!({
        "vacuum": vacuum,
        "beforeBytes": before,
        "afterBytes": after,
        "savedBytes": saved,
        "durationMs": elapsed.as_millis() as u64,
        "quickCheck": res["quickCheck"],
        "ok": res["ok"],
        "freelistBefore": res["freelistBefore"],
        "freelistAfter": res["freelistAfter"],
        "freeRatioBefore": res["freeRatioBefore"],
        "freeRatioAfter": res["freeRatioAfter"],
        "lastOptimizeAt": now,
        "lastVacuumAt": last_vacuum,
    }))
}

/// Local micro-benchmark: DB read/write latency, audit chain verification and workspace status.
pub fn benchmark(store: &AgentStore, data_dir: &Path) -> Result<Value, String> {
    let conn = store.conn()?;
    let started = Instant::now();
    let read_iterations = 30u32;
    let t = Instant::now();
    for _ in 0..read_iterations {
        let _: i64 = conn
            .query_row("SELECT count(*) FROM audit", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
    }
    let db_read_ms = t.elapsed().as_secs_f64() * 1000.0 / read_iterations as f64;

    let write_iterations = 20u32;
    let t = Instant::now();
    for i in 0..write_iterations {
        conn.execute_batch("BEGIN IMMEDIATE")
            .map_err(|e| e.to_string())?;
        let step = (|| -> Result<(), String> {
            conn.execute(
                "INSERT INTO kv(key,value) VALUES('__wroom_bench', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![i.to_string()],
            )
            .map_err(|e| e.to_string())?;
            conn.execute("DELETE FROM kv WHERE key='__wroom_bench'", [])
                .map_err(|e| e.to_string())?;
            Ok(())
        })();
        let _ = conn.execute_batch("ROLLBACK");
        step?;
    }
    let db_write_ms = t.elapsed().as_secs_f64() * 1000.0 / write_iterations as f64;

    let t = Instant::now();
    let audit = store.audit_verify()?;
    let audit_verify_ms = t.elapsed().as_secs_f64() * 1000.0;

    let t = Instant::now();
    let _ = crate::workspace::status(data_dir);
    let workspace_status_ms = t.elapsed().as_secs_f64() * 1000.0;

    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
    let level = if db_read_ms > 50.0 || db_write_ms > 150.0 || audit_verify_ms > 1500.0 {
        "attention"
    } else {
        "ok"
    };
    let result = json!({
        "timestamp": now_ms(),
        "dbReadMs": round2(db_read_ms),
        "dbWriteMs": round2(db_write_ms),
        "auditVerifyMs": round2(audit_verify_ms),
        "workspaceStatusMs": round2(workspace_status_ms),
        "totalMs": round2(total_ms),
        "auditEntries": audit["checked"],
        "level": level,
    });
    let _ = store.kv_set("lastBenchmark", &result.to_string());
    append_history(
        store,
        json!({
            "action": "benchmark",
            "at": result["timestamp"],
            "durationMs": result["totalMs"],
            "level": level,
        }),
    );
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir(tag: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "wroom-health-{tag}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = fs::create_dir_all(&base);
        base
    }

    #[test]
    fn command_timings_are_recorded_and_sorted() {
        record_command("__test_slow", Duration::from_millis(40));
        record_command("__test_slow", Duration::from_millis(60));
        record_command("__test_fast", Duration::from_millis(1));
        let stats = command_stats();
        let arr = stats.as_array().unwrap();
        let slow = arr.iter().find(|i| i["command"] == "__test_slow").unwrap();
        assert_eq!(slow["count"], 2);
        assert_eq!(slow["maxMs"], 60.0);
        assert_eq!(slow["avgMs"], 50.0);
    }

    #[test]
    fn storage_and_cleanup_are_bounded_to_safe_caches() {
        let base = tmp_dir("cleanup");
        fs::create_dir_all(base.join("thumbs")).unwrap();
        fs::create_dir_all(base.join("tmp")).unwrap();
        fs::create_dir_all(base.join("backups")).unwrap();
        fs::write(base.join("thumbs/a.webp"), vec![0u8; 2048]).unwrap();
        fs::write(base.join("tmp/fresh.bin"), vec![0u8; 1024]).unwrap();
        fs::write(base.join("backups/keep.zip"), vec![0u8; 4096]).unwrap();
        let storage = storage_breakdown(&base);
        assert!(storage["totalBytes"].as_u64().unwrap() >= 7168);
        let cache_item = storage["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["key"] == "caches")
            .unwrap();
        assert_eq!(cache_item["bytes"], 3072);
        let dry = cleanup_caches(&base, true);
        assert_eq!(dry["dryRun"], true);
        assert_eq!(dry["files"], 1);
        assert_eq!(dry["bytes"], 2048);
        assert!(base.join("thumbs/a.webp").exists());
        let applied = cleanup_caches(&base, false);
        assert_eq!(applied["files"], 1);
        assert!(!base.join("thumbs/a.webp").exists());
        assert!(base.join("tmp/fresh.bin").exists());
        assert!(base.join("backups/keep.zip").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn health_report_scores_and_flags_issues() {
        let base = tmp_dir("report");
        let store = AgentStore::new(&base);
        store.init().unwrap();
        store.audit_add(None, None, "test", None, None, None, "ok", Some("ok"), None);
        let audit = store.audit_verify().unwrap();
        let runtime = json!({"process": process_metrics(), "startupMs": 12});
        let report = health_report(&store, &base, &audit, true, 1, runtime);
        assert!(report["score"].as_i64().unwrap() <= 100);
        assert!(report["checks"].as_array().unwrap().len() >= 8);
        assert_eq!(report["checks"][0]["id"], "database");
        assert_eq!(report["checks"][0]["status"], "ok");
        assert_eq!(report["database"]["ok"], true);
        // No backup yet -> warning, overall attention.
        assert_eq!(report["status"], "attention");
        // Broken audit chain -> critical check.
        let broken = json!({"ok": false, "checked": 1});
        let report2 = health_report(
            &store,
            &base,
            &broken,
            false,
            0,
            json!({"process": process_metrics()}),
        );
        assert_eq!(report2["status"], "critical");
        let audit_check = report2["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == "audit")
            .unwrap();
        assert_eq!(audit_check["status"], "critical");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn optimize_and_benchmark_work_on_encrypted_db() {
        let base = tmp_dir("maint");
        let store = AgentStore::new(&base);
        store.init().unwrap();
        for i in 0..10 {
            store.session_create(&format!("S{i}"), None).unwrap();
        }
        let opt = optimize_database(&store, &base, false).unwrap();
        assert_eq!(opt["vacuum"], false);
        assert_eq!(opt["ok"], true);
        assert!(opt["lastOptimizeAt"].as_i64().unwrap() > 0);
        let vac = optimize_database(&store, &base, true).unwrap();
        assert_eq!(vac["vacuum"], true);
        assert_eq!(vac["ok"], true);
        let bench = benchmark(&store, &base).unwrap();
        assert!(bench["dbReadMs"].as_f64().unwrap() >= 0.0);
        assert!(bench["dbWriteMs"].as_f64().unwrap() >= 0.0);
        assert_eq!(bench["level"], "ok");
        assert!(store.kv_get("lastBenchmark").is_some());
        let report = health_report(
            &store,
            &base,
            &json!({"ok": true, "checked": 0}),
            true,
            2,
            json!({}),
        );
        let maint = report["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == "maintenance")
            .unwrap();
        assert_eq!(maint["status"], "ok");
        let _ = fs::remove_dir_all(&base);
    }
}
