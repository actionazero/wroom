//! Continuous transparent workspace encryption.
//!
//! Files live encrypted at rest in an SQLCipher database (`workspace.db`, key in OS keyring).
//! While Wroom runs, the workspace is exposed as a normal directory on a memory-backed tmpfs
//! path (`$XDG_RUNTIME_DIR` or `/dev/shm`), so every existing tool (bubblewrap shell, Python,
//! connectors, OCR, ffmpeg…) keeps working unchanged. Changes are flushed into the encrypted
//! database differentially (only modified files), with per-file version history and conflict
//! preservation. A restart materializes the workspace from `workspace.db` again.
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const DEFAULT_MAX_FILE_MB: i64 = 64;
pub const DEFAULT_MAX_TOTAL_MB: i64 = 512;
const HISTORY_LIMIT: i64 = 20;
const CONFLICT_THRESHOLD_MS: i64 = 5_000;

fn workspace_key_cache() -> &'static std::sync::Mutex<Option<String>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

pub(crate) fn set_cached_workspace_key(key: &str) {
    if let Ok(mut guard) = workspace_key_cache().lock() {
        *guard = Some(key.trim().to_string());
    }
}

pub(crate) fn current_workspace_key() -> Result<String, String> {
    workspace_key_hex(false)
}

fn workspace_key_hex(allow_create: bool) -> Result<String, String> {
    if cfg!(test) {
        return Ok("ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100".to_string());
    }
    if let Ok(guard) = workspace_key_cache().lock() {
        if let Some(k) = guard.as_ref() {
            return Ok(k.clone());
        }
    }
    let found = crate::secrets::get_secret_checked("workspaceDbKey");
    let key = crate::secrets::resolve_key_material(
        found,
        allow_create,
        || hex::encode(rand::random::<[u8; 32]>()),
        |k| crate::secrets::set_secret("workspaceDbKey", k),
    )?;
    set_cached_workspace_key(&key);
    Ok(key)
}

fn store_path(data_dir: &Path) -> PathBuf {
    data_dir.join("workspace.db")
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Effective workspace quotas (max single file, max total stored) from the agent settings.
pub fn limits(data_dir: &Path) -> (u64, u64) {
    let (mut file_mb, mut total_mb) = (DEFAULT_MAX_FILE_MB, DEFAULT_MAX_TOTAL_MB);
    if data_dir.join("agent.db").exists() {
        let store = crate::agent_db::AgentStore::new(data_dir);
        if let Some(v) = store
            .kv_get("workspaceMaxFileMb")
            .and_then(|s| s.parse::<i64>().ok())
        {
            file_mb = v.clamp(1, 4096);
        }
        if let Some(v) = store
            .kv_get("workspaceMaxTotalMb")
            .and_then(|s| s.parse::<i64>().ok())
        {
            total_mb = v.clamp(1, 65536);
        }
    }
    (file_mb as u64 * 1024 * 1024, total_mb as u64 * 1024 * 1024)
}

pub fn max_file_bytes(data_dir: &Path) -> u64 {
    limits(data_dir).0
}

fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS files(path TEXT PRIMARY KEY, data BLOB NOT NULL, updated_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS file_hashes(path TEXT PRIMARY KEY, sha256 TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS file_history(
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           path TEXT NOT NULL,
           data BLOB NOT NULL,
           sha256 TEXT NOT NULL,
           created_at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_file_history_path ON file_history(path, id DESC);",
    )
    .map_err(|e| format!("Schéma workspace : {e}"))?;
    // Backfill hashes for databases created before differential sync existed.
    let missing: i64 = conn
        .query_row(
            "SELECT count(*) FROM files f LEFT JOIN file_hashes h ON h.path=f.path WHERE h.path IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if missing > 0 {
        let rows: Vec<(String, Vec<u8>)> = {
            let mut stmt = conn
                .prepare("SELECT f.path, f.data FROM files f LEFT JOIN file_hashes h ON h.path=f.path WHERE h.path IS NULL")
                .map_err(|e| e.to_string())?;
            let mapped = stmt
                .query_map([], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
                })
                .map_err(|e| e.to_string())?;
            mapped.filter_map(|x| x.ok()).collect()
        };
        for (path, data) in rows {
            let _ = conn.execute(
                "INSERT INTO file_hashes(path,sha256) VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET sha256=excluded.sha256",
                params![path, sha256_hex(&data)],
            );
        }
    }
    Ok(())
}

fn open_store(data_dir: &Path) -> Result<Connection, String> {
    if let Some(parent) = data_dir.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::create_dir_all(data_dir);
    let path = store_path(data_dir);
    let conn = Connection::open(&path).map_err(|e| format!("Workspace DB : {e}"))?;
    let allow_create = std::fs::metadata(&path)
        .map(|m| m.len() == 0)
        .unwrap_or(true);
    let key = workspace_key_hex(allow_create)?;
    conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", key))
        .map_err(|e| format!("Clé workspace : {e}"))?;
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=10000;")
        .map_err(|e| format!("Workspace DB : {e}"))?;
    init_schema(&conn)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(conn)
}

fn path_hash(data_dir: &Path) -> String {
    let digest = Sha256::digest(data_dir.to_string_lossy().as_bytes());
    hex::encode(&digest[..8])
}

/// Memory-backed working directory (tmpfs) for the plaintext runtime view.
pub fn runtime_dir(data_dir: &Path) -> PathBuf {
    if cfg!(test) {
        return data_dir.join(".workspace-runtime");
    }
    let name = format!("wroom-ws-{}", path_hash(data_dir));
    if let Ok(xdg) = std::env::var("XDG_RUNTIME_DIR") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join(name);
        }
    }
    if Path::new("/dev/shm").is_dir() {
        return Path::new("/dev/shm").join(name);
    }
    data_dir.join(".workspace-runtime")
}

