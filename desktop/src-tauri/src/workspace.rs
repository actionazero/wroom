//! Continuous transparent workspace encryption.
//!
//! Files live encrypted at rest in an SQLCipher database (`workspace.db`, key in OS keyring).
//! While Wroom runs, the workspace is exposed as a normal directory on a memory-backed tmpfs
//! path (`$XDG_RUNTIME_DIR` or `/dev/shm`), so every existing tool (bubblewrap shell, Python,
//! connectors, OCR, ffmpeg…) keeps working unchanged. Changes are flushed into the encrypted
//! database periodically, after tools/worker calls and on clean exit; a restart materializes
//! the workspace from `workspace.db` again.
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000;")
        .map_err(|e| format!("Workspace DB : {e}"))?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS files(path TEXT PRIMARY KEY, data BLOB NOT NULL, updated_at INTEGER NOT NULL);",
    )
    .map_err(|e| format!("Workspace DB : {e}"))?;
    Ok(conn)
}

fn path_hash(data_dir: &Path) -> String {
    use sha2::{Digest, Sha256};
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
        tx.execute(
            "INSERT INTO files(path,data,updated_at) VALUES(?1,?2,?3) ON CONFLICT(path) DO UPDATE SET data=excluded.data, updated_at=excluded.updated_at",
            params![rel, bytes, now],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(true)
}

fn materialize(data_dir: &Path, runtime: &Path) -> Result<(), String> {
    let conn = open_store(data_dir)?;
    let mut stmt = conn
        .prepare("SELECT path, data FROM files")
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

fn initialized() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static SET: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    SET.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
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

/// Flushes the runtime workspace into the encrypted SQLCipher database (full snapshot in a
/// transaction). Safe to call periodically, after tools and on exit; no-op if not mounted yet.
pub fn sync(data_dir: &Path) -> Result<(), String> {
    let runtime = runtime_dir(data_dir);
    if !runtime.is_dir() {
        return Ok(());
    }
    let mut conn = open_store(data_dir)?;
    let mut files = Vec::new();
    collect_files(&runtime, &runtime, &mut files);
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM files", [])
        .map_err(|e| e.to_string())?;
    let now = crate::models::now_ms();
    for (rel, bytes) in &files {
        tx.execute(
            "INSERT INTO files(path,data,updated_at) VALUES(?1,?2,?3)",
            params![rel, bytes, now],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    remember_periodic_fingerprint(data_dir, &runtime);
    Ok(())
}

fn periodic_fingerprints() -> &'static std::sync::Mutex<std::collections::HashMap<String, u64>> {
    static FPS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, u64>>> =
        std::sync::OnceLock::new();
    FPS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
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

/// Syncs only when the runtime tree metadata changed since the last successful sync. Used by
/// the 250 ms background loop and hot workspace accessors to avoid rewriting the full DB and
/// hammering the keyring when nothing changed.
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

/// Throttled sync for hot paths (at most once per 500 ms).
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

pub fn status(data_dir: &Path) -> serde_json::Value {
    let store = store_path(data_dir);
    serde_json::json!({
        "encrypted": true,
        "algorithm": "SQLCipher (AES-256)",
        "store": store.to_string_lossy(),
        "runtimeDir": runtime_dir(data_dir).to_string_lossy(),
        "runtimeMemoryBacked": runtime_dir(data_dir).starts_with("/dev/shm") || runtime_dir(data_dir).to_string_lossy().contains("run/user"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_is_encrypted_at_rest_and_rematerialized() {
        let base = std::env::temp_dir().join(format!(
            "wroom-ws-enc-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        // Legacy plaintext workspace migration
        std::fs::create_dir_all(base.join("workspace/docs")).unwrap();
        std::fs::write(base.join("workspace/docs/legacy.txt"), b"bonjour chiffre").unwrap();
        let rt = workspace_dir(&base);
        assert!(
            rt.join("docs/legacy.txt").is_file(),
            "legacy workspace importé"
        );
        assert!(
            !base.join("workspace").exists(),
            "ancien workspace en clair supprimé"
        );
        std::fs::write(rt.join("rapport.txt"), b"contenu secret").unwrap();
        sync(&base).unwrap();
        let raw = std::fs::read(base.join("workspace.db")).unwrap();
        assert!(
            !raw.starts_with(b"SQLite format 3"),
            "workspace.db doit être chiffré"
        );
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
        let base = std::env::temp_dir().join(format!(
            "wroom-ws-rekey-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        let rt = workspace_dir(&base);
        std::fs::write(rt.join("secret.txt"), b"a conserver").unwrap();
        let new_key = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        rekey(&base, new_key).unwrap();
        unmount(&base);
        // Restore old key? Next materialization in tests would use cfg key and fail; verify raw DB opens with new key instead.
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
}
#[test]
fn periodic_sync_flushes_changed_files_once() {
    let base = std::env::temp_dir().join(format!(
        "wroom-ws-periodic-{}-{}",
        std::process::id(),
        crate::models::now_ms()
    ));
    let _ = std::fs::create_dir_all(&base);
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