fn legacy_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("workspace")
}

fn file_mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

struct Collected {
    files: Vec<(String, Vec<u8>, i64)>,
    skipped: usize,
}

fn collect_runtime_files(root: &Path, max_file: u64, max_total: u64) -> Collected {
    let mut files = Vec::new();
    let mut skipped = 0usize;
    let mut total = 0u64;
    fn walk(
        root: &Path,
        dir: &Path,
        out: &mut Vec<(String, Vec<u8>, i64)>,
        skipped: &mut usize,
        total: &mut u64,
        max_file: u64,
        max_total: u64,
    ) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                walk(root, &path, out, skipped, total, max_file, max_total);
            } else if meta.is_file() {
                if meta.len() > max_file || *total + meta.len() > max_total {
                    *skipped += 1;
                    continue;
                }
                let Ok(rel) = path.strip_prefix(root) else {
                    continue;
                };
                let rel = rel.to_string_lossy().replace('\\', "/");
                if let Ok(bytes) = std::fs::read(&path) {
                    *total += bytes.len() as u64;
                    out.push((rel, bytes, file_mtime_ms(&meta)));
                }
            }
        }
    }
    walk(
        root,
        root,
        &mut files,
        &mut skipped,
        &mut total,
        max_file,
        max_total,
    );
    Collected { files, skipped }
}

fn collect_files(root: &Path, base: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    let Ok(rd) = std::fs::read_dir(root) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            collect_files(&path, base, out);
        } else if meta.is_file() {
            if let Ok(rel) = path.strip_prefix(base) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                if let Ok(bytes) = std::fs::read(&path) {
                    out.push((rel, bytes));
                }
            }
        }
    }
}

fn write_runtime_file(runtime: &Path, rel: &str, bytes: &[u8]) {
    let rel_path = Path::new(rel);
    if rel_path.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir | std::path::Component::RootDir
        )
    }) {
        return;
    }
    let dest = runtime.join(rel_path);
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(dest, bytes);
}

fn record_history(
    tx: &rusqlite::Transaction<'_>,
    path: &str,
    bytes: &[u8],
    hash: &str,
    now: i64,
) -> Result<(), String> {
    tx.execute(
        "INSERT INTO file_history(path,data,sha256,created_at) VALUES(?1,?2,?3,?4)",
        params![path, bytes, hash, now],
    )
    .map_err(|e| e.to_string())?;
    let _ = tx.execute(
        "DELETE FROM file_history WHERE path=?1 AND id NOT IN (SELECT id FROM file_history WHERE path=?1 ORDER BY id DESC LIMIT ?2)",
        params![path, HISTORY_LIMIT],
    );
    Ok(())
}

fn import_legacy(conn: &mut Connection, legacy: &Path) -> Result<bool, String> {
    if !legacy.is_dir() {
        return Ok(false);
    }
    let mut files = Vec::new();
    collect_files(legacy, legacy, &mut files);
    if files.is_empty() {
        return Ok(false);
    }
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let now = crate::models::now_ms();
    for (rel, bytes) in &files {
        let hash = sha256_hex(bytes);
        tx.execute(
            "INSERT INTO files(path,data,updated_at) VALUES(?1,?2,?3) ON CONFLICT(path) DO UPDATE SET data=excluded.data, updated_at=excluded.updated_at",
            params![rel, bytes, now],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO file_hashes(path,sha256) VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET sha256=excluded.sha256",
            params![rel, hash],
        )
        .map_err(|e| e.to_string())?;
        record_history(&tx, rel, bytes, &hash, now)?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(true)
}

fn materialize(data_dir: &Path, runtime: &Path) -> Result<(), String> {
    let conn = open_store(data_dir)?;
    let mut stmt = conn
        .prepare("SELECT path, data FROM files ORDER BY path")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
        })
        .map_err(|e| e.to_string())?;
    let _ = std::fs::create_dir_all(runtime);
    for row in rows.flatten() {
        write_runtime_file(runtime, &row.0, &row.1);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(runtime, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn initialized() -> &'static std::sync::Mutex<HashSet<String>> {
    static SET: std::sync::OnceLock<std::sync::Mutex<HashSet<String>>> = std::sync::OnceLock::new();
    SET.get_or_init(|| std::sync::Mutex::new(HashSet::new()))
}

fn sync_metrics() -> &'static std::sync::Mutex<HashMap<String, (usize, usize)>> {
    static METRICS: std::sync::OnceLock<std::sync::Mutex<HashMap<String, (usize, usize)>>> =
        std::sync::OnceLock::new();
    METRICS.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn record_metrics(data_dir: &Path, skipped: usize, conflicts: usize) {
    let key = runtime_dir(data_dir).to_string_lossy().to_string();
    if let Ok(mut map) = sync_metrics().lock() {
        map.insert(key, (skipped, conflicts));
    }
}

fn read_metrics(data_dir: &Path) -> (usize, usize) {
    let key = runtime_dir(data_dir).to_string_lossy().to_string();
    sync_metrics()
        .lock()
        .ok()
        .and_then(|m| m.get(&key).copied())
        .unwrap_or((0, 0))
}

/// Returns the plaintext runtime workspace directory, materializing it from the encrypted
/// store on first use in this runtime session (and migrating a legacy plaintext `workspace/`).
pub fn workspace_dir(data_dir: &Path) -> PathBuf {
    let runtime = runtime_dir(data_dir);
    let key = runtime.to_string_lossy().to_string();
    let already = {
        let mut guard = initialized().lock().unwrap_or_else(|e| e.into_inner());
        !guard.insert(key)
    };
    if already && runtime.is_dir() {
        sync_throttled(data_dir);
        return runtime;
    }
    if runtime.is_dir() {
        // Existing runtime directory shared with another Wroom process (e.g. connector worker).
        sync_throttled(data_dir);
        return runtime;
    }
    let _ = std::fs::create_dir_all(&runtime);
    let mut conn = match open_store(data_dir) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Workspace chiffré indisponible : {e}");
            return runtime;
        }
    };
    let count: i64 = conn
        .query_row("SELECT count(*) FROM files", [], |r| r.get(0))
        .unwrap_or(0);
    let legacy = legacy_dir(data_dir);
    if count == 0 && legacy.is_dir() {
        match import_legacy(&mut conn, &legacy) {
            Ok(_) => {
                let _ = std::fs::remove_dir_all(&legacy);
            }
            Err(e) => eprintln!("Migration workspace en clair : {e}"),
        }
    }
    if let Err(e) = materialize(data_dir, &runtime) {
        eprintln!("Matérialisation workspace : {e}");
    }
    runtime
}

/// Flushes the runtime workspace into the encrypted SQLCipher database differentially:
/// only added/modified files are written, removed files deleted, and every new version is
/// recorded in `file_history`. Detects stale runtime conflicts and preserves both versions.
pub fn sync(data_dir: &Path) -> Result<(), String> {
    let runtime = runtime_dir(data_dir);
    if !runtime.is_dir() {
        return Ok(());
    }
    let (max_file, max_total) = limits(data_dir);
    let collected = collect_runtime_files(&runtime, max_file, max_total);
    let mut conn = open_store(data_dir)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| format!("Workspace transaction : {e}"))?;
    let existing: HashMap<String, (String, i64)> = {
        let mut stmt = tx
            .prepare("SELECT f.path, COALESCE(h.sha256,''), f.updated_at FROM files f LEFT JOIN file_hashes h ON h.path=f.path")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.filter_map(|x| x.ok())
            .map(|(p, h, t)| (p, (h, t)))
            .collect()
    };
    let now = crate::models::now_ms();
    let mut present: HashSet<String> = HashSet::new();
    let mut conflicts = 0usize;
    for (rel, bytes, mtime_ms) in &collected.files {
        present.insert(rel.clone());
        let hash = sha256_hex(bytes);
        let previous = existing.get(rel);
        if let Some((prev_hash, _)) = previous {
            if prev_hash == &hash {
                continue;
            }
        }
        // Conflict: another process updated the encrypted copy after this runtime file was
        // written. Keep the DB version authoritative and preserve this version as a conflict copy.
        if let Some((prev_hash, prev_updated)) = previous {
            if !prev_hash.is_empty()
                && mtime_ms > &0
                && *prev_updated > *mtime_ms + CONFLICT_THRESHOLD_MS
            {
                let conflict_name = format!("{rel}.conflict-{now}");
                write_runtime_file(&runtime, &conflict_name, bytes);
                conflicts += 1;
                continue;
            }
        }
        tx.execute(
            "INSERT INTO files(path,data,updated_at) VALUES(?1,?2,?3) ON CONFLICT(path) DO UPDATE SET data=excluded.data, updated_at=excluded.updated_at",
            params![rel, bytes, now],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO file_hashes(path,sha256) VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET sha256=excluded.sha256",
            params![rel, hash],
        )
        .map_err(|e| e.to_string())?;
        record_history(&tx, rel, bytes, &hash, now)?;
    }
    for path in existing.keys() {
        if !present.contains(path) {
            tx.execute("DELETE FROM files WHERE path=?1", params![path])
                .map_err(|e| e.to_string())?;
            tx.execute("DELETE FROM file_hashes WHERE path=?1", params![path])
                .map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    record_metrics(data_dir, collected.skipped, conflicts);
    remember_periodic_fingerprint(data_dir, &runtime);
    Ok(())
}

fn periodic_fingerprints() -> &'static std::sync::Mutex<HashMap<String, u64>> {
    static FPS: std::sync::OnceLock<std::sync::Mutex<HashMap<String, u64>>> =
        std::sync::OnceLock::new();
    FPS.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn metadata_fingerprint(root: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    fn walk(root: &Path, base: &Path, entries: &mut Vec<(String, u64, u128)>) {
        let Ok(rd) = std::fs::read_dir(root) else {
            return;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                walk(&path, base, entries);
            } else if meta.is_file() {
                let rel = path
                    .strip_prefix(base)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                entries.push((rel, meta.len(), mtime));
            }
        }
    }
    let mut entries = Vec::new();
    walk(root, root, &mut entries);
    entries.sort();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    entries.hash(&mut hasher);
    hasher.finish()
}

fn remember_periodic_fingerprint(data_dir: &Path, runtime: &Path) {
    let key = runtime.to_string_lossy().to_string();
    let fp = metadata_fingerprint(runtime);
    if let Ok(mut map) = periodic_fingerprints().lock() {
        if runtime.is_dir() {
            map.insert(key, fp);
        } else {
            map.remove(&key);
        }
    }
    let _ = data_dir;
}

/// Syncs only when the runtime tree metadata changed since the last successful sync.
pub fn sync_periodic(data_dir: &Path) {
    let runtime = runtime_dir(data_dir);
    if !runtime.is_dir() {
        return;
    }
    let key = runtime.to_string_lossy().to_string();
    let fp = metadata_fingerprint(&runtime);
    let unchanged = periodic_fingerprints()
        .lock()
        .ok()
        .and_then(|map| map.get(&key).copied())
        .map(|last| last == fp)
        .unwrap_or(false);
    if unchanged {
        return;
    }
    if sync(data_dir).is_ok() {
        if let Ok(mut map) = periodic_fingerprints().lock() {
            map.insert(key, fp);
        }
    }
}

/// Starts an inotify watcher on the runtime workspace so filesystem changes are flushed
/// immediately instead of waiting for the periodic fallback loop. Idempotent per data_dir.
#[cfg(unix)]
pub fn start_watcher(data_dir: &Path) {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    static WATCHERS: std::sync::OnceLock<std::sync::Mutex<HashSet<String>>> =
        std::sync::OnceLock::new();
    let runtime = runtime_dir(data_dir);
    let key = runtime.to_string_lossy().to_string();
    {
        let mut set = WATCHERS
            .get_or_init(|| std::sync::Mutex::new(HashSet::new()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !set.insert(key.clone()) {
            return;
        }
    }
    if !runtime.is_dir() {
        return;
    }
    let dir = data_dir.to_path_buf();
    std::thread::Builder::new()
        .name("wroom-ws-watch".into())
        .spawn(move || {
            let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
            if fd < 0 {
                return;
            }
            let mask = libc::IN_CLOSE_WRITE
                | libc::IN_MODIFY
                | libc::IN_ATTRIB
                | libc::IN_CREATE
                | libc::IN_DELETE
                | libc::IN_MOVED_FROM
                | libc::IN_MOVED_TO
                | libc::IN_DELETE_SELF
                | libc::IN_MOVE_SELF;
            let mut watches: HashMap<i32, PathBuf> = HashMap::new();
            fn add_watch(fd: i32, dir: &Path, mask: u32, watches: &mut HashMap<i32, PathBuf>) {
                let Ok(c) = CString::new(dir.as_os_str().as_bytes()) else {
                    return;
                };
                let wd = unsafe { libc::inotify_add_watch(fd, c.as_ptr(), mask) };
                if wd >= 0 {
                    watches.insert(wd, dir.to_path_buf());
                }
            }
            fn add_tree(fd: i32, root: &Path, mask: u32, watches: &mut HashMap<i32, PathBuf>) {
                add_watch(fd, root, mask, watches);
                if let Ok(rd) = std::fs::read_dir(root) {
                    for e in rd.flatten() {
                        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                            add_tree(fd, &e.path(), mask, watches);
                        }
                    }
                }
            }
            add_tree(fd, &runtime_dir(&dir), mask, &mut watches);
            let mut buf = [0u8; 8192];
            loop {
                let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
                if n <= 0 {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                let mut offset = 0usize;
                let mut deleted_self = false;
                while offset + std::mem::size_of::<libc::inotify_event>() <= n as usize {
                    let ev = unsafe {
                        std::ptr::read_unaligned(
                            buf.as_ptr().add(offset) as *const libc::inotify_event
                        )
                    };
                    let name_len = ev.len as usize;
                    let name_start = offset + std::mem::size_of::<libc::inotify_event>();
                    if name_start + name_len > n as usize {
                        break;
                    }
                    let raw_name = &buf[name_start..name_start + name_len];
                    let name = String::from_utf8_lossy(raw_name)
                        .trim_end_matches('\0')
                        .to_string();
                    if ev.mask & (libc::IN_DELETE_SELF | libc::IN_IGNORED) != 0 {
                        deleted_self = true;
                    }
                    if ev.mask & libc::IN_ISDIR != 0
                        && ev.mask & (libc::IN_CREATE | libc::IN_MOVED_TO) != 0
                        && !name.is_empty()
                    {
                        if let Some(parent) = watches.get(&ev.wd) {
                            let new_dir = parent.join(&name);
                            add_tree(fd, &new_dir, mask, &mut watches);
                        }
                    }
                    offset += std::mem::size_of::<libc::inotify_event>() + name_len;
                }
                sync_periodic(&dir);
                if deleted_self && !runtime_dir(&dir).is_dir() {
                    break;
                }
            }
            unsafe { libc::close(fd) };
        })
        .ok();
}

#[cfg(not(unix))]
pub fn start_watcher(_data_dir: &Path) {}

/// Rotates the workspace SQLCipher key after flushing the runtime view.
pub fn rekey(data_dir: &Path, new_key_hex: &str) -> Result<(), String> {
    let old = current_workspace_key()?;
    rekey_from(data_dir, &old, new_key_hex)
}

pub(crate) fn rekey_from(
    data_dir: &Path,
    old_key_hex: &str,
    new_key_hex: &str,
) -> Result<(), String> {
    if new_key_hex.len() < 32 || !new_key_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Nouvelle clé workspace invalide.".into());
    }
    sync(data_dir)?;
    let conn = Connection::open(store_path(data_dir)).map_err(|e| format!("Workspace DB : {e}"))?;
    conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", old_key_hex))
        .map_err(|e| format!("Clé workspace actuelle : {e}"))?;
    conn.query_row("SELECT count(*) FROM files", [], |r| r.get::<_, i64>(0))
        .map_err(|e| format!("Workspace chiffré illisible avant rotation : {e}"))?;
    conn.execute_batch(&format!("PRAGMA rekey = \"x'{}'\";", new_key_hex))
        .map_err(|e| format!("Rotation clé workspace : {e}"))?;
    Ok(())
}

/// Removes the in-memory runtime view (next `workspace_dir` call rematerializes from disk).
pub fn unmount(data_dir: &Path) {
    let runtime = runtime_dir(data_dir);
    let _ = std::fs::remove_dir_all(&runtime);
    let key = runtime.to_string_lossy().to_string();
    if let Ok(mut guard) = initialized().lock() {
        guard.remove(&key);
    }
    if let Ok(mut map) = periodic_fingerprints().lock() {
        map.remove(&key);
    }
}

fn last_sync() -> &'static std::sync::Mutex<Option<Instant>> {
    static LAST: std::sync::OnceLock<std::sync::Mutex<Option<Instant>>> =
        std::sync::OnceLock::new();
    LAST.get_or_init(|| std::sync::Mutex::new(None))
}

/// Throttled sync for hot paths (at most once per 500 ms, skipped if unchanged).
pub fn sync_throttled(data_dir: &Path) {
    let due = {
        let mut guard = last_sync().lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let due = guard
            .map(|t| now.duration_since(t) > Duration::from_millis(500))
            .unwrap_or(true);
        if due {
            *guard = Some(now);
        }
        due
    };
    if due {
        sync_periodic(data_dir);
    }
}

// ---------------------------------------------------------------- history & file manager commands

fn safe_rel(rel: &str) -> Result<(), String> {
    if rel.trim().is_empty() || rel.contains('\\') {
        return Err("Chemin workspace invalide.".into());
    }
    let p = Path::new(rel);
    if p.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir | std::path::Component::RootDir
        )
    }) {
        return Err("Chemin workspace invalide.".into());
    }
    Ok(())
}

pub fn list_files(data_dir: &Path) -> Result<Vec<serde_json::Value>, String> {
    let conn = open_store(data_dir)?;
    let mut stmt = conn
        .prepare(
            "SELECT f.path, length(f.data), f.updated_at, (SELECT count(*) FROM file_history h WHERE h.path=f.path) FROM files f ORDER BY f.path",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "path": r.get::<_, String>(0)?,
                "bytes": r.get::<_, i64>(1)?,
                "updatedAt": r.get::<_, i64>(2)?,
                "versions": r.get::<_, i64>(3)?
            }))
        })
        .map_err(|e| e.to_string())?;
    Ok(rows.filter_map(|x| x.ok()).collect())
}

pub fn file_history(data_dir: &Path, rel: &str) -> Result<Vec<serde_json::Value>, String> {
    safe_rel(rel)?;
    let conn = open_store(data_dir)?;
    let mut stmt = conn
        .prepare("SELECT id, length(data), sha256, created_at FROM file_history WHERE path=?1 ORDER BY id DESC LIMIT 50")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![rel], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, i64>(0)?,
                "bytes": r.get::<_, i64>(1)?,
                "sha256": r.get::<_, String>(2)?,
                "createdAt": r.get::<_, i64>(3)?
            }))
        })
        .map_err(|e| e.to_string())?;
    Ok(rows.filter_map(|x| x.ok()).collect())
}

pub fn restore_version(
    data_dir: &Path,
    rel: &str,
    version_id: i64,
) -> Result<serde_json::Value, String> {
    safe_rel(rel)?;
    let data: Vec<u8> = {
        let conn = open_store(data_dir)?;
        conn.query_row(
            "SELECT data FROM file_history WHERE id=?1 AND path=?2",
            params![version_id, rel],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("Version introuvable pour ce fichier.")?
    };
    let runtime = workspace_dir(data_dir);
    write_runtime_file(&runtime, rel, &data);
    sync(data_dir)?;
    Ok(
        serde_json::json!({"restored": true, "path": rel, "versionId": version_id, "bytes": data.len()}),
    )
}

fn line_diff(old: &str, new: &str) -> (Vec<String>, usize, usize) {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let n = a.len();
    let m = b.len();
    // Bounded LCS for readable diffs; very large text falls back to a summary.
    if n * m > 1_500_000 {
        let mut out = Vec::new();
        for l in &a {
            out.push(format!("-{l}"));
        }
        for l in &b {
            out.push(format!("+{l}"));
        }
        return (out, m, n);
    }
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0usize, 0usize);
    let mut out = Vec::new();
    let (mut added, mut removed) = (0usize, 0usize);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(format!(" {}", a[i]));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(format!("-{}", a[i]));
            removed += 1;
            i += 1;
        } else {
            out.push(format!("+{}", b[j]));
            added += 1;
            j += 1;
        }
    }
    while i < n {
        out.push(format!("-{}", a[i]));
        removed += 1;
        i += 1;
    }
    while j < m {
        out.push(format!("+{}", b[j]));
        added += 1;
        j += 1;
    }
    (out, added, removed)
}

pub fn diff_versions(
    data_dir: &Path,
    rel: &str,
    from_id: Option<i64>,
    to_id: Option<i64>,
) -> Result<serde_json::Value, String> {
    safe_rel(rel)?;
    let conn = open_store(data_dir)?;
    let latest_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM file_history WHERE path=?1 ORDER BY id DESC LIMIT 1",
            params![rel],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let to = to_id.or(latest_id);
    let from = from_id.or_else(|| {
        let mut stmt = conn
            .prepare("SELECT id FROM file_history WHERE path=?1 ORDER BY id DESC LIMIT 1 OFFSET 1")
            .ok()?;
        stmt.query_row(params![rel], |r| r.get::<_, i64>(0)).ok()
    });
    let load = |id: i64| -> Result<Vec<u8>, String> {
        conn.query_row(
            "SELECT data FROM file_history WHERE id=?1 AND path=?2",
            params![id, rel],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Version {id} introuvable."))
    };
    let old = match from {
        Some(id) => String::from_utf8_lossy(&load(id)?).to_string(),
        None => String::new(),
    };
    let new = match to {
        Some(id) => String::from_utf8_lossy(&load(id)?).to_string(),
        None => String::new(),
    };
    let (lines, added, removed) = line_diff(&old, &new);
    let preview: Vec<String> = lines.into_iter().take(400).collect();
    Ok(serde_json::json!({
        "path": rel, "fromId": from, "toId": to, "added": added, "removed": removed,
        "lines": preview, "truncated": preview.len() >= 400
    }))
}

pub fn status(data_dir: &Path) -> serde_json::Value {
    let store = store_path(data_dir);
    let (files, bytes, versions) = {
        let conn = open_store(data_dir);
        match conn {
            Ok(c) => {
                let files: i64 = c
                    .query_row("SELECT count(*) FROM files", [], |r| r.get(0))
                    .unwrap_or(0);
                let bytes: i64 = c
                    .query_row("SELECT COALESCE(SUM(length(data)),0) FROM files", [], |r| {
                        r.get(0)
                    })
                    .unwrap_or(0);
                let versions: i64 = c
                    .query_row("SELECT count(*) FROM file_history", [], |r| r.get(0))
                    .unwrap_or(0);
                (files, bytes, versions)
            }
            Err(_) => (0, 0, 0),
        }
    };
    let (max_file, max_total) = limits(data_dir);
    let (skipped, conflicts) = read_metrics(data_dir);
    serde_json::json!({
        "encrypted": true,
        "algorithm": "SQLCipher (AES-256)",
        "store": store.to_string_lossy(),
        "runtimeDir": runtime_dir(data_dir).to_string_lossy(),
        "runtimeMemoryBacked": runtime_dir(data_dir).starts_with("/dev/shm") || runtime_dir(data_dir).to_string_lossy().contains("run/user"),
        "files": files,
        "bytes": bytes,
        "versions": versions,
        "skipped": skipped,
        "conflicts": conflicts,
        "maxFileBytes": max_file,
        "maxTotalBytes": max_total
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_base(tag: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "wroom-ws-{tag}-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        base
    }

    #[test]
    fn workspace_is_encrypted_at_rest_and_rematerialized() {
        let base = tmp_base("enc");
        std::fs::create_dir_all(base.join("workspace/docs")).unwrap();
        std::fs::write(base.join("workspace/docs/legacy.txt"), b"bonjour chiffre").unwrap();
        let rt = workspace_dir(&base);
        assert!(rt.join("docs/legacy.txt").is_file());
        assert!(!base.join("workspace").exists());
        std::fs::write(rt.join("rapport.txt"), b"contenu secret").unwrap();
        sync(&base).unwrap();
        let raw = std::fs::read(base.join("workspace.db")).unwrap();
        assert!(!raw.starts_with(b"SQLite format 3"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(base.join("workspace.db"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "workspace.db doit être en 600");
        }
        unmount(&base);
        assert!(!rt.exists());
        let rt2 = workspace_dir(&base);
        assert_eq!(
            std::fs::read(rt2.join("rapport.txt")).unwrap(),
            b"contenu secret"
        );
        assert_eq!(
            std::fs::read(rt2.join("docs/legacy.txt")).unwrap(),
            b"bonjour chiffre"
        );
        unmount(&base);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn workspace_key_rotation_preserves_files() {
        let base = tmp_base("rekey");
        let rt = workspace_dir(&base);
        std::fs::write(rt.join("secret.txt"), b"a conserver").unwrap();
        let new_key = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        rekey(&base, new_key).unwrap();
        unmount(&base);
        let conn = Connection::open(store_path(&base)).unwrap();
        conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", new_key))
            .unwrap();
        let data: Vec<u8> = conn
            .query_row("SELECT data FROM files WHERE path='secret.txt'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(data, b"a conserver");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn periodic_sync_flushes_changed_files_once() {
        let base = tmp_base("periodic");
        let rt = workspace_dir(&base);
        std::fs::write(rt.join("note.txt"), b"v1").unwrap();
        sync_periodic(&base);
        std::fs::write(rt.join("note.txt"), b"v2 plus long").unwrap();
        sync_periodic(&base);
        unmount(&base);
        let rt2 = workspace_dir(&base);
        assert_eq!(
            std::fs::read(rt2.join("note.txt")).unwrap(),
            b"v2 plus long"
        );
        unmount(&base);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn differential_sync_history_restore_and_diff() {
        let base = tmp_base("history");
        let rt = workspace_dir(&base);
        std::fs::write(rt.join("doc.txt"), b"ligne 1\nligne 2\n").unwrap();
        sync(&base).unwrap();
        sync(&base).unwrap();
        let h1 = file_history(&base, "doc.txt").unwrap();
        assert_eq!(h1.len(), 1, "sync inchangé ne crée pas de version");
        std::fs::write(rt.join("doc.txt"), b"ligne 1\nligne 2 modifiee\nligne 3\n").unwrap();
        sync(&base).unwrap();
        let h2 = file_history(&base, "doc.txt").unwrap();
        assert_eq!(h2.len(), 2);
        let old_id = h2[1]["id"].as_i64().unwrap();
        let diff = diff_versions(&base, "doc.txt", None, None).unwrap();
        assert_eq!(diff["added"], 2);
        assert_eq!(diff["removed"], 1);
        assert!(diff["lines"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().unwrap().starts_with("+ligne 3")));
        restore_version(&base, "doc.txt", old_id).unwrap();
        assert_eq!(
            std::fs::read(rt.join("doc.txt")).unwrap(),
            b"ligne 1\nligne 2\n"
        );
        let h3 = file_history(&base, "doc.txt").unwrap();
        assert_eq!(h3.len(), 3);
        let files = list_files(&base).unwrap();
        assert_eq!(files[0]["path"], "doc.txt");
        assert_eq!(files[0]["versions"], 3);
        // Deleting the runtime file removes it from the encrypted store.
        std::fs::remove_file(rt.join("doc.txt")).unwrap();
        sync(&base).unwrap();
        assert!(list_files(&base).unwrap().is_empty());
        unmount(&base);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn conflict_preserves_db_version_and_conflict_copy() {
        let base = tmp_base("conflict");
        let rt = workspace_dir(&base);
        std::fs::write(rt.join("shared.txt"), b"db version").unwrap();
        sync(&base).unwrap();
        // Simulate another process having updated the DB far in the future.
        {
            let conn = open_store(&base).unwrap();
            let future = crate::models::now_ms() + 60_000;
            conn.execute(
                "UPDATE files SET updated_at=?1 WHERE path='shared.txt'",
                params![future],
            )
            .unwrap();
        }
        std::fs::write(rt.join("shared.txt"), b"stale runtime version").unwrap();
        sync(&base).unwrap();
        assert_eq!(status(&base)["conflicts"], 1);
        let conflicts: Vec<_> = std::fs::read_dir(&rt)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains(".conflict-"))
            .collect();
        assert_eq!(conflicts.len(), 1);
        // DB still holds the preserved version; the conflict copy contains the stale content.
        {
            let conn = open_store(&base).unwrap();
            let data: Vec<u8> = conn
                .query_row("SELECT data FROM files WHERE path='shared.txt'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(data, b"db version");
        }
        assert_eq!(
            std::fs::read(rt.join(&conflicts[0])).unwrap(),
            b"stale runtime version"
        );
        unmount(&base);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn oversized_files_are_skipped_with_quota_counter() {
        let base = tmp_base("quota");
        let store = crate::agent_db::AgentStore::new(&base);
        store.init().unwrap();
        store.kv_set("workspaceMaxFileMb", "1").unwrap();
        let rt = workspace_dir(&base);
        let too_big = vec![b'x'; 1024 * 1024 + 1];
        std::fs::write(rt.join("huge.bin"), &too_big).unwrap();
        std::fs::write(rt.join("ok.txt"), b"ok").unwrap();
        sync(&base).unwrap();
        let files = list_files(&base).unwrap();
        assert!(files.iter().any(|f| f["path"] == "ok.txt"));
        assert!(!files.iter().any(|f| f["path"] == "huge.bin"));
        assert_eq!(status(&base)["skipped"], 1);
        unmount(&base);
        let _ = std::fs::remove_dir_all(&base);
    }
    #[cfg(unix)]
    #[test]
    fn watcher_flushes_new_file_promptly() {
        let base = tmp_base("watch");
        let rt = workspace_dir(&base);
        start_watcher(&base);
        std::thread::sleep(Duration::from_millis(150));
        std::fs::write(rt.join("watched.txt"), b"surveille").unwrap();
        let mut ok = false;
        for _ in 0..40 {
            if list_files(&base)
                .map(|f| f.iter().any(|x| x["path"] == "watched.txt"))
                .unwrap_or(false)
            {
                ok = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            ok,
            "le watcher doit synchroniser rapidement le nouveau fichier"
        );
        unmount(&base);
        let _ = std::fs::remove_dir_all(&base);
    }
}
