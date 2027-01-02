//! SQLite store for the agent platform: sessions, messages, runs, audit log, goals,
//! workflows, connectors, MCP servers, custom skills and long-term memories.
//! One connection is opened per operation (WAL + busy timeout) so every task can access it safely.
use crate::models::now_ms;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Debug)]
pub struct AgentStore {
    pub path: PathBuf,
}

const POOL_MAX_IDLE_PER_PATH: usize = 8;
static DB_CONNECTIONS_OPENED: AtomicUsize = AtomicUsize::new(0);

fn connection_pool() -> &'static Mutex<HashMap<PathBuf, Vec<Connection>>> {
    static POOL: OnceLock<Mutex<HashMap<PathBuf, Vec<Connection>>>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Clears idle pooled SQLCipher connections (all paths, or one path). Must be called after a key
/// rotation, a live restore or an auto-repair that replaces the database file.
pub fn clear_connection_pool(path: Option<&Path>) {
    if let Ok(mut pool) = connection_pool().lock() {
        if let Some(p) = path {
            pool.remove(p);
        } else {
            pool.clear();
        }
    }
}

#[cfg(test)]
fn pooled_idle_for(path: &Path) -> usize {
    connection_pool()
        .lock()
        .ok()
        .and_then(|pool| pool.get(path).map(|v| v.len()))
        .unwrap_or(0)
}

pub fn connection_pool_stats() -> Value {
    let idle: usize = connection_pool()
        .lock()
        .map(|p| p.values().map(|v| v.len()).sum())
        .unwrap_or(0);
    json!({"opened": DB_CONNECTIONS_OPENED.load(Ordering::Relaxed), "idle": idle})
}

/// Pooled SQLCipher connection: returned to the per-path pool on drop.
pub struct PooledConnection {
    conn: Option<Connection>,
    path: PathBuf,
}

impl Deref for PooledConnection {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.conn.as_ref().expect("pooled connection")
    }
}

impl DerefMut for PooledConnection {
    fn deref_mut(&mut self) -> &mut Connection {
        self.conn.as_mut().expect("pooled connection")
    }
}

impl Drop for PooledConnection {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            if let Ok(mut pool) = connection_pool().lock() {
                let list = pool.entry(self.path.clone()).or_default();
                if list.len() < POOL_MAX_IDLE_PER_PATH {
                    list.push(conn);
                }
            }
        }
    }
}

fn s(v: Value) -> String {
    serde_json::to_string(&v).unwrap_or_else(|_| "null".into())
}

/// Redacts secret-looking values before storing tool arguments in the audit log.
pub fn redact_args(v: &Value) -> Value {
    match v {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, val) in map {
                let key = k.to_ascii_lowercase();
                let sensitive = [
                    "password",
                    "passwd",
                    "secret",
                    "token",
                    "apikey",
                    "api_key",
                    "authorization",
                    "privatekey",
                    "private_key",
                    "refresh_token",
                    "client_secret",
                ]
                .iter()
                .any(|p| key.contains(p));
                if sensitive && !val.is_null() {
                    out.insert(k.clone(), Value::String("•••".into()));
                } else {
                    out.insert(k.clone(), redact_args(val));
                }
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(redact_args).collect()),
        other => other.clone(),
    }
}

fn sv(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".into())
}

fn parse(text: String) -> Value {
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

fn audit_signing_key() -> Vec<u8> {
    if cfg!(test) {
        return b"wroom-test-audit-hmac-key".to_vec();
    }
    if let Some(raw) = crate::secrets::get_secret("auditHmacKey").filter(|s| !s.is_empty()) {
        if let Ok(bytes) = hex::decode(raw.trim()) {
            if bytes.len() >= 16 {
                return bytes;
            }
        }
    }
    let key: [u8; 32] = rand::random();
    let encoded = hex::encode(key);
    let _ = crate::secrets::set_secret("auditHmacKey", &encoded);
    key.to_vec()
}

#[allow(clippy::too_many_arguments)]
fn audit_entry_hash(
    prev: &str,
    id: i64,
    ts: i64,
    run_id: Option<&str>,
    session_id: Option<&str>,
    kind: &str,
    tool: Option<&str>,
    arguments: Option<&str>,
    decision: Option<&str>,
    status: &str,
    result: Option<&str>,
    duration_ms: Option<i64>,
) -> String {
    let payload = format!(
        "{prev}|{id}|{ts}|{}|{}|{kind}|{}|{}|{}|{status}|{}|{}",
        run_id.unwrap_or(""),
        session_id.unwrap_or(""),
        tool.unwrap_or(""),
        arguments.unwrap_or(""),
        decision.unwrap_or(""),
        result.unwrap_or(""),
        duration_ms.map(|v| v.to_string()).unwrap_or_default()
    );
    crate::api_server::hmac_sha256_hex(&audit_signing_key(), payload.as_bytes())
}

fn audit_rechain(conn: &Connection) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT id,ts,run_id,session_id,kind,tool,arguments,decision,status,result,duration_ms FROM audit ORDER BY id ASC")
        .map_err(|e| e.to_string())?;
    let rows: Vec<(
        i64,
        i64,
        Option<String>,
        Option<String>,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        Option<String>,
        Option<i64>,
    )> = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
                r.get(9)?,
                r.get(10)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .filter_map(|x| x.ok())
        .collect();
    drop(stmt);
    let mut prev = "GENESIS".to_string();
    for (id, ts, run_id, session_id, kind, tool, args, decision, status, result, duration_ms) in
        rows
    {
        let hash = audit_entry_hash(
            &prev,
            id,
            ts,
            run_id.as_deref(),
            session_id.as_deref(),
            &kind,
            tool.as_deref(),
            args.as_deref(),
            decision.as_deref(),
            &status,
            result.as_deref(),
            duration_ms,
        );
        conn.execute(
            "UPDATE audit SET prev_hash=?2, hash=?3 WHERE id=?1",
            params![id, prev, hash],
        )
        .map_err(|e| e.to_string())?;
        prev = hash;
    }
    Ok(())
}

fn rebuild_search_index(conn: &Connection) -> Result<(), String> {
    conn.execute_batch("BEGIN IMMEDIATE; DELETE FROM search_fts;")
        .map_err(|e| e.to_string())?;
    let res: Result<(), String> = (|| {
        conn.execute("INSERT INTO search_fts(kind,ref,title,body) SELECT 'session', id, title, COALESCE(project,'') || ' ' || COALESCE(tags,'') FROM sessions", [])
            .map_err(|e| e.to_string())?;
        conn.execute("INSERT INTO search_fts(kind,ref,title,body) SELECT 'message', session_id, role, content FROM messages WHERE content != ''", [])
            .map_err(|e| e.to_string())?;
        conn.execute("INSERT INTO search_fts(kind,ref,title,body) SELECT 'memory', CAST(id AS TEXT), COALESCE(tags,''), text FROM memories", [])
            .map_err(|e| e.to_string())?;
        conn.execute("INSERT INTO search_fts(kind,ref,title,body) SELECT 'space', id, title, description FROM spaces", [])
            .map_err(|e| e.to_string())?;
        conn.execute("INSERT INTO search_fts(kind,ref,title,body) SELECT 'goal', id, title, description FROM goals", [])
            .map_err(|e| e.to_string())?;
        conn.execute("INSERT INTO search_fts(kind,ref,title,body) SELECT 'workflow', id, name, prompt FROM workflows", [])
            .map_err(|e| e.to_string())?;
        conn.execute("INSERT INTO search_fts(kind,ref,title,body) SELECT 'audit', CAST(id AS TEXT), kind || ' ' || COALESCE(tool,''), COALESCE(result,'') || ' ' || COALESCE(decision,'') FROM audit", [])
            .map_err(|e| e.to_string())?;
        conn.execute("INSERT INTO search_fts(kind,ref,title,body) SELECT 'connector', id, label, kind FROM connectors", [])
            .map_err(|e| e.to_string())?;
        conn.execute("UPDATE search_dirty SET dirty=0 WHERE k=1", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    })();
    match res {
        Ok(()) => conn.execute_batch("COMMIT;").map_err(|e| e.to_string()),
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(e)
        }
    }
}

fn db_key_cache() -> &'static std::sync::Mutex<Option<String>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

pub(crate) fn set_cached_db_key(key: &str) {
    if let Ok(mut guard) = db_key_cache().lock() {
        *guard = Some(key.trim().to_string());
    }
    clear_connection_pool(None);
}

pub(crate) fn current_db_key() -> Result<String, String> {
    db_key_hex(false)
}

fn db_key_hex(allow_create: bool) -> Result<String, String> {
    if cfg!(test) {
        return Ok("00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff".to_string());
    }
    if let Ok(guard) = db_key_cache().lock() {
        if let Some(k) = guard.as_ref() {
            return Ok(k.clone());
        }
    }
    let found = crate::secrets::get_secret_checked("agentDbKey");
    let key = crate::secrets::resolve_key_material(
        found,
        allow_create,
        || hex::encode(rand::random::<[u8; 32]>()),
        |k| crate::secrets::set_secret("agentDbKey", k),
    )?;
    set_cached_db_key(&key);
    Ok(key)
}

fn apply_db_key(conn: &Connection) -> Result<(), String> {
    let key = db_key_hex(false)?;
    conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", key))
        .map_err(|e| format!("Clé SQLCipher : {e}"))
}

fn open_encrypted(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open(path).map_err(|e| format!("SQLite : {e}"))?;
    apply_db_key(&conn)?;
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
        r.get::<_, i64>(0)
    })
    .map_err(|e| format!("Base chiffrée illisible : {e}"))?;
    Ok(conn)
}

/// Migrates a legacy plaintext SQLite database to SQLCipher transparently (sqlcipher_export).
fn ensure_encrypted_database(path: &Path) -> Result<Connection, String> {
    if !path.exists() {
        let _ = db_key_hex(true)?;
        return open_encrypted(path);
    }
    let is_plaintext = std::fs::read(path)
        .ok()
        .map(|b| b.starts_with(b"SQLite format 3\0"))
        .unwrap_or(false);
    if !is_plaintext {
        // Existing encrypted database: never generate a fresh key on a read failure.
        return open_encrypted(path).map_err(|e| {
            format!("Base chiffrée agent.db illisible (clé du trousseau incorrecte ou base corrompue) : {e}")
        });
    }
    let plain = Connection::open(path).map_err(|e| format!("SQLite : {e}"))?;
    plain
        .query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|e| format!("Base agent.db en clair illisible : {e}"))?;
    let _ = plain.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    let tmp = path.with_extension("db.enc.tmp");
    let _ = std::fs::remove_file(&tmp);
    let tmp_escaped = tmp.to_string_lossy().replace('\'', "''");
    let key = db_key_hex(true)?;
    plain
        .execute_batch(&format!(
            "ATTACH DATABASE '{}' AS encrypted KEY \"x'{}'\";",
            tmp_escaped, key
        ))
        .map_err(|e| format!("Migration SQLCipher (attach) : {e}"))?;
    plain
        .execute_batch("SELECT sqlcipher_export('encrypted'); DETACH DATABASE encrypted;")
        .map_err(|e| format!("Migration SQLCipher (export) : {e}"))?;
    drop(plain);
    std::fs::rename(&tmp, path).map_err(|e| format!("Migration SQLCipher (remplacement) : {e}"))?;
    let _ = std::fs::remove_file(path.with_extension("db-wal"));
    let _ = std::fs::remove_file(path.with_extension("db-shm"));
    open_encrypted(path)
}

impl AgentStore {
    pub fn new(data_dir: &Path) -> Self {
        AgentStore {
            path: data_dir.join("agent.db"),
        }
    }

    pub fn conn(&self) -> Result<PooledConnection, String> {
        let cached = connection_pool()
            .lock()
            .ok()
            .and_then(|mut pool| pool.get_mut(&self.path).and_then(|v| v.pop()));
        let conn = match cached {
            Some(c) => c,
            None => {
                let conn = Connection::open(&self.path).map_err(|e| format!("SQLite : {e}"))?;
                apply_db_key(&conn)?;
                conn.execute_batch(
                    "PRAGMA journal_mode=WAL; PRAGMA busy_timeout=10000; PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;",
                )
                .map_err(|e| format!("SQLite : {e}"))?;
                DB_CONNECTIONS_OPENED.fetch_add(1, Ordering::Relaxed);
                conn
            }
        };
        Ok(PooledConnection {
            conn: Some(conn),
            path: self.path.clone(),
        })
    }

    pub fn init(&self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = ensure_encrypted_database(&self.path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000; PRAGMA foreign_keys=ON;",
        )
        .map_err(|e| format!("SQLite : {e}"))?;
        conn.execute_batch(
            r#"
CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sessions (
  id TEXT PRIMARY KEY, title TEXT NOT NULL, employee_id TEXT,
  provider_id TEXT, model TEXT,
  parent_id TEXT, kind TEXT NOT NULL DEFAULT 'main',
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS messages (
  id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, run_id TEXT,
  role TEXT NOT NULL, content TEXT NOT NULL DEFAULT '',
  tool_calls TEXT, tool_call_id TEXT, tool_name TEXT, ok INTEGER, created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_messages_session ON messages(session_id, id);
CREATE TABLE IF NOT EXISTS runs (
  id TEXT PRIMARY KEY, session_id TEXT NOT NULL, goal TEXT NOT NULL,
  status TEXT NOT NULL, source TEXT NOT NULL DEFAULT 'ui',
  provider_id TEXT, model TEXT, reply_to TEXT, origin TEXT,
  reasoning_effort TEXT,
  plan TEXT, result TEXT, error TEXT, steps INTEGER NOT NULL DEFAULT 0,
  tokens INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, ended_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_runs_created ON runs(created_at DESC);
CREATE TABLE IF NOT EXISTS audit (
  id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, run_id TEXT, session_id TEXT,
  kind TEXT NOT NULL, tool TEXT, arguments TEXT, decision TEXT, status TEXT NOT NULL,
  result TEXT, duration_ms INTEGER
);
CREATE INDEX IF NOT EXISTS idx_audit_ts ON audit(ts DESC);
CREATE TABLE IF NOT EXISTS tool_policies (tool TEXT PRIMARY KEY, policy TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS connectors (
  id TEXT PRIMARY KEY, kind TEXT NOT NULL, label TEXT NOT NULL, config TEXT NOT NULL DEFAULT '{}',
  enabled INTEGER NOT NULL DEFAULT 1, last_check INTEGER, last_error TEXT,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS mcp_servers (
  id TEXT PRIMARY KEY, label TEXT NOT NULL, transport TEXT NOT NULL DEFAULT 'http',
  url TEXT, command TEXT, args TEXT, env TEXT, headers_present INTEGER NOT NULL DEFAULT 0,
  enabled INTEGER NOT NULL DEFAULT 1, status TEXT, last_error TEXT,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS mcp_tools (
  server_id TEXT NOT NULL, name TEXT NOT NULL, description TEXT, schema TEXT,
  PRIMARY KEY (server_id, name)
);
CREATE TABLE IF NOT EXISTS skills (
  id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, description TEXT NOT NULL, language TEXT NOT NULL,
  code TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS goals (
  id TEXT PRIMARY KEY, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'active', progress INTEGER NOT NULL DEFAULT 0,
  milestones TEXT NOT NULL DEFAULT '[]', created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS workflows (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1,
  trigger_kind TEXT NOT NULL, trigger_config TEXT NOT NULL DEFAULT '{}',
  prompt TEXT NOT NULL, session_id TEXT, trigger_state TEXT,
  last_run_at INTEGER, last_status TEXT, last_error TEXT,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS reminders (
  id TEXT PRIMARY KEY, text TEXT NOT NULL, remind_at INTEGER NOT NULL,
  repeat TEXT NOT NULL DEFAULT 'once', session_id TEXT,
  created_at INTEGER NOT NULL, fired_at INTEGER, next_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_reminders_at ON reminders(fired_at, remind_at);
CREATE TABLE IF NOT EXISTS memories (
  id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, text TEXT NOT NULL,
  tags TEXT NOT NULL DEFAULT '', embedding TEXT
);
CREATE TABLE IF NOT EXISTS spaces (
  id TEXT PRIMARY KEY, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  icon TEXT NOT NULL DEFAULT '📊', html TEXT NOT NULL DEFAULT '', state TEXT NOT NULL DEFAULT '{}',
  share_token TEXT, edit_token TEXT, refresh_minutes INTEGER NOT NULL DEFAULT 0, last_refresh_at INTEGER,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS space_versions (
  id INTEGER PRIMARY KEY AUTOINCREMENT, space_id TEXT NOT NULL,
  title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', icon TEXT NOT NULL DEFAULT '📊',
  html TEXT NOT NULL DEFAULT '', state TEXT NOT NULL DEFAULT '{}',
  author TEXT NOT NULL DEFAULT 'user', created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_space_versions_space ON space_versions(space_id, id DESC);
CREATE TABLE IF NOT EXISTS ideas (
  id TEXT PRIMARY KEY, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'new', source TEXT NOT NULL DEFAULT 'manual',
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS rag_vectors (
  id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, ref TEXT NOT NULL,
  chunk_hash TEXT NOT NULL, text TEXT NOT NULL, embedding TEXT NOT NULL,
  updated_at INTEGER NOT NULL, UNIQUE(kind, ref, chunk_hash)
);
CREATE INDEX IF NOT EXISTS idx_rag_vectors_kind_ref ON rag_vectors(kind, ref);
"#,
        )
        .map_err(|e| format!("SQLite init : {e}"))?;
        // Migrations (PRAGMA user_version).
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap_or(0);
        if version < 1 {
            let has_ok = conn
                .prepare("PRAGMA table_info(messages)")
                .ok()
                .and_then(|mut s| {
                    let rows = s.query_map([], |r| r.get::<_, String>(1)).ok()?;
                    Some(rows.filter_map(|x| x.ok()).any(|c| c == "ok"))
                })
                .unwrap_or(false);
            if !has_ok {
                let _ = conn.execute("ALTER TABLE messages ADD COLUMN ok INTEGER", []);
            }
            let _ = conn.execute_batch("PRAGMA user_version = 1;");
        }
        if version < 2 {
            let has_tokens = conn
                .prepare("PRAGMA table_info(runs)")
                .ok()
                .and_then(|mut s| {
                    let rows = s.query_map([], |r| r.get::<_, String>(1)).ok()?;
                    Some(rows.filter_map(|x| x.ok()).any(|c| c == "tokens"))
                })
                .unwrap_or(false);
            if !has_tokens {
                let _ = conn.execute(
                    "ALTER TABLE runs ADD COLUMN tokens INTEGER NOT NULL DEFAULT 0",
                    [],
                );
            }
            let _ = conn.execute_batch("PRAGMA user_version = 2;");
        }
        if version < 3 {
            // Spaces and ideas tables are created above via CREATE TABLE IF NOT EXISTS.
            let _ = conn.execute_batch("PRAGMA user_version = 3;");
        }
        if version < 4 {
            let has_effort = conn
                .prepare("PRAGMA table_info(runs)")
                .ok()
                .and_then(|mut s| {
                    let rows = s.query_map([], |r| r.get::<_, String>(1)).ok()?;
                    Some(rows.filter_map(|x| x.ok()).any(|c| c == "reasoning_effort"))
                })
                .unwrap_or(false);
            if !has_effort {
                let _ = conn.execute("ALTER TABLE runs ADD COLUMN reasoning_effort TEXT", []);
            }
            let _ = conn.execute_batch("PRAGMA user_version = 4;");
        }
        if version < 5 {
            let cols: Vec<String> = conn
                .prepare("PRAGMA table_info(sessions)")
                .ok()
                .and_then(|mut s| {
                    let rows = s.query_map([], |r| r.get::<_, String>(1)).ok()?;
                    Some(rows.filter_map(|x| x.ok()).collect())
                })
                .unwrap_or_default();
            if !cols.iter().any(|c| c == "parent_id") {
                let _ = conn.execute("ALTER TABLE sessions ADD COLUMN parent_id TEXT", []);
            }
            if !cols.iter().any(|c| c == "kind") {
                let _ = conn.execute(
                    "ALTER TABLE sessions ADD COLUMN kind TEXT NOT NULL DEFAULT 'main'",
                    [],
                );
            }
            let _ = conn.execute_batch("PRAGMA user_version = 5;");
        }
        if version < 6 {
            let cols: Vec<String> = conn
                .prepare("PRAGMA table_info(spaces)")
                .ok()
                .and_then(|mut s| {
                    let rows = s.query_map([], |r| r.get::<_, String>(1)).ok()?;
                    Some(rows.filter_map(|x| x.ok()).collect())
                })
                .unwrap_or_default();
            if !cols.iter().any(|c| c == "share_token") {
                let _ = conn.execute("ALTER TABLE spaces ADD COLUMN share_token TEXT", []);
            }
            if !cols.iter().any(|c| c == "refresh_minutes") {
                let _ = conn.execute(
                    "ALTER TABLE spaces ADD COLUMN refresh_minutes INTEGER NOT NULL DEFAULT 0",
                    [],
                );
            }
            if !cols.iter().any(|c| c == "last_refresh_at") {
                let _ = conn.execute("ALTER TABLE spaces ADD COLUMN last_refresh_at INTEGER", []);
            }
            let _ = conn.execute_batch("PRAGMA user_version = 6;");
        }
        if version < 7 {
            let has_edit = conn
                .prepare("PRAGMA table_info(spaces)")
                .ok()
                .and_then(|mut s| {
                    let rows = s.query_map([], |r| r.get::<_, String>(1)).ok()?;
                    Some(rows.filter_map(|x| x.ok()).any(|c| c == "edit_token"))
                })
                .unwrap_or(false);
            if !has_edit {
                let _ = conn.execute("ALTER TABLE spaces ADD COLUMN edit_token TEXT", []);
            }
            let _ = conn.execute_batch("PRAGMA user_version = 7;");
        }
        if version < 8 {
            let audit_cols: Vec<String> = conn
                .prepare("PRAGMA table_info(audit)")
                .ok()
                .and_then(|mut s| {
                    let rows = s.query_map([], |r| r.get::<_, String>(1)).ok()?;
                    Some(rows.filter_map(|x| x.ok()).collect())
                })
                .unwrap_or_default();
            if !audit_cols.iter().any(|c| c == "prev_hash") {
                let _ = conn.execute("ALTER TABLE audit ADD COLUMN prev_hash TEXT", []);
            }
            if !audit_cols.iter().any(|c| c == "hash") {
                let _ = conn.execute("ALTER TABLE audit ADD COLUMN hash TEXT", []);
            }
            let session_cols: Vec<String> = conn
                .prepare("PRAGMA table_info(sessions)")
                .ok()
                .and_then(|mut s| {
                    let rows = s.query_map([], |r| r.get::<_, String>(1)).ok()?;
                    Some(rows.filter_map(|x| x.ok()).collect())
                })
                .unwrap_or_default();
            if !session_cols.iter().any(|c| c == "project") {
                let _ = conn.execute(
                    "ALTER TABLE sessions ADD COLUMN project TEXT NOT NULL DEFAULT ''",
                    [],
                );
            }
            if !session_cols.iter().any(|c| c == "tags") {
                let _ = conn.execute(
                    "ALTER TABLE sessions ADD COLUMN tags TEXT NOT NULL DEFAULT ''",
                    [],
                );
            }
            let _ = conn.execute_batch(
                r#"
CREATE TABLE IF NOT EXISTS usage (
  id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, run_id TEXT,
  provider_id TEXT, model TEXT, kind TEXT NOT NULL DEFAULT 'run',
  prompt_tokens INTEGER NOT NULL DEFAULT 0, completion_tokens INTEGER NOT NULL DEFAULT 0,
  total_tokens INTEGER NOT NULL DEFAULT 0, cost_usd REAL NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_usage_ts ON usage(ts DESC);
CREATE TABLE IF NOT EXISTS search_dirty (k INTEGER PRIMARY KEY CHECK (k = 1), dirty INTEGER NOT NULL DEFAULT 1);
INSERT OR IGNORE INTO search_dirty(k, dirty) VALUES (1, 1);
CREATE TABLE IF NOT EXISTS projects (
  id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, color TEXT NOT NULL DEFAULT '',
  description TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE VIRTUAL TABLE IF NOT EXISTS search_fts USING fts5(kind UNINDEXED, ref UNINDEXED, title, body, tokenize='unicode61 remove_diacritics 2');
CREATE TRIGGER IF NOT EXISTS trg_fts_sessions_ai AFTER INSERT ON sessions BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_sessions_au AFTER UPDATE ON sessions BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_sessions_ad AFTER DELETE ON sessions BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_messages_ai AFTER INSERT ON messages BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_messages_au AFTER UPDATE ON messages BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_messages_ad AFTER DELETE ON messages BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_memories_ai AFTER INSERT ON memories BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_memories_au AFTER UPDATE ON memories BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_memories_ad AFTER DELETE ON memories BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_spaces_ai AFTER INSERT ON spaces BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_spaces_au AFTER UPDATE ON spaces BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_spaces_ad AFTER DELETE ON spaces BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_goals_ai AFTER INSERT ON goals BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_goals_au AFTER UPDATE ON goals BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_goals_ad AFTER DELETE ON goals BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_workflows_ai AFTER INSERT ON workflows BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_workflows_au AFTER UPDATE ON workflows BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_workflows_ad AFTER DELETE ON workflows BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_audit_ai AFTER INSERT ON audit BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_audit_au AFTER UPDATE ON audit BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
CREATE TRIGGER IF NOT EXISTS trg_fts_audit_ad AFTER DELETE ON audit BEGIN UPDATE search_dirty SET dirty=1 WHERE k=1; END;
"#,
            );
            // Backfill the HMAC chain over existing audit rows (legacy rows had no hash).
            let _ = audit_rechain(&conn);
            let _ = conn.execute_batch("PRAGMA user_version = 8;");
        }
        if version < 9 {
            let has_checkpoint = conn
                .prepare("PRAGMA table_info(runs)")
                .ok()
                .and_then(|mut s| {
                    let rows = s.query_map([], |r| r.get::<_, String>(1)).ok()?;
                    Some(rows.filter_map(|x| x.ok()).any(|c| c == "checkpoint"))
                })
                .unwrap_or(false);
            if !has_checkpoint {
                let _ = conn.execute("ALTER TABLE runs ADD COLUMN checkpoint TEXT", []);
            }
            let _ = conn.execute_batch("PRAGMA user_version = 9;");
        }
        if version < 10 {
            // Performance (0.47): indexes for the hottest lookups (runs by session, usage and audit by run,
            // recent sessions). CREATE INDEX IF NOT EXISTS keeps the migration idempotent.
            let _ = conn.execute_batch(
                "CREATE INDEX IF NOT EXISTS idx_runs_session ON runs(session_id, created_at DESC);
                 CREATE INDEX IF NOT EXISTS idx_usage_run ON usage(run_id);
                 CREATE INDEX IF NOT EXISTS idx_audit_run ON audit(run_id);
                 CREATE INDEX IF NOT EXISTS idx_sessions_updated ON sessions(updated_at DESC);
                 PRAGMA user_version = 10;",
            );
        }
        if version < 11 {
            // 0.51 — objectifs DAG (tâches + orchestration) et capacités Sentinel.
            let goal_cols: Vec<String> = conn
                .prepare("PRAGMA table_info(goals)")
                .ok()
                .and_then(|mut s| {
                    let rows = s.query_map([], |r| r.get::<_, String>(1)).ok()?;
                    Some(rows.filter_map(|x| x.ok()).collect())
                })
                .unwrap_or_default();
            if !goal_cols.iter().any(|c| c == "autonomy") {
                let _ = conn.execute(
                    "ALTER TABLE goals ADD COLUMN autonomy TEXT NOT NULL DEFAULT 'manual'",
                    [],
                );
            }
            if !goal_cols.iter().any(|c| c == "orchestrating") {
                let _ = conn.execute(
                    "ALTER TABLE goals ADD COLUMN orchestrating INTEGER NOT NULL DEFAULT 0",
                    [],
                );
            }
            let _ = conn.execute_batch(
                r#"
CREATE TABLE IF NOT EXISTS goal_tasks (
  id TEXT PRIMARY KEY, goal_id TEXT NOT NULL, title TEXT NOT NULL, prompt TEXT NOT NULL DEFAULT '',
  depends_on TEXT NOT NULL DEFAULT '[]', status TEXT NOT NULL DEFAULT 'todo',
  run_id TEXT, session_id TEXT, result TEXT, error TEXT, position INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_goal_tasks_goal ON goal_tasks(goal_id, position);
CREATE TABLE IF NOT EXISTS capabilities (
  id TEXT PRIMARY KEY, tool TEXT NOT NULL, site TEXT NOT NULL DEFAULT '', label TEXT NOT NULL DEFAULT '',
  max_uses INTEGER NOT NULL DEFAULT 0, used INTEGER NOT NULL DEFAULT 0, expires_at INTEGER,
  revoked_at INTEGER, created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_capabilities_tool ON capabilities(tool, revoked_at);
PRAGMA user_version = 11;
"#,
            );
        }
        if version < 12 {
            // 0.52 — compétences V2 : activation, source, statistiques d'usage et version.
            let skill_cols: Vec<String> = conn
                .prepare("PRAGMA table_info(skills)")
                .ok()
                .and_then(|mut s| {
                    let rows = s.query_map([], |r| r.get::<_, String>(1)).ok()?;
                    Some(rows.filter_map(|x| x.ok()).collect())
                })
                .unwrap_or_default();
            for (col, ddl) in [
                ("enabled", "INTEGER NOT NULL DEFAULT 1"),
                ("source", "TEXT NOT NULL DEFAULT 'manual'"),
                ("source_run_id", "TEXT"),
                ("usage_count", "INTEGER NOT NULL DEFAULT 0"),
                ("success_count", "INTEGER NOT NULL DEFAULT 0"),
                ("failure_count", "INTEGER NOT NULL DEFAULT 0"),
                ("last_used_at", "INTEGER"),
                ("version", "INTEGER NOT NULL DEFAULT 1"),
            ] {
                if !skill_cols.iter().any(|c| c == col) {
                    let _ = conn.execute(&format!("ALTER TABLE skills ADD COLUMN {col} {ddl}"), []);
                }
            }
            let _ = conn.execute_batch("PRAGMA user_version = 12;");
        }
        if version < 13 {
            // 0.53 — profils d'agents spécialisés, affectation des tâches DAG et runs.
            let _ = conn.execute_batch(
                r#"
CREATE TABLE IF NOT EXISTS agent_profiles (
  id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, role TEXT NOT NULL DEFAULT '',
  instructions TEXT NOT NULL DEFAULT '', provider_id TEXT, model TEXT,
  tools TEXT NOT NULL DEFAULT '[]', max_steps INTEGER NOT NULL DEFAULT 12,
  color TEXT NOT NULL DEFAULT '#7c6cff', enabled INTEGER NOT NULL DEFAULT 1,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_agent_profiles_enabled ON agent_profiles(enabled);
"#,
            );
            for (table, col, ddl) in [
                ("goal_tasks", "agent_id", "TEXT"),
                ("runs", "agent_id", "TEXT"),
            ] {
                let cols: Vec<String> = conn
                    .prepare(&format!("PRAGMA table_info({table})"))
                    .ok()
                    .and_then(|mut s| {
                        let rows = s.query_map([], |r| r.get::<_, String>(1)).ok()?;
                        Some(rows.filter_map(|x| x.ok()).collect())
                    })
                    .unwrap_or_default();
                if !cols.iter().any(|c| c == col) {
                    let _ =
                        conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {col} {ddl}"), []);
                }
            }
            let _ = conn.execute_batch("PRAGMA user_version = 13;");
        }
        if version < 14 {
            // 0.54 — évaluations de l'agent : scénarios, résultats, rejeu.
            let _ = conn.execute_batch(
                r#"
CREATE TABLE IF NOT EXISTS eval_cases (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, prompt TEXT NOT NULL,
  expect_tools TEXT NOT NULL DEFAULT '[]', forbid_tools TEXT NOT NULL DEFAULT '[]',
  expect_text TEXT NOT NULL DEFAULT '', profile_id TEXT, provider_id TEXT, model TEXT,
  enabled INTEGER NOT NULL DEFAULT 1, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS eval_results (
  id TEXT PRIMARY KEY, case_id TEXT, case_name TEXT NOT NULL DEFAULT '', run_id TEXT, session_id TEXT,
  profile_id TEXT, provider_id TEXT, model TEXT, status TEXT NOT NULL DEFAULT 'running',
  passed INTEGER NOT NULL DEFAULT 0, checks TEXT NOT NULL DEFAULT '[]', error TEXT,
  tokens INTEGER NOT NULL DEFAULT 0, cost_usd REAL NOT NULL DEFAULT 0, duration_ms INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, ended_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_eval_results_created ON eval_results(created_at DESC);
PRAGMA user_version = 14;
"#,
            );
        }
        // One-time migration of the old default agent limits (12 steps / 60k tokens) to the new defaults.
        let limits_migrated: Option<String> = conn
            .query_row(
                "SELECT value FROM kv WHERE key='migration:agentLimitsV2'",
                [],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        if limits_migrated.is_none() {
            let _ = conn.execute(
                "UPDATE kv SET value='30' WHERE key='maxSteps' AND value='12'",
                [],
            );
            let _ = conn.execute(
                "UPDATE kv SET value='120000' WHERE key='maxTokensPerRun' AND value='60000'",
                [],
            );
            let _ = conn.execute(
                "INSERT INTO kv(key,value) VALUES('migration:agentLimitsV2','1') ON CONFLICT(key) DO UPDATE SET value='1'",
                [],
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Some(parent) = self.path.parent() {
                let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
            }
            let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    /// Rotates the SQLCipher database key (PRAGMA rekey). The caller must update the keyring key
    /// and the in-memory cache immediately after this call succeeds.
    pub fn rekey(&self, new_key_hex: &str) -> Result<(), String> {
        let old = current_db_key()?;
        self.rekey_from(&old, new_key_hex)
    }

    pub(crate) fn rekey_from(&self, old_key_hex: &str, new_key_hex: &str) -> Result<(), String> {
        if new_key_hex.len() < 32 || !new_key_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(
                "Nouvelle clé SQLCipher invalide (hexadécimal 32+ caractères attendu).".into(),
            );
        }
        clear_connection_pool(Some(&self.path));
        let conn = Connection::open(&self.path).map_err(|e| format!("SQLite : {e}"))?;
        conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", old_key_hex))
            .map_err(|e| format!("Clé SQLCipher actuelle : {e}"))?;
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|e| format!("Base chiffrée illisible avant rotation : {e}"))?;
        conn.execute_batch(&format!("PRAGMA rekey = \"x'{}'\";", new_key_hex))
            .map_err(|e| format!("Rotation de clé SQLCipher : {e}"))?;
        clear_connection_pool(Some(&self.path));
        Ok(())
    }

    /// Consistent copy of the SQLite database (secrets never live here).
    pub fn backup_to(&self, dest: &std::path::Path) -> Result<(), String> {
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::remove_file(dest);
        let conn = self.conn()?;
        conn.execute(
            "VACUUM INTO ?1",
            params![dest.to_string_lossy().to_string()],
        )
        .map_err(|e| format!("Sauvegarde SQLite : {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dest, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    // ------------------------------------------------------------ kv
    pub fn kv_get(&self, key: &str) -> Option<String> {
        let conn = self.conn().ok()?;
        conn.query_row("SELECT value FROM kv WHERE key = ?1", params![key], |r| {
            r.get::<_, String>(0)
        })
        .ok()
    }

    pub fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute("INSERT INTO kv(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value]).map_err(|e| e.to_string())?;
        Ok(())
    }

    // ------------------------------------------------------------ sessions & messages
    pub fn session_create(&self, title: &str, employee_id: Option<&str>) -> Result<String, String> {
        self.session_create_ex(title, employee_id, None, "main")
    }

    pub fn session_create_ex(
        &self,
        title: &str,
        employee_id: Option<&str>,
        parent_id: Option<&str>,
        kind: &str,
    ) -> Result<String, String> {
        let id = format!("ses_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let now = now_ms();
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO sessions(id,title,employee_id,parent_id,kind,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",
            params![id, title, employee_id, parent_id, kind, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn session_rename(&self, id: &str, title: &str) -> Result<(), String> {
        let title = title.trim();
        if title.is_empty() {
            return Err("Le titre est requis.".into());
        }
        let conn = self.conn()?;
        let n = conn
            .execute(
                "UPDATE sessions SET title=?2, updated_at=?3 WHERE id=?1",
                params![id, title, now_ms()],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("Session introuvable.".into());
        }
        Ok(())
    }

    /// Creates a side chat or a branch from an existing session, copying messages up to `up_to_message_id`.
    pub fn session_fork(
        &self,
        source_id: &str,
        up_to_message_id: Option<i64>,
        kind: &str,
        title: Option<&str>,
    ) -> Result<String, String> {
        let source = self.session_get(source_id).ok_or("Session introuvable.")?;
        let kind = match kind {
            "side" => "side",
            "fork" => "fork",
            _ => "fork",
        };
        let src_title = source["title"].as_str().unwrap_or("Conversation");
        let default_title = if kind == "side" {
            format!("Chat latéral — {src_title}")
        } else {
            format!("Branche — {src_title}")
        };
        let new_title = title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&default_title);
        let new_id = self.session_create_ex(
            new_title,
            source["employeeId"].as_str(),
            Some(source_id),
            kind,
        )?;
        let conn = self.conn()?;
        let _ = conn.execute(
            "UPDATE sessions SET project=(SELECT project FROM sessions WHERE id=?2), tags=(SELECT tags FROM sessions WHERE id=?2) WHERE id=?1",
            params![new_id, source_id],
        );
        if let Some(cutoff) = up_to_message_id {
            conn.execute(
                "INSERT INTO messages(session_id,run_id,role,content,tool_calls,tool_call_id,tool_name,ok,created_at)
                 SELECT ?1,run_id,role,content,tool_calls,tool_call_id,tool_name,ok,created_at FROM messages WHERE session_id=?2 AND id<=?3 ORDER BY id",
                params![new_id, source_id, cutoff],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "INSERT INTO messages(session_id,run_id,role,content,tool_calls,tool_call_id,tool_name,ok,created_at)
                 SELECT ?1,run_id,role,content,tool_calls,tool_call_id,tool_name,ok,created_at FROM messages WHERE session_id=?2 ORDER BY id",
                params![new_id, source_id],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(new_id)
    }

    pub fn session_touch(&self, id: &str, title: Option<&str>) -> Result<(), String> {
        let conn = self.conn()?;
        match title {
            Some(t) if !t.trim().is_empty() => {
                conn.execute("UPDATE sessions SET updated_at=?2, title=CASE WHEN title='' OR title='Nouvelle conversation' THEN ?3 ELSE title END WHERE id=?1", params![id, now_ms(), t]).map_err(|e| e.to_string())?;
            }
            _ => {
                conn.execute(
                    "UPDATE sessions SET updated_at=?2 WHERE id=?1",
                    params![id, now_ms()],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    pub fn session_get(&self, id: &str) -> Option<Value> {
        let conn = self.conn().ok()?;
        conn.query_row("SELECT id,title,employee_id,provider_id,model,created_at,updated_at,parent_id,kind,project,tags FROM sessions WHERE id=?1", params![id], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?,
                "employeeId": r.get::<_, Option<String>>(2)?, "providerId": r.get::<_, Option<String>>(3)?,
                "model": r.get::<_, Option<String>>(4)?, "createdAt": r.get::<_, i64>(5)?, "updatedAt": r.get::<_, i64>(6)?,
                "parentId": r.get::<_, Option<String>>(7)?, "kind": r.get::<_, String>(8)?,
                "project": r.get::<_, Option<String>>(9)?.unwrap_or_default(),
                "tags": r.get::<_, Option<String>>(10)?.unwrap_or_default()
            }))
        }).ok()
    }

    pub fn sessions_list(&self, limit: i64) -> Result<Vec<Value>, String> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT s.id,s.title,s.employee_id,s.created_at,s.updated_at,(SELECT COUNT(*) FROM messages m WHERE m.session_id=s.id) AS n,s.parent_id,s.kind,s.project,s.tags FROM sessions s ORDER BY s.updated_at DESC LIMIT ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit.clamp(1, 200)], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?,
                    "employeeId": r.get::<_, Option<String>>(2)?, "createdAt": r.get::<_, i64>(3)?,
                    "updatedAt": r.get::<_, i64>(4)?, "messageCount": r.get::<_, i64>(5)?,
                    "parentId": r.get::<_, Option<String>>(6)?, "kind": r.get::<_, String>(7)?,
                    "project": r.get::<_, Option<String>>(8)?.unwrap_or_default(),
                    "tags": r.get::<_, Option<String>>(9)?.unwrap_or_default()
                }))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(|x| x.ok()).collect())
    }

    pub fn session_set_meta(&self, id: &str, project: &str, tags: &str) -> Result<(), String> {
        let conn = self.conn()?;
        let project = project.trim().chars().take(120).collect::<String>();
        let tags = tags.trim().chars().take(400).collect::<String>();
        let n = conn
            .execute(
                "UPDATE sessions SET project=?2, tags=?3, updated_at=?4 WHERE id=?1",
                params![id, project, tags, now_ms()],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("Session introuvable.".into());
        }
        Ok(())
    }

    pub fn session_projects(&self) -> Vec<String> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare("SELECT DISTINCT project FROM sessions WHERE project != '' ORDER BY project COLLATE NOCASE") else { return Vec::new() };
        let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) else {
            return Vec::new();
        };
        rows.filter_map(|x| x.ok()).collect()
    }

    pub fn session_delete(&self, id: &str) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM messages WHERE session_id=?1", params![id])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM runs WHERE session_id=?1", params![id])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM sessions WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn message_add(
        &self,
        session_id: &str,
        run_id: Option<&str>,
        role: &str,
        content: &str,
        tool_calls: Option<&Value>,
        tool_call_id: Option<&str>,
        tool_name: Option<&str>,
    ) -> Result<i64, String> {
        self.message_add_status(
            session_id,
            run_id,
            role,
            content,
            tool_calls,
            tool_call_id,
            tool_name,
            None,
        )
    }

    pub fn message_add_status(
        &self,
        session_id: &str,
        run_id: Option<&str>,
        role: &str,
        content: &str,
        tool_calls: Option<&Value>,
        tool_call_id: Option<&str>,
        tool_name: Option<&str>,
        ok: Option<bool>,
    ) -> Result<i64, String> {
        let conn = self.conn()?;
        let tc = tool_calls.map(sv);
        conn.execute(
            "INSERT INTO messages(session_id,run_id,role,content,tool_calls,tool_call_id,tool_name,ok,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![session_id, run_id, role, content, tc, tool_call_id, tool_name, ok.map(|b| if b { 1 } else { 0 }), now_ms()],
        )
        .map_err(|e| e.to_string())?;
        Ok(conn.last_insert_rowid())
    }

    pub fn messages_list(
        &self,
        session_id: &str,
        run_id: Option<&str>,
    ) -> Result<Vec<Value>, String> {
        let conn = self.conn()?;
        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<Value> {
            let tc: Option<String> = r.get(4)?;
            Ok(json!({
                "id": r.get::<_, i64>(0)?, "sessionId": r.get::<_, String>(1)?, "runId": r.get::<_, Option<String>>(2)?,
                "role": r.get::<_, String>(3)?, "content": r.get::<_, String>(5)?,
                "toolCalls": tc.map(parse).unwrap_or(Value::Null), "toolCallId": r.get::<_, Option<String>>(6)?,
                "toolName": r.get::<_, Option<String>>(7)?, "ok": r.get::<_, Option<i64>>(8)?.map(|v| v != 0), "createdAt": r.get::<_, i64>(9)?
            }))
        };
        let mut out = Vec::new();
        if let Some(rid) = run_id {
            let mut stmt = conn.prepare("SELECT id,session_id,run_id,role,tool_calls,content,tool_call_id,tool_name,ok,created_at FROM messages WHERE session_id=?1 AND (run_id=?2 OR run_id IS NULL) ORDER BY id ASC").map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![session_id, rid], map_row)
                .map_err(|e| e.to_string())?;
            for x in rows.flatten() {
                out.push(x);
            }
        } else {
            let mut stmt = conn.prepare("SELECT id,session_id,run_id,role,tool_calls,content,tool_call_id,tool_name,ok,created_at FROM messages WHERE session_id=?1 ORDER BY id ASC").map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![session_id], map_row)
                .map_err(|e| e.to_string())?;
            for x in rows.flatten() {
                out.push(x);
            }
        }
        Ok(out)
    }

    // ------------------------------------------------------------ runs
    pub fn run_create(
        &self,
        session_id: &str,
        goal: &str,
        source: &str,
        provider_id: Option<&str>,
        model: Option<&str>,
        reply_to: Option<&Value>,
        origin: Option<&str>,
        reasoning_effort: Option<&str>,
    ) -> Result<String, String> {
        let id = format!("run_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO runs(id,session_id,goal,status,source,provider_id,model,reply_to,origin,reasoning_effort,created_at) VALUES(?1,?2,?3,'running',?4,?5,?6,?7,?8,?9,?10)",
            params![ id, session_id, goal, source, provider_id, model, reply_to.map(sv), origin, reasoning_effort, now_ms()],
        )
        .map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn run_update(&self, id: &str, fields: &[(&str, Value)]) -> Result<(), String> {
        if fields.is_empty() {
            return Ok(());
        }
        let allowed = [
            "status",
            "plan",
            "result",
            "error",
            "steps",
            "ended_at",
            "provider_id",
            "model",
            "tokens",
            "agent_id",
        ];
        let mut sets = Vec::new();
        let mut vals: Vec<rusqlite::types::Value> = Vec::new();
        for (k, v) in fields {
            if !allowed.contains(k) {
                continue;
            }
            sets.push(format!("{k}=?"));
            vals.push(match v {
                Value::Null => rusqlite::types::Value::Null,
                Value::Number(n) => rusqlite::types::Value::Integer(n.as_i64().unwrap_or(0)),
                Value::String(s) => rusqlite::types::Value::Text(s.clone()),
                other => rusqlite::types::Value::Text(other.to_string()),
            });
        }
        if sets.is_empty() {
            return Ok(());
        }
        vals.push(rusqlite::types::Value::Text(id.to_string()));
        let sql = format!("UPDATE runs SET {} WHERE id=?", sets.join(", "));
        let conn = self.conn()?;
        conn.execute(&sql, rusqlite::params_from_iter(vals))
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn run_cancel(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn()?;
        let n = conn.execute("UPDATE runs SET status='cancelled', ended_at=?2 WHERE id=?1 AND status IN ('running','queued')", params![id, now_ms()]).map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn run_cancelled(&self, id: &str) -> bool {
        let Ok(conn) = self.conn() else { return false };
        let st: Option<String> = conn
            .query_row("SELECT status FROM runs WHERE id=?1", params![id], |r| {
                r.get(0)
            })
            .optional()
            .ok()
            .flatten();
        st.as_deref() == Some("cancelled")
    }

    pub fn run_get(&self, id: &str) -> Option<Value> {
        let conn = self.conn().ok()?;
        conn.query_row("SELECT id,session_id,goal,status,source,provider_id,model,reply_to,origin,plan,result,error,steps,tokens,created_at,ended_at,reasoning_effort,(checkpoint IS NOT NULL),agent_id FROM runs WHERE id=?1", params![id], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "sessionId": r.get::<_, String>(1)?, "goal": r.get::<_, String>(2)?,
                "status": r.get::<_, String>(3)?, "source": r.get::<_, String>(4)?,
                "providerId": r.get::<_, Option<String>>(5)?, "model": r.get::<_, Option<String>>(6)?,
                "replyTo": r.get::<_, Option<String>>(7)?.map(parse).unwrap_or(Value::Null),
                "origin": r.get::<_, Option<String>>(8)?, "plan": r.get::<_, Option<String>>(9)?.map(parse).unwrap_or(Value::Null),
                "result": r.get::<_, Option<String>>(10)?, "error": r.get::<_, Option<String>>(11)?,
                "steps": r.get::<_, i64>(12)?, "tokens": r.get::<_, i64>(13)?, "createdAt": r.get::<_, i64>(14)?, "endedAt": r.get::<_, Option<i64>>(15)?,
                "reasoningEffort": r.get::<_, Option<String>>(16)?,
                "hasCheckpoint": r.get::<_, i64>(17)? != 0,
                "agentId": r.get::<_, Option<String>>(18)?
            }))
        }).optional().ok().flatten()
    }

    pub fn run_checkpoint_set(&self, id: &str, checkpoint: &Value) -> Result<(), String> {
        let conn = self.conn()?;
        let raw = serde_json::to_string(checkpoint).map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE runs SET checkpoint=?2 WHERE id=?1",
            params![id, raw],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn run_checkpoint_get(&self, id: &str) -> Option<Value> {
        let conn = self.conn().ok()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT checkpoint FROM runs WHERE id=?1",
                params![id],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        raw.and_then(|s| serde_json::from_str(&s).ok())
    }

    pub fn run_checkpoint_clear(&self, id: &str) {
        if let Ok(conn) = self.conn() {
            let _ = conn.execute("UPDATE runs SET checkpoint=NULL WHERE id=?1", params![id]);
        }
    }

    pub fn runs_list(
        &self,
        session_id: Option<&str>,
        limit: i64,
        active_only: bool,
    ) -> Result<Vec<Value>, String> {
        let conn = self.conn()?;
        let limit = limit.clamp(1, 200);
        let mut stmt = conn
            .prepare("SELECT id,session_id,goal,status,source,provider_id,model,origin,plan,result,error,steps,tokens,created_at,ended_at,reasoning_effort,agent_id FROM runs WHERE (?1 IS NULL OR session_id=?1) AND (?2=0 OR status='running') ORDER BY created_at DESC LIMIT ?3")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![session_id, if active_only { 1 } else { 0 }, limit], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "sessionId": r.get::<_, String>(1)?, "goal": r.get::<_, String>(2)?,
                    "status": r.get::<_, String>(3)?, "source": r.get::<_, String>(4)?,
                    "providerId": r.get::<_, Option<String>>(5)?, "model": r.get::<_, Option<String>>(6)?,
                    "origin": r.get::<_, Option<String>>(7)?, "plan": r.get::<_, Option<String>>(8)?.map(parse).unwrap_or(Value::Null),
                    "result": r.get::<_, Option<String>>(9)?, "error": r.get::<_, Option<String>>(10)?,
                    "steps": r.get::<_, i64>(11)?, "tokens": r.get::<_, i64>(12)?, "createdAt": r.get::<_, i64>(13)?, "endedAt": r.get::<_, Option<i64>>(14)?,
                    "reasoningEffort": r.get::<_, Option<String>>(15)?,
                    "agentId": r.get::<_, Option<String>>(16)?
                }))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(|x| x.ok()).collect())
    }

    // ------------------------------------------------------------ audit
    pub fn audit_add(
        &self,
        run_id: Option<&str>,
        session_id: Option<&str>,
        kind: &str,
        tool: Option<&str>,
        arguments: Option<&Value>,
        decision: Option<&str>,
        status: &str,
        result: Option<&str>,
        duration_ms: Option<i64>,
    ) {
        let Ok(mut conn) = self.conn() else { return };
        let ts = now_ms();
        let args_json = arguments.map(|a| sv(&redact_args(a)));
        let result_text = result.map(|r| r.chars().take(4000).collect::<String>());
        // Serialize chain extension across threads/processes: BEGIN IMMEDIATE guarantees the
        // previous hash read and the new row insert/update are atomic (no forked audit chain).
        let Ok(tx) = conn.transaction_with_behavior(TransactionBehavior::Immediate) else {
            return;
        };
        let prev: String = tx
            .query_row(
                "SELECT COALESCE(hash, 'GENESIS') FROM audit ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
            .filter(|s: &String| !s.is_empty())
            .unwrap_or_else(|| "GENESIS".to_string());
        if tx
            .execute(
                "INSERT INTO audit(ts,run_id,session_id,kind,tool,arguments,decision,status,result,duration_ms,prev_hash) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![ts, run_id, session_id, kind, tool, args_json, decision, status, result_text, duration_ms, prev],
            )
            .is_ok()
        {
            let id = tx.last_insert_rowid();
            let hash = audit_entry_hash(
                &prev,
                id,
                ts,
                run_id,
                session_id,
                kind,
                tool,
                args_json.as_deref(),
                decision,
                status,
                result_text.as_deref(),
                duration_ms,
            );
            let _ = tx.execute(
                "UPDATE audit SET hash=?2 WHERE id=?1",
                params![id, hash],
            );
            let _ = tx.commit();
        }
    }

    /// Verifies the HMAC chain of the audit log (detects edits/reordering/forgery without the key).
    pub fn audit_verify(&self) -> Result<Value, String> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id,ts,run_id,session_id,kind,tool,arguments,decision,status,result,duration_ms,prev_hash,hash FROM audit ORDER BY id ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, Option<String>>(9)?,
                    r.get::<_, Option<i64>>(10)?,
                    r.get::<_, Option<String>>(11)?,
                    r.get::<_, Option<String>>(12)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut prev = "GENESIS".to_string();
        let mut checked = 0i64;
        for row in rows.flatten() {
            let (
                id,
                ts,
                run_id,
                session_id,
                kind,
                tool,
                args,
                decision,
                status,
                result,
                duration_ms,
                stored_prev,
                stored_hash,
            ) = row;
            checked += 1;
            let expected = audit_entry_hash(
                &prev,
                id,
                ts,
                run_id.as_deref(),
                session_id.as_deref(),
                &kind,
                tool.as_deref(),
                args.as_deref(),
                decision.as_deref(),
                &status,
                result.as_deref(),
                duration_ms,
            );
            if stored_prev.as_deref() != Some(prev.as_str())
                || stored_hash.as_deref() != Some(expected.as_str())
            {
                return Ok(json!({
                    "ok": false, "checked": checked, "brokenId": id,
                    "reason": "Entrée d'audit modifiée, supprimée ou réordonnée (chaîne HMAC invalide)."
                }));
            }
            prev = expected;
        }
        Ok(json!({"ok": true, "checked": checked, "brokenId": Value::Null}))
    }

    /// Returns the current head of the audit chain (count, last id, timestamp, hash).
    pub fn audit_head(&self) -> Result<Value, String> {
        let conn = self.conn()?;
        let count: i64 = conn
            .query_row("SELECT count(*) FROM audit", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let last: Option<(i64, i64, String)> = conn
            .query_row(
                "SELECT id, ts, COALESCE(hash,'') FROM audit ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(match last {
            Some((id, ts, hash)) => {
                json!({"count": count, "lastId": id, "lastTs": ts, "lastHash": hash})
            }
            None => json!({"count": 0, "lastId": 0, "lastTs": 0, "lastHash": "GENESIS"}),
        })
    }

    fn checkpoint_hmac(created_at: i64, count: i64, last_id: i64, last_hash: &str) -> String {
        let payload =
            format!("wroom-audit-checkpoint-v1|{created_at}|{count}|{last_id}|{last_hash}");
        crate::api_server::hmac_sha256_hex(&audit_signing_key(), payload.as_bytes())
    }

    /// Writes a signed external-anchoring checkpoint of the audit chain to
    /// `data_dir/audit-checkpoints/`. The file can be copied off-machine and verified later.
    pub fn audit_checkpoint(&self, data_dir: &std::path::Path) -> Result<Value, String> {
        let verified = self.audit_verify()?;
        if verified["ok"].as_bool() != Some(true) {
            return Err("Chaîne d'audit invalide : impossible de créer un point d'ancrage.".into());
        }
        let head = self.audit_head()?;
        let created_at = now_ms();
        let count = head["count"].as_i64().unwrap_or(0);
        let last_id = head["lastId"].as_i64().unwrap_or(0);
        let last_hash = head["lastHash"].as_str().unwrap_or("GENESIS").to_string();
        let hmac = Self::checkpoint_hmac(created_at, count, last_id, &last_hash);
        let dir = data_dir.join("audit-checkpoints");
        std::fs::create_dir_all(&dir).map_err(|e| format!("Dossier points d'ancrage : {e}"))?;
        let path = dir.join(format!("audit-checkpoint-{created_at}.json"));
        let body = json!({
            "version": 1,
            "createdAt": created_at,
            "count": count,
            "lastId": last_id,
            "lastHash": last_hash,
            "hmac": hmac
        });
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&body).unwrap_or_default(),
        )
        .map_err(|e| format!("Écriture point d'ancrage : {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(json!({
            "path": path.to_string_lossy(),
            "createdAt": created_at,
            "count": count,
            "lastId": last_id,
            "lastHash": last_hash,
            "hmac": hmac
        }))
    }

    /// Verifies an external checkpoint file and, when the referenced entry still exists,
    /// checks that it matches the current audit chain.
    pub fn audit_checkpoint_verify(&self, path: &std::path::Path) -> Result<Value, String> {
        let raw =
            std::fs::read_to_string(path).map_err(|e| format!("Lecture point d'ancrage : {e}"))?;
        let v: Value =
            serde_json::from_str(&raw).map_err(|e| format!("Point d'ancrage invalide : {e}"))?;
        if v["version"].as_i64() != Some(1) {
            return Ok(
                json!({"ok": false, "reason": "Version de point d'ancrage non prise en charge."}),
            );
        }
        let created_at = v["createdAt"].as_i64().unwrap_or(0);
        let count = v["count"].as_i64().unwrap_or(0);
        let last_id = v["lastId"].as_i64().unwrap_or(0);
        let last_hash = v["lastHash"].as_str().unwrap_or("");
        let stored = v["hmac"].as_str().unwrap_or("");
        let expected = Self::checkpoint_hmac(created_at, count, last_id, last_hash);
        if stored != expected {
            return Ok(
                json!({"ok": false, "reason": "Signature HMAC du point d'ancrage invalide.", "count": count, "lastId": last_id}),
            );
        }
        if last_id > 0 {
            let conn = self.conn()?;
            let chain_hash: Option<String> = conn
                .query_row(
                    "SELECT hash FROM audit WHERE id=?1",
                    params![last_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if chain_hash.as_deref() != Some(last_hash) {
                return Ok(
                    json!({"ok": false, "reason": "L'entrée référencée par le point d'ancrage a été supprimée ou modifiée.", "count": count, "lastId": last_id}),
                );
            }
        }
        Ok(
            json!({"ok": true, "count": count, "lastId": last_id, "createdAt": created_at, "lastHash": last_hash}),
        )
    }

    pub fn audit_list(
        &self,
        limit: i64,
        tool: Option<&str>,
        status: Option<&str>,
    ) -> Result<Vec<Value>, String> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id,ts,run_id,session_id,kind,tool,arguments,decision,status,result,duration_ms FROM audit WHERE (?1 IS NULL OR tool=?1) AND (?2 IS NULL OR status=?2) ORDER BY id DESC LIMIT ?3")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![tool, status, limit.clamp(1, 1000)], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?, "ts": r.get::<_, i64>(1)?, "runId": r.get::<_, Option<String>>(2)?,
                    "sessionId": r.get::<_, Option<String>>(3)?, "kind": r.get::<_, String>(4)?,
                    "tool": r.get::<_, Option<String>>(5)?, "arguments": r.get::<_, Option<String>>(6)?.map(parse).unwrap_or(Value::Null),
                    "decision": r.get::<_, Option<String>>(7)?, "status": r.get::<_, String>(8)?,
                    "result": r.get::<_, Option<String>>(9)?, "durationMs": r.get::<_, Option<i64>>(10)?
                }))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(|x| x.ok()).collect())
    }

    pub fn audit_list_for_run(&self, run_id: &str, limit: i64) -> Result<Vec<Value>, String> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id,ts,run_id,session_id,kind,tool,arguments,decision,status,result,duration_ms FROM audit WHERE run_id=?1 ORDER BY id ASC LIMIT ?2")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![run_id, limit.clamp(1, 500)], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?, "ts": r.get::<_, i64>(1)?, "runId": r.get::<_, Option<String>>(2)?,
                    "sessionId": r.get::<_, Option<String>>(3)?, "kind": r.get::<_, String>(4)?,
                    "tool": r.get::<_, Option<String>>(5)?, "arguments": r.get::<_, Option<String>>(6)?.map(parse).unwrap_or(Value::Null),
                    "decision": r.get::<_, Option<String>>(7)?, "status": r.get::<_, String>(8)?,
                    "result": r.get::<_, Option<String>>(9)?, "durationMs": r.get::<_, Option<i64>>(10)?
                }))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(|x| x.ok()).collect())
    }

    pub fn audit_delete(&self, id: i64) -> Result<bool, String> {
        let conn = self.conn()?;
        let n = conn
            .execute("DELETE FROM audit WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        if n > 0 {
            audit_rechain(&conn)?;
        }
        Ok(n > 0)
    }

    pub fn audit_delete_many(&self, ids: &[i64]) -> Result<usize, String> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut n = 0usize;
        for id in ids {
            n += tx
                .execute("DELETE FROM audit WHERE id=?1", params![id])
                .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        if n > 0 {
            audit_rechain(&conn)?;
        }
        Ok(n)
    }

    pub fn audit_clear_all(&self) -> Result<usize, String> {
        let conn = self.conn()?;
        let n = conn
            .execute("DELETE FROM audit", [])
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn audit_counts(&self) -> Value {
        let Ok(conn) = self.conn() else {
            return json!({});
        };
        let mut out = serde_json::Map::new();
        if let Ok(mut stmt) = conn.prepare("SELECT status, COUNT(*) FROM audit GROUP BY status") {
            if let Ok(rows) =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            {
                for (k, v) in rows.flatten() {
                    out.insert(k, json!(v));
                }
            }
        }
        json!(out)
    }

    // ------------------------------------------------------------ policies
    #[allow(dead_code)]
    pub fn policies_all(&self) -> Vec<(String, String)> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare("SELECT tool,policy FROM tool_policies") else {
            return Vec::new();
        };
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .ok();
        rows.map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn policy_get(&self, tool: &str) -> Option<String> {
        let conn = self.conn().ok()?;
        conn.query_row(
            "SELECT policy FROM tool_policies WHERE tool=?1",
            params![tool],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn policy_set(&self, tool: &str, policy: &str) -> Result<(), String> {
        let conn = self.conn()?;
        if policy == "default" {
            conn.execute("DELETE FROM tool_policies WHERE tool=?1", params![tool])
                .map_err(|e| e.to_string())?;
        } else {
            conn.execute("INSERT INTO tool_policies(tool,policy) VALUES(?1,?2) ON CONFLICT(tool) DO UPDATE SET policy=excluded.policy", params![tool, policy]).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ connectors
    pub fn connectors_list(&self, enabled_only: bool) -> Result<Vec<Value>, String> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id,kind,label,config,enabled,last_check,last_error,created_at,updated_at FROM connectors WHERE (?1=0 OR enabled=1) ORDER BY created_at ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![if enabled_only { 1 } else { 0 }], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "kind": r.get::<_, String>(1)?, "label": r.get::<_, String>(2)?,
                    "config": parse(r.get::<_, String>(3)?), "enabled": r.get::<_, i64>(4)? != 0,
                    "lastCheck": r.get::<_, Option<i64>>(5)?, "lastError": r.get::<_, Option<String>>(6)?,
                    "createdAt": r.get::<_, i64>(7)?, "updatedAt": r.get::<_, i64>(8)?
                }))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(|x| x.ok()).collect())
    }

    pub fn connector_get(&self, id: &str) -> Option<Value> {
        let conn = self.conn().ok()?;
        conn.query_row("SELECT id,kind,label,config,enabled,last_check,last_error FROM connectors WHERE id=?1", params![id], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "kind": r.get::<_, String>(1)?, "label": r.get::<_, String>(2)?,
                "config": parse(r.get::<_, String>(3)?), "enabled": r.get::<_, i64>(4)? != 0,
                "lastCheck": r.get::<_, Option<i64>>(5)?, "lastError": r.get::<_, Option<String>>(6)?
            }))
        }).optional().ok().flatten()
    }

    #[allow(dead_code)]
    pub fn connector_save(
        &self,
        id: Option<&str>,
        kind: &str,
        label: &str,
        config: &Value,
        enabled: bool,
    ) -> Result<String, String> {
        let conn = self.conn()?;
        let now = now_ms();
        let id = match id {
            Some(x) if !x.is_empty() => x.to_string(),
            _ => format!("con_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]),
        };
        conn.execute(
            "INSERT INTO connectors(id,kind,label,config,enabled,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)
             ON CONFLICT(id) DO UPDATE SET kind=excluded.kind,label=excluded.label,config=excluded.config,enabled=excluded.enabled,updated_at=excluded.updated_at",
            params![id, kind, label, sv(config), if enabled { 1 } else { 0 }, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn connector_delete(&self, id: &str) -> Result<(), String> {
        self.conn()?
            .execute("DELETE FROM connectors WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn connector_set_check(&self, id: &str, error: Option<&str>) {
        if let Ok(conn) = self.conn() {
            let _ = conn.execute(
                "UPDATE connectors SET last_check=?2,last_error=?3 WHERE id=?1",
                params![id, now_ms(), error],
            );
        }
    }

    // ------------------------------------------------------------ MCP servers
    pub fn mcp_list(&self) -> Result<Vec<Value>, String> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id,label,transport,url,command,args,env,headers_present,enabled,status,last_error,created_at,updated_at FROM mcp_servers ORDER BY created_at ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "label": r.get::<_, String>(1)?, "transport": r.get::<_, String>(2)?,
                    "url": r.get::<_, Option<String>>(3)?, "command": r.get::<_, Option<String>>(4)?,
                    "args": r.get::<_, Option<String>>(5)?.map(parse).unwrap_or(json!([])),
                    "env": r.get::<_, Option<String>>(6)?.map(parse).unwrap_or(json!({})),
                    "hasHeaders": r.get::<_, i64>(7)? != 0, "enabled": r.get::<_, i64>(8)? != 0,
                    "status": r.get::<_, Option<String>>(9)?, "lastError": r.get::<_, Option<String>>(10)?,
                    "createdAt": r.get::<_, i64>(11)?, "updatedAt": r.get::<_, i64>(12)?
                }))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(|x| x.ok()).collect())
    }

    pub fn mcp_get(&self, id: &str) -> Option<Value> {
        let conn = self.conn().ok()?;
        conn.query_row("SELECT id,label,transport,url,command,args,env,headers_present,enabled FROM mcp_servers WHERE id=?1", params![id], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "label": r.get::<_, String>(1)?, "transport": r.get::<_, String>(2)?,
                "url": r.get::<_, Option<String>>(3)?, "command": r.get::<_, Option<String>>(4)?,
                "args": r.get::<_, Option<String>>(5)?.map(parse).unwrap_or(json!([])),
                "env": r.get::<_, Option<String>>(6)?.map(parse).unwrap_or(json!({})),
                "hasHeaders": r.get::<_, i64>(7)? != 0, "enabled": r.get::<_, i64>(8)? != 0
            }))
        }).optional().ok().flatten()
    }

    pub fn mcp_save(
        &self,
        id: Option<&str>,
        label: &str,
        transport: &str,
        url: Option<&str>,
        command: Option<&str>,
        args: &Value,
        env: &Value,
        headers_present: bool,
        enabled: bool,
    ) -> Result<String, String> {
        let conn = self.conn()?;
        let now = now_ms();
        let id = match id {
            Some(x) if !x.is_empty() => x.to_string(),
            _ => format!("mcp_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]),
        };
        conn.execute(
            "INSERT INTO mcp_servers(id,label,transport,url,command,args,env,headers_present,enabled,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10)
             ON CONFLICT(id) DO UPDATE SET label=excluded.label,transport=excluded.transport,url=excluded.url,command=excluded.command,args=excluded.args,env=excluded.env,headers_present=excluded.headers_present,enabled=excluded.enabled,updated_at=excluded.updated_at",
            params![id, label, transport, url, command, sv(args), sv(env), if headers_present { 1 } else { 0 }, if enabled { 1 } else { 0 }, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn mcp_delete(&self, id: &str) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM mcp_tools WHERE server_id=?1", params![id])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM mcp_servers WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn mcp_set_status(&self, id: &str, status: &str, error: Option<&str>) {
        if let Ok(conn) = self.conn() {
            let _ = conn.execute(
                "UPDATE mcp_servers SET status=?2,last_error=?3 WHERE id=?1",
                params![id, status, error],
            );
        }
    }

    pub fn mcp_tools_replace(
        &self,
        server_id: &str,
        tools: &[(String, String, Value)],
    ) -> Result<(), String> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM mcp_tools WHERE server_id=?1",
            params![server_id],
        )
        .map_err(|e| e.to_string())?;
        for (name, description, schema) in tools {
            tx.execute("INSERT OR REPLACE INTO mcp_tools(server_id,name,description,schema) VALUES(?1,?2,?3,?4)", params![server_id, name, description, sv(schema)]).map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn mcp_tools_all(&self, server_id: &str) -> Vec<(String, String, Value)> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare("SELECT name,COALESCE(description,''),COALESCE(schema,'{}') FROM mcp_tools WHERE server_id=?1") else { return Vec::new() };
        let rows = stmt
            .query_map(params![server_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    parse(r.get::<_, String>(2)?),
                ))
            })
            .ok();
        rows.map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    // ------------------------------------------------------------ évaluations & rejeu
    fn eval_case_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
        Ok(json!({
            "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "prompt": r.get::<_, String>(2)?,
            "expectTools": parse(r.get::<_, String>(3)?), "forbidTools": parse(r.get::<_, String>(4)?),
            "expectText": r.get::<_, String>(5)?,
            "profileId": r.get::<_, Option<String>>(6)?, "providerId": r.get::<_, Option<String>>(7)?,
            "model": r.get::<_, Option<String>>(8)?, "enabled": r.get::<_, i64>(9)? != 0,
            "createdAt": r.get::<_, i64>(10)?, "updatedAt": r.get::<_, i64>(11)?
        }))
    }

    pub fn eval_cases_list(&self) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare("SELECT id,name,prompt,expect_tools,forbid_tools,expect_text,profile_id,provider_id,model,enabled,created_at,updated_at FROM eval_cases ORDER BY created_at DESC") else { return Vec::new(); };
        let rows = stmt.query_map([], Self::eval_case_row).ok();
        rows.map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn eval_case_get(&self, id: &str) -> Option<Value> {
        if id.trim().is_empty() {
            return None;
        }
        let conn = self.conn().ok()?;
        conn.query_row("SELECT id,name,prompt,expect_tools,forbid_tools,expect_text,profile_id,provider_id,model,enabled,created_at,updated_at FROM eval_cases WHERE id=?1", params![id], Self::eval_case_row).optional().ok().flatten()
    }

    pub fn eval_case_save(
        &self,
        id: Option<&str>,
        name: &str,
        prompt: &str,
        expect_tools: &[String],
        forbid_tools: &[String],
        expect_text: &str,
        profile_id: Option<&str>,
        provider_id: Option<&str>,
        model: Option<&str>,
        enabled: bool,
    ) -> Result<String, String> {
        let name = name.trim();
        let prompt = prompt.trim();
        if name.is_empty() || name.chars().count() > 120 {
            return Err("Nom du scénario requis (120 caractères maximum).".into());
        }
        if prompt.is_empty() || prompt.chars().count() > 8000 {
            return Err("Prompt du scénario requis (8000 caractères maximum).".into());
        }
        let clean_list = |list: &[String]| -> Value {
            let mut out: Vec<String> = Vec::new();
            for t in list {
                let t = t.trim();
                if !t.is_empty() && !out.iter().any(|x| x == t) && out.len() < 40 {
                    out.push(t.chars().take(80).collect());
                }
            }
            json!(out)
        };
        let clean_opt = |v: Option<&str>| -> Option<String> {
            v.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(160).collect())
        };
        let expect_text: String = expect_text.trim().chars().take(1000).collect();
        let profile_id = clean_opt(profile_id);
        let provider_id = clean_opt(provider_id);
        let model = clean_opt(model);
        let conn = self.conn()?;
        let now = now_ms();
        if let Some(existing) = id.filter(|s| !s.trim().is_empty()) {
            let n = conn.execute(
                "UPDATE eval_cases SET name=?2, prompt=?3, expect_tools=?4, forbid_tools=?5, expect_text=?6, profile_id=?7, provider_id=?8, model=?9, enabled=?10, updated_at=?11 WHERE id=?1",
                params![existing, name, prompt, sv(&clean_list(expect_tools)), sv(&clean_list(forbid_tools)), expect_text, profile_id, provider_id, model, if enabled { 1 } else { 0 }, now],
            ).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("Scénario d'évaluation introuvable.".into());
            }
            Ok(existing.to_string())
        } else {
            let new_id = format!("eval_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
            conn.execute(
                "INSERT INTO eval_cases(id,name,prompt,expect_tools,forbid_tools,expect_text,profile_id,provider_id,model,enabled,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)",
                params![new_id, name, prompt, sv(&clean_list(expect_tools)), sv(&clean_list(forbid_tools)), expect_text, profile_id, provider_id, model, if enabled { 1 } else { 0 }, now],
            ).map_err(|e| e.to_string())?;
            Ok(new_id)
        }
    }

    pub fn eval_case_delete(&self, id: &str) -> Result<bool, String> {
        let n = self
            .conn()?
            .execute("DELETE FROM eval_cases WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn eval_results_list(&self, limit: i64) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare("SELECT id,case_id,case_name,run_id,session_id,profile_id,provider_id,model,status,checks,passed,error,tokens,cost_usd,duration_ms,created_at,ended_at FROM eval_results ORDER BY created_at DESC LIMIT ?1") else { return Vec::new(); };
        let rows = stmt.query_map(params![limit.clamp(1, 500)], |r| {
            let passed = r.get::<_, i64>(10)? != 0;
            Ok(json!({
                "id": r.get::<_, String>(0)?, "caseId": r.get::<_, Option<String>>(1)?,
                "caseName": r.get::<_, String>(2)?, "runId": r.get::<_, Option<String>>(3)?,
                "sessionId": r.get::<_, Option<String>>(4)?, "profileId": r.get::<_, Option<String>>(5)?,
                "providerId": r.get::<_, Option<String>>(6)?, "model": r.get::<_, Option<String>>(7)?,
                "status": r.get::<_, String>(8)?, "checks": parse(r.get::<_, String>(9)?),
                "passed": passed, "error": r.get::<_, Option<String>>(11)?,
                "tokens": r.get::<_, i64>(12)?, "costUsd": r.get::<_, f64>(13)?,
                "durationMs": r.get::<_, i64>(14)?, "createdAt": r.get::<_, i64>(15)?,
                "endedAt": r.get::<_, Option<i64>>(16)?
            }))
        }).ok();
        rows.map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn eval_result_get(&self, id: &str) -> Option<Value> {
        self.eval_results_list(500)
            .into_iter()
            .find(|r| r["id"].as_str() == Some(id))
    }

    pub fn eval_result_create(
        &self,
        case_id: Option<&str>,
        case_name: &str,
        profile_id: Option<&str>,
        provider_id: Option<&str>,
        model: Option<&str>,
    ) -> Result<String, String> {
        let id = format!("evr_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        self.conn()?.execute(
            "INSERT INTO eval_results(id,case_id,case_name,profile_id,provider_id,model,status,created_at) VALUES(?1,?2,?3,?4,?5,?6,'running',?7)",
            params![id, case_id, case_name, profile_id, provider_id, model, now_ms()],
        ).map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn eval_result_set_run(
        &self,
        id: &str,
        run_id: &str,
        session_id: &str,
    ) -> Result<(), String> {
        self.conn()?
            .execute(
                "UPDATE eval_results SET run_id=?2, session_id=?3 WHERE id=?1",
                params![id, run_id, session_id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn eval_result_finish(
        &self,
        id: &str,
        status: &str,
        passed: bool,
        checks: &Value,
        error: Option<&str>,
        tokens: i64,
        cost_usd: f64,
        duration_ms: i64,
    ) -> Result<(), String> {
        self.conn()?.execute(
            "UPDATE eval_results SET status=?2, passed=?3, checks=?4, error=?5, tokens=?6, cost_usd=?7, duration_ms=?8, ended_at=?9 WHERE id=?1",
            params![id, status, if passed { 1 } else { 0 }, sv(checks), error, tokens, cost_usd, duration_ms, now_ms()],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    // ------------------------------------------------------------ profils d'agents spécialisés
    const AGENT_PROFILE_COLS: &'static str = "id,name,role,instructions,provider_id,model,tools,max_steps,color,enabled,created_at,updated_at";

    fn agent_profile_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
        Ok(json!({
            "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?,
            "role": r.get::<_, String>(2)?, "instructions": r.get::<_, String>(3)?,
            "providerId": r.get::<_, Option<String>>(4)?, "model": r.get::<_, Option<String>>(5)?,
            "tools": parse(r.get::<_, String>(6)?), "maxSteps": r.get::<_, i64>(7)?,
            "color": r.get::<_, String>(8)?, "enabled": r.get::<_, i64>(9)? != 0,
            "createdAt": r.get::<_, i64>(10)?, "updatedAt": r.get::<_, i64>(11)?
        }))
    }

    pub fn agent_profiles_list(&self) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let sql = format!(
            "SELECT {} FROM agent_profiles ORDER BY enabled DESC, name ASC",
            Self::AGENT_PROFILE_COLS
        );
        let Ok(mut stmt) = conn.prepare(&sql) else {
            return Vec::new();
        };
        let rows = stmt.query_map([], Self::agent_profile_row).ok();
        rows.map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn agent_profile_get(&self, id: &str) -> Option<Value> {
        if id.trim().is_empty() {
            return None;
        }
        let conn = self.conn().ok()?;
        let sql = format!(
            "SELECT {} FROM agent_profiles WHERE id=?1",
            Self::AGENT_PROFILE_COLS
        );
        conn.query_row(&sql, params![id], Self::agent_profile_row)
            .optional()
            .ok()
            .flatten()
    }

    pub fn agent_profile_save(
        &self,
        id: Option<&str>,
        name: &str,
        role: &str,
        instructions: &str,
        provider_id: Option<&str>,
        model: Option<&str>,
        tools: &[String],
        max_steps: i64,
        color: &str,
        enabled: bool,
    ) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 {
            return Err("Nom du profil requis (80 caractères maximum).".into());
        }
        let clean_opt = |v: Option<&str>| -> Option<String> {
            v.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(160).collect())
        };
        let provider_id = clean_opt(provider_id);
        let model = clean_opt(model);
        let role = crate::sandbox::truncate_chars(role.trim(), 160);
        let instructions = crate::sandbox::truncate_chars(instructions.trim(), 6000);
        let color = {
            let c = color.trim();
            if c.is_empty() {
                "#7c6cff"
            } else {
                c
            }
        };
        let color: String = color.chars().take(20).collect();
        let tools_json = {
            let mut clean: Vec<String> = Vec::new();
            for t in tools {
                let t = t.trim();
                if !t.is_empty() && !clean.iter().any(|x| x == t) && clean.len() < 80 {
                    clean.push(t.chars().take(80).collect());
                }
            }
            json!(clean)
        };
        let conn = self.conn()?;
        if let Some(existing_id) = id.filter(|s| !s.trim().is_empty()) {
            let dup: Option<String> = conn
                .query_row(
                    "SELECT id FROM agent_profiles WHERE name=?1 AND id!=?2",
                    params![name, existing_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if dup.is_some() {
                return Err("Un profil d'agent porte déjà ce nom.".into());
            }
            let n = conn
                .execute(
                    "UPDATE agent_profiles SET name=?2, role=?3, instructions=?4, provider_id=?5, model=?6, tools=?7, max_steps=?8, color=?9, enabled=?10, updated_at=?11 WHERE id=?1",
                    params![existing_id, name, role, instructions, provider_id, model, sv(&tools_json), max_steps.clamp(1, 60), color, if enabled { 1 } else { 0 }, now_ms()],
                )
                .map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("Profil d'agent introuvable.".into());
            }
            Ok(existing_id.to_string())
        } else {
            let dup: Option<String> = conn
                .query_row(
                    "SELECT id FROM agent_profiles WHERE name=?1",
                    params![name],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if dup.is_some() {
                return Err("Un profil d'agent porte déjà ce nom.".into());
            }
            let new_id = format!("prof_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
            let now = now_ms();
            conn.execute(
                "INSERT INTO agent_profiles(id,name,role,instructions,provider_id,model,tools,max_steps,color,enabled,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)",
                params![new_id, name, role, instructions, provider_id, model, sv(&tools_json), max_steps.clamp(1, 60), color, if enabled { 1 } else { 0 }, now],
            )
            .map_err(|e| e.to_string())?;
            Ok(new_id)
        }
    }

    pub fn agent_profile_set_enabled(&self, id: &str, enabled: bool) -> Result<bool, String> {
        let conn = self.conn()?;
        let n = conn
            .execute(
                "UPDATE agent_profiles SET enabled=?2, updated_at=?3 WHERE id=?1",
                params![id, if enabled { 1 } else { 0 }, now_ms()],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn agent_profile_delete(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE goal_tasks SET agent_id=NULL WHERE agent_id=?1",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        let n = conn
            .execute("DELETE FROM agent_profiles WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    // ------------------------------------------------------------ skills (compétences V2)
    const SKILL_COLS: &'static str = "id,name,description,language,code,created_at,updated_at,COALESCE(enabled,1),COALESCE(source,'manual'),source_run_id,COALESCE(usage_count,0),COALESCE(success_count,0),COALESCE(failure_count,0),last_used_at,COALESCE(version,1)";

    fn skill_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
        Ok(json!({
            "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?,
            "description": r.get::<_, String>(2)?, "language": r.get::<_, String>(3)?,
            "code": r.get::<_, String>(4)?,
            "createdAt": r.get::<_, i64>(5)?, "updatedAt": r.get::<_, i64>(6)?,
            "enabled": r.get::<_, i64>(7)? != 0,
            "source": r.get::<_, String>(8)?,
            "sourceRunId": r.get::<_, Option<String>>(9)?,
            "usageCount": r.get::<_, i64>(10)?,
            "successCount": r.get::<_, i64>(11)?,
            "failureCount": r.get::<_, i64>(12)?,
            "lastUsedAt": r.get::<_, Option<i64>>(13)?,
            "version": r.get::<_, i64>(14)?
        }))
    }

    pub fn skills_list(&self) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let sql = format!("SELECT {} FROM skills ORDER BY name ASC", Self::SKILL_COLS);
        let Ok(mut stmt) = conn.prepare(&sql) else {
            return Vec::new();
        };
        let rows = stmt.query_map([], Self::skill_row).ok();
        rows.map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn skill_get(&self, name: &str) -> Option<Value> {
        let conn = self.conn().ok()?;
        let sql = format!("SELECT {} FROM skills WHERE name=?1", Self::SKILL_COLS);
        conn.query_row(&sql, params![name], Self::skill_row)
            .optional()
            .ok()
            .flatten()
    }

    pub fn skill_get_by_id(&self, id: &str) -> Option<Value> {
        let conn = self.conn().ok()?;
        let sql = format!("SELECT {} FROM skills WHERE id=?1", Self::SKILL_COLS);
        conn.query_row(&sql, params![id], Self::skill_row)
            .optional()
            .ok()
            .flatten()
    }

    pub fn skill_save(
        &self,
        name: &str,
        description: &str,
        language: &str,
        code: &str,
    ) -> Result<String, String> {
        self.skill_save_full(name, description, language, code, "manual", None)
    }

    /// Crée ou met à jour une compétence. La version est incrémentée uniquement quand le contenu
    /// change ; une compétence manuelle n'est jamais rétrogradée en compétence automatique.
    pub fn skill_save_full(
        &self,
        name: &str,
        description: &str,
        language: &str,
        code: &str,
        source: &str,
        source_run_id: Option<&str>,
    ) -> Result<String, String> {
        let conn = self.conn()?;
        let now = now_ms();
        let source = match source {
            "auto" | "learned" | "manual" => source,
            _ => "manual",
        };
        let existing_id: Option<String> = conn
            .query_row("SELECT id FROM skills WHERE name=?1", params![name], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|e| e.to_string())?;
        let id = existing_id
            .clone()
            .unwrap_or_else(|| format!("skl_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]));
        conn.execute(
            "INSERT INTO skills(id,name,description,language,code,created_at,updated_at,enabled,source,source_run_id,usage_count,success_count,failure_count,last_used_at,version)
             VALUES(?1,?2,?3,?4,?5,?6,?6,1,?7,?8,0,0,0,NULL,1)
             ON CONFLICT(name) DO UPDATE SET
               description=excluded.description,
               language=excluded.language,
               code=excluded.code,
               updated_at=CASE WHEN skills.code!=excluded.code OR skills.description!=excluded.description OR skills.language!=excluded.language THEN excluded.updated_at ELSE skills.updated_at END,
               version=CASE WHEN skills.code!=excluded.code OR skills.description!=excluded.description OR skills.language!=excluded.language THEN COALESCE(skills.version,1)+1 ELSE COALESCE(skills.version,1) END,
               source=CASE WHEN excluded.source='manual' THEN 'manual' WHEN skills.source='manual' THEN 'manual' ELSE excluded.source END,
               source_run_id=CASE WHEN excluded.source='manual' THEN NULL ELSE COALESCE(excluded.source_run_id, skills.source_run_id) END",
            params![id, name, description, language, code, now, source, source_run_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn skill_set_enabled(&self, id: &str, enabled: bool) -> Result<bool, String> {
        let conn = self.conn()?;
        let n = conn
            .execute(
                "UPDATE skills SET enabled=?2, updated_at=?3 WHERE id=?1",
                params![id, if enabled { 1 } else { 0 }, now_ms()],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    /// Enregistre l'utilisation d'une compétence et son issue (réussite ou échec).
    pub fn skill_record_use(&self, id: &str, ok: bool) -> Result<bool, String> {
        self.skills_record_use(std::slice::from_ref(&id.to_string()), ok)
            .map(|n| n > 0)
    }

    /// Enregistre en lot l'utilisation de plusieurs compétences (procédures injectées dans un run).
    pub fn skills_record_use(&self, ids: &[String], ok: bool) -> Result<usize, String> {
        if ids.is_empty() {
            return Ok(0);
        }
        let conn = self.conn()?;
        let now = now_ms();
        let mut updated = 0usize;
        for id in ids {
            let n = conn
                .execute(
                    "UPDATE skills SET usage_count=COALESCE(usage_count,0)+1, success_count=COALESCE(success_count,0)+?3, failure_count=COALESCE(failure_count,0)+?4, last_used_at=?2 WHERE id=?1",
                    params![id, now, if ok { 1 } else { 0 }, if ok { 0 } else { 1 }],
                )
                .map_err(|e| e.to_string())?;
            updated += n;
        }
        Ok(updated)
    }

    pub fn skill_delete(&self, id: &str) -> Result<(), String> {
        self.conn()?
            .execute("DELETE FROM skills WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ------------------------------------------------------------ goals
    pub fn goals_list(&self) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare("SELECT id,title,description,status,progress,milestones,created_at,updated_at,COALESCE(autonomy,'manual'),COALESCE(orchestrating,0) FROM goals ORDER BY CASE status WHEN 'active' THEN 0 WHEN 'paused' THEN 1 ELSE 2 END, updated_at DESC") else { return Vec::new() };
        let rows = stmt.query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?, "description": r.get::<_, String>(2)?,
                "status": r.get::<_, String>(3)?, "progress": r.get::<_, i64>(4)?,
                "milestones": parse(r.get::<_, String>(5)?), "createdAt": r.get::<_, i64>(6)?, "updatedAt": r.get::<_, i64>(7)?,
                "autonomy": r.get::<_, String>(8)?, "orchestrating": r.get::<_, i64>(9)? != 0
            }))
        }).ok();
        let mut goals: Vec<Value> = rows
            .map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default();
        for g in &mut goals {
            if let Some(id) = g["id"].as_str().map(String::from) {
                g["tasks"] = json!(self.goal_tasks_list(&id));
            }
        }
        goals
    }

    pub fn goal_get(&self, id: &str) -> Option<Value> {
        self.goals_list().into_iter().find(|g| g["id"] == id)
    }

    pub fn goal_save(
        &self,
        id: Option<&str>,
        title: &str,
        description: &str,
        status: &str,
        progress: i64,
        milestones: &Value,
    ) -> Result<String, String> {
        let conn = self.conn()?;
        let now = now_ms();
        let id = match id {
            Some(x) if !x.is_empty() => x.to_string(),
            _ => format!("goal_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]),
        };
        conn.execute(
            "INSERT INTO goals(id,title,description,status,progress,milestones,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?7)
             ON CONFLICT(id) DO UPDATE SET title=excluded.title,description=excluded.description,status=excluded.status,progress=excluded.progress,milestones=excluded.milestones,updated_at=excluded.updated_at",
            params![id, title, description, status, progress.clamp(0, 100), sv(milestones), now],
        )
        .map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn goal_delete(&self, id: &str) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM goal_tasks WHERE goal_id=?1", params![id])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM goals WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Active/désactive l'orchestration d'un objectif et son mode d'autonomie (`manual` ou `auto`).
    pub fn goal_set_orchestration(
        &self,
        id: &str,
        autonomy: &str,
        orchestrating: bool,
    ) -> Result<(), String> {
        let autonomy = if autonomy == "auto" { "auto" } else { "manual" };
        let conn = self.conn()?;
        let n = conn
            .execute(
                "UPDATE goals SET autonomy=?2, orchestrating=?3, updated_at=?4 WHERE id=?1",
                params![id, autonomy, if orchestrating { 1 } else { 0 }, now_ms()],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("Objectif introuvable.".into());
        }
        Ok(())
    }

    pub fn goal_set_progress(
        &self,
        id: &str,
        progress: i64,
        status: Option<&str>,
    ) -> Result<(), String> {
        let conn = self.conn()?;
        let n = match status {
            Some(st) => conn.execute(
                "UPDATE goals SET progress=?2, status=?3, updated_at=?4 WHERE id=?1",
                params![id, progress.clamp(0, 100), st, now_ms()],
            ),
            None => conn.execute(
                "UPDATE goals SET progress=?2, updated_at=?3 WHERE id=?1",
                params![id, progress.clamp(0, 100), now_ms()],
            ),
        }
        .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("Objectif introuvable.".into());
        }
        Ok(())
    }

    // ------------------------------------------------------------ objectifs : tâches DAG
    fn goal_task_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
        Ok(json!({
            "id": r.get::<_, String>(0)?, "goalId": r.get::<_, String>(1)?, "title": r.get::<_, String>(2)?,
            "prompt": r.get::<_, String>(3)?, "dependsOn": parse(r.get::<_, String>(4)?),
            "status": r.get::<_, String>(5)?, "runId": r.get::<_, Option<String>>(6)?,
            "sessionId": r.get::<_, Option<String>>(7)?, "result": r.get::<_, Option<String>>(8)?,
            "error": r.get::<_, Option<String>>(9)?, "position": r.get::<_, i64>(10)?,
            "createdAt": r.get::<_, i64>(11)?, "updatedAt": r.get::<_, i64>(12)?,
            "agentId": r.get::<_, Option<String>>(13)?
        }))
    }

    pub fn goal_tasks_list(&self, goal_id: &str) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare("SELECT id,goal_id,title,prompt,depends_on,status,run_id,session_id,result,error,position,created_at,updated_at,agent_id FROM goal_tasks WHERE goal_id=?1 ORDER BY position ASC, created_at ASC") else { return Vec::new() };
        let rows = stmt.query_map(params![goal_id], Self::goal_task_row).ok();
        rows.map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn goal_task_get(&self, id: &str) -> Option<Value> {
        let conn = self.conn().ok()?;
        conn.query_row("SELECT id,goal_id,title,prompt,depends_on,status,run_id,session_id,result,error,position,created_at,updated_at,agent_id FROM goal_tasks WHERE id=?1", params![id], Self::goal_task_row).optional().ok().flatten()
    }

    /// Retrouve la tâche rattachée à une exécution (y compris après reprise de checkpoint).
    pub fn goal_task_by_run(&self, run_id: &str) -> Option<Value> {
        if run_id.trim().is_empty() {
            return None;
        }
        let conn = self.conn().ok()?;
        conn.query_row(
            "SELECT id,goal_id,title,prompt,depends_on,status,run_id,session_id,result,error,position,created_at,updated_at,agent_id FROM goal_tasks WHERE run_id=?1 LIMIT 1",
            params![run_id],
            Self::goal_task_row,
        )
        .optional()
        .ok()
        .flatten()
    }

    /// Remplace le plan DAG d'un objectif (refusé si une tâche est en cours d'exécution).
    /// `dependsOn` accepte des index (0-based) dans le tableau `tasks` ou des identifiants.
    /// Les dépendances inconnues, auto-référentes ou cycliques sont refusées.
    pub fn goal_tasks_replace(&self, goal_id: &str, tasks: &[Value]) -> Result<Vec<Value>, String> {
        let conn = self.conn()?;
        let running: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM goal_tasks WHERE goal_id=?1 AND status='running'",
                params![goal_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if running > 0 {
            return Err("Impossible de replanifier : une tâche est en cours d'exécution.".into());
        }
        if tasks.len() > 50 {
            return Err("Le plan dépasse la limite de 50 tâches.".into());
        }
        if tasks.is_empty() {
            return Err("Le plan doit contenir au moins une tâche.".into());
        }
        let now = now_ms();
        let ids: Vec<String> = (0..tasks.len())
            .map(|_| format!("gt_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]))
            .collect();
        let id_set: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
        // Normalise et valide toutes les tâches avant d'écrire quoi que ce soit.
        let mut normalized: Vec<(String, String, Vec<String>, Option<String>)> = Vec::new();
        for (pos, t) in tasks.iter().enumerate() {
            let title = t["title"].as_str().unwrap_or("").trim();
            if title.is_empty() {
                return Err(format!("Tâche {} : titre manquant.", pos + 1));
            }
            let prompt = t["prompt"].as_str().unwrap_or("").trim();
            let prompt = if prompt.is_empty() { title } else { prompt };
            let id = &ids[pos];
            let mut deps: Vec<String> = Vec::new();
            if let Some(arr) = t["dependsOn"].as_array() {
                for x in arr {
                    let dep = if let Some(n) = x.as_u64() {
                        let n = n as usize;
                        if n >= tasks.len() {
                            return Err(format!(
                                "Tâche {} : dépendance {} introuvable.",
                                pos + 1,
                                n + 1
                            ));
                        }
                        ids[n].clone()
                    } else if let Some(raw) = x.as_str() {
                        if let Ok(n) = raw.parse::<usize>() {
                            if n >= tasks.len() {
                                return Err(format!(
                                    "Tâche {} : dépendance {} introuvable.",
                                    pos + 1,
                                    n + 1
                                ));
                            }
                            ids[n].clone()
                        } else if id_set.contains(raw) {
                            raw.to_string()
                        } else {
                            return Err(format!(
                                "Tâche {} : dépendance « {raw} » introuvable.",
                                pos + 1
                            ));
                        }
                    } else {
                        return Err(format!("Tâche {} : dépendance invalide.", pos + 1));
                    };
                    if &dep == id {
                        return Err(format!(
                            "Tâche {} : une tâche ne peut pas dépendre d'elle-même.",
                            pos + 1
                        ));
                    }
                    if !deps.contains(&dep) {
                        deps.push(dep);
                    }
                }
            }
            let agent_id = t["agentId"]
                .as_str()
                .or_else(|| t["agent_id"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            if let Some(aid) = &agent_id {
                let exists: Option<i64> = conn
                    .query_row(
                        "SELECT 1 FROM agent_profiles WHERE id=?1",
                        params![aid],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?;
                if exists.is_none() {
                    return Err(format!("Tâche {} : profil d'agent introuvable.", pos + 1));
                }
            }
            normalized.push((title.to_string(), prompt.to_string(), deps, agent_id));
        }
        // Détection de cycle (algorithme de Kahn sur le graphe des dépendances).
        let mut indegree: Vec<usize> = normalized.iter().map(|(_, _, d, _)| d.len()).collect();
        let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); normalized.len()];
        for (i, (_, _, deps, _)) in normalized.iter().enumerate() {
            for dep in deps {
                if let Some(j) = ids.iter().position(|x| x == dep) {
                    dependents[j].push(i);
                }
            }
        }
        let mut queue: Vec<usize> = (0..normalized.len())
            .filter(|i| indegree[*i] == 0)
            .collect();
        let mut seen = 0usize;
        while let Some(i) = queue.pop() {
            seen += 1;
            for &j in &dependents[i] {
                indegree[j] -= 1;
                if indegree[j] == 0 {
                    queue.push(j);
                }
            }
        }
        if seen != normalized.len() {
            return Err("Le plan contient une dépendance cyclique.".into());
        }
        conn.execute("DELETE FROM goal_tasks WHERE goal_id=?1", params![goal_id])
            .map_err(|e| e.to_string())?;
        for (pos, (title, prompt, deps, agent_id)) in normalized.iter().enumerate() {
            conn.execute(
                "INSERT INTO goal_tasks(id,goal_id,title,prompt,depends_on,status,position,created_at,updated_at,agent_id) VALUES(?1,?2,?3,?4,?5,'todo',?6,?7,?7,?8)",
                params![&ids[pos], goal_id, title, prompt, sv(&json!(deps)), pos as i64, now, agent_id],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(self.goal_tasks_list(goal_id))
    }

    pub fn goal_task_claim(
        &self,
        id: &str,
        run_id: &str,
        session_id: &str,
    ) -> Result<bool, String> {
        let conn = self.conn()?;
        let n = conn
            .execute(
                "UPDATE goal_tasks SET status='running', run_id=?2, session_id=?3, result=NULL, error=NULL, updated_at=?4 WHERE id=?1 AND status IN ('todo','failed','cancelled')",
                params![id, run_id, session_id, now_ms()],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn goal_task_finish(
        &self,
        id: &str,
        status: &str,
        result: Option<&str>,
        error: Option<&str>,
    ) -> Result<bool, String> {
        let conn = self.conn()?;
        let n = conn
            .execute(
                "UPDATE goal_tasks SET status=?2, result=?3, error=?4, updated_at=?5 WHERE id=?1",
                params![id, status, result, error, now_ms()],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    /// Rattache une tâche à une nouvelle exécution (reprise après crash depuis un checkpoint).
    pub fn goal_task_rebind_run(
        &self,
        id: &str,
        run_id: &str,
        session_id: &str,
    ) -> Result<bool, String> {
        let conn = self.conn()?;
        let n = conn
            .execute(
                "UPDATE goal_tasks SET run_id=?2, session_id=?3, updated_at=?4 WHERE id=?1",
                params![id, run_id, session_id, now_ms()],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn goal_task_reset_retry(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn()?;
        let n = conn
            .execute(
                "UPDATE goal_tasks SET status='todo', run_id=NULL, result=NULL, error=NULL, updated_at=?2 WHERE id=?1 AND status IN ('failed','cancelled')",
                params![id, now_ms()],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    // ------------------------------------------------------------ capacités Sentinel
    fn capability_row(r: &rusqlite::Row<'_>, now: i64) -> rusqlite::Result<Value> {
        let max_uses: i64 = r.get(4)?;
        let used: i64 = r.get(5)?;
        let expires_at: Option<i64> = r.get(6)?;
        let revoked_at: Option<i64> = r.get(7)?;
        let active = revoked_at.is_none()
            && expires_at.map(|e| e > now).unwrap_or(true)
            && (max_uses == 0 || used < max_uses);
        Ok(json!({
            "id": r.get::<_, String>(0)?, "tool": r.get::<_, String>(1)?, "site": r.get::<_, String>(2)?,
            "label": r.get::<_, String>(3)?, "maxUses": max_uses, "used": used,
            "remaining": if max_uses == 0 { Value::Null } else { json!((max_uses - used).max(0)) },
            "expiresAt": expires_at, "revokedAt": revoked_at, "createdAt": r.get::<_, i64>(8)?, "active": active
        }))
    }

    pub fn capabilities_list(&self, include_inactive: bool) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let now = now_ms();
        let Ok(mut stmt) = conn.prepare("SELECT id,tool,site,label,max_uses,used,expires_at,revoked_at,created_at FROM capabilities ORDER BY created_at DESC LIMIT 200") else { return Vec::new() };
        let rows = stmt.query_map([], |r| Self::capability_row(r, now)).ok();
        rows.map(|it| {
            it.filter_map(|x| x.ok())
                .filter(|c| include_inactive || c["active"].as_bool() == Some(true))
                .collect()
        })
        .unwrap_or_default()
    }

    pub fn capability_create(
        &self,
        tool: &str,
        site: &str,
        label: &str,
        max_uses: i64,
        ttl_hours: Option<i64>,
    ) -> Result<Value, String> {
        let tool = tool.trim();
        if tool.is_empty() || tool.len() > 80 {
            return Err("Outil requis pour la capacité.".into());
        }
        if max_uses < 0 {
            return Err("Le nombre d'utilisations doit être positif ou nul (0 = illimité).".into());
        }
        if let Some(h) = ttl_hours {
            if h <= 0 {
                return Err("La durée de validité doit être positive.".into());
            }
        }
        let now = now_ms();
        let id = format!("cap_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let expires_at = ttl_hours.map(|h| now + h.clamp(1, 24 * 365) * 3_600_000);
        let site = crate::sentinel::normalize_site(site);
        let label: String = label.trim().chars().take(120).collect();
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO capabilities(id,tool,site,label,max_uses,used,expires_at,created_at) VALUES(?1,?2,?3,?4,?5,0,?6,?7)",
            params![id, tool, site, label, max_uses, expires_at, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(self
            .capabilities_list(true)
            .into_iter()
            .find(|c| c["id"].as_str() == Some(id.as_str()))
            .unwrap_or(Value::Null))
    }

    pub fn capability_revoke(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn()?;
        let n = conn
            .execute(
                "UPDATE capabilities SET revoked_at=?2 WHERE id=?1 AND revoked_at IS NULL",
                params![id, now_ms()],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    /// Consomme une utilisation d'une capacité active correspondant à l'outil et au site.
    /// Retourne la capacité mise à jour, ou None si aucune capacité ne s'applique.
    pub fn capability_consume(
        &self,
        tool: &str,
        site: Option<&str>,
        now: i64,
    ) -> Result<Option<Value>, String> {
        let want_site = site
            .map(crate::sentinel::normalize_site)
            .unwrap_or_default();
        let conn = self.conn()?;
        conn.execute_batch("BEGIN IMMEDIATE")
            .map_err(|e| e.to_string())?;
        let outcome: Result<Option<Value>, String> = (|| {
            let mut stmt = conn
                .prepare("SELECT id,tool,site,label,max_uses,used,expires_at,revoked_at,created_at FROM capabilities WHERE revoked_at IS NULL AND (tool=?1 OR tool='*') AND (expires_at IS NULL OR expires_at>?2) AND (max_uses=0 OR used<max_uses) ORDER BY created_at ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![tool, now], |r| Self::capability_row(r, now))
                .map_err(|e| e.to_string())?;
            let mut best: Option<(u8, Value)> = None;
            for cap in rows.flatten() {
                let cap_site = cap["site"].as_str().unwrap_or("");
                if !cap_site.is_empty() && (want_site.is_empty() || cap_site != want_site) {
                    continue;
                }
                let score = if cap["tool"].as_str() == Some(tool) {
                    0
                } else {
                    2
                } + if cap_site.is_empty() { 0 } else { 1 };
                if best.as_ref().map(|(s, _)| score < *s).unwrap_or(true) {
                    best = Some((score, cap));
                }
            }
            if let Some((_, mut cap)) = best {
                let id = cap["id"].as_str().unwrap_or("").to_string();
                let used = cap["used"].as_i64().unwrap_or(0) + 1;
                let max_uses = cap["maxUses"].as_i64().unwrap_or(0);
                conn.execute(
                    "UPDATE capabilities SET used=?2 WHERE id=?1",
                    params![id, used],
                )
                .map_err(|e| e.to_string())?;
                cap["used"] = json!(used);
                cap["remaining"] = if max_uses == 0 {
                    Value::Null
                } else {
                    json!((max_uses - used).max(0))
                };
                cap["active"] = json!(max_uses == 0 || used < max_uses);
                Ok(Some(cap))
            } else {
                Ok(None)
            }
        })();
        match outcome {
            Ok(v) => {
                let _ = conn.execute_batch("COMMIT");
                Ok(v)
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    // ------------------------------------------------------------ workflows
    pub fn workflows_list(&self) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare("SELECT id,name,enabled,trigger_kind,trigger_config,prompt,session_id,trigger_state,last_run_at,last_status,last_error,created_at,updated_at FROM workflows ORDER BY created_at ASC") else { return Vec::new() };
        let rows = stmt.query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "enabled": r.get::<_, i64>(2)? != 0,
                "triggerKind": r.get::<_, String>(3)?, "triggerConfig": parse(r.get::<_, String>(4)?),
                "prompt": r.get::<_, String>(5)?, "sessionId": r.get::<_, Option<String>>(6)?,
                "lastRunAt": r.get::<_, Option<i64>>(8)?, "lastStatus": r.get::<_, Option<String>>(9)?, "lastError": r.get::<_, Option<String>>(10)?,
                "createdAt": r.get::<_, i64>(11)?, "updatedAt": r.get::<_, i64>(12)?
            }))
        }).ok();
        rows.map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn workflow_get(&self, id: &str) -> Option<Value> {
        let conn = self.conn().ok()?;
        conn.query_row("SELECT id,name,enabled,trigger_kind,trigger_config,prompt,session_id,trigger_state,last_run_at,last_status,last_error FROM workflows WHERE id=?1", params![id], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "enabled": r.get::<_, i64>(2)? != 0,
                "triggerKind": r.get::<_, String>(3)?, "triggerConfig": parse(r.get::<_, String>(4)?),
                "prompt": r.get::<_, String>(5)?, "sessionId": r.get::<_, Option<String>>(6)?,
                "triggerState": r.get::<_, Option<String>>(7)?.map(parse).unwrap_or(Value::Null),
                "lastRunAt": r.get::<_, Option<i64>>(8)?, "lastStatus": r.get::<_, Option<String>>(9)?, "lastError": r.get::<_, Option<String>>(10)?
            }))
        }).optional().ok().flatten()
    }

    pub fn workflow_save(
        &self,
        id: Option<&str>,
        name: &str,
        enabled: bool,
        trigger_kind: &str,
        trigger_config: &Value,
        prompt: &str,
        session_id: Option<&str>,
    ) -> Result<String, String> {
        let conn = self.conn()?;
        let now = now_ms();
        let id = match id {
            Some(x) if !x.is_empty() => x.to_string(),
            _ => format!("wf_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]),
        };
        conn.execute(
            "INSERT INTO workflows(id,name,enabled,trigger_kind,trigger_config,prompt,session_id,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name,enabled=excluded.enabled,trigger_kind=excluded.trigger_kind,trigger_config=excluded.trigger_config,prompt=excluded.prompt,session_id=excluded.session_id,updated_at=excluded.updated_at",
            params![id, name, if enabled { 1 } else { 0 }, trigger_kind, sv(trigger_config), prompt, session_id, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn workflow_delete(&self, id: &str) -> Result<(), String> {
        self.conn()?
            .execute("DELETE FROM workflows WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ------------------------------------------------------------ reminders

    fn reminder_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
        Ok(json!({
            "id": r.get::<_, String>(0)?,
            "text": r.get::<_, String>(1)?,
            "remindAt": r.get::<_, i64>(2)?,
            "repeat": r.get::<_, String>(3)?,
            "sessionId": r.get::<_, Option<String>>(4)?,
            "createdAt": r.get::<_, i64>(5)?,
            "firedAt": r.get::<_, Option<i64>>(6)?,
            "nextAt": r.get::<_, Option<i64>>(7)?,
        }))
    }

    pub fn reminder_add(
        &self,
        text: &str,
        remind_at: i64,
        repeat: &str,
        session_id: Option<&str>,
    ) -> Result<Value, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Texte du rappel vide.".into());
        }
        let repeat = match repeat {
            "daily" | "weekly" => repeat,
            _ => "once",
        };
        let id = format!("rem_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        let now = now_ms();
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO reminders(id,text,remind_at,repeat,session_id,created_at,next_at) VALUES(?1,?2,?3,?4,?5,?6,?3)",
            params![id, text, remind_at, repeat, session_id, now],
        )
        .map_err(|e| e.to_string())?;
        drop(conn);
        self.reminder_get(&id)
            .ok_or_else(|| "Rappel introuvable.".into())
    }

    pub fn reminder_get(&self, id: &str) -> Option<Value> {
        let conn = self.conn().ok()?;
        conn.query_row(
            "SELECT id,text,remind_at,repeat,session_id,created_at,fired_at,next_at FROM reminders WHERE id=?1",
            params![id],
            Self::reminder_row,
        )
        .ok()
    }

    pub fn reminders_list(&self, all: bool) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let sql = if all {
            "SELECT id,text,remind_at,repeat,session_id,created_at,fired_at,next_at FROM reminders WHERE fired_at IS NULL ORDER BY remind_at ASC LIMIT 100"
        } else {
            "SELECT id,text,remind_at,repeat,session_id,created_at,fired_at,next_at FROM reminders WHERE fired_at IS NULL ORDER BY remind_at ASC LIMIT 100"
        };
        let Ok(mut st) = conn.prepare(sql) else {
            return Vec::new();
        };
        let _ = all;
        st.query_map([], Self::reminder_row)
            .map(|rows| rows.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn reminders_due(&self, now: i64) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut st) = conn.prepare(
            "SELECT id,text,remind_at,repeat,session_id,created_at,fired_at,next_at FROM reminders WHERE fired_at IS NULL AND remind_at <= ?1 ORDER BY remind_at ASC LIMIT 20",
        ) else {
            return Vec::new();
        };
        st.query_map(params![now], Self::reminder_row)
            .map(|rows| rows.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn reminder_mark_fired(
        &self,
        id: &str,
        next_at: Option<i64>,
        now: i64,
    ) -> Result<(), String> {
        let conn = self.conn()?;
        if let Some(next) = next_at {
            conn.execute(
                "UPDATE reminders SET remind_at=?2, next_at=?2 WHERE id=?1 AND fired_at IS NULL",
                params![id, next],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "UPDATE reminders SET fired_at=?2 WHERE id=?1 AND fired_at IS NULL",
                params![id, now],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn reminder_delete(&self, id: &str) -> Result<bool, String> {
        let conn = self.conn()?;
        let n = conn
            .execute("DELETE FROM reminders WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn workflow_set_state(&self, id: &str, state: &Value) {
        if let Ok(conn) = self.conn() {
            let _ = conn.execute(
                "UPDATE workflows SET trigger_state=?2 WHERE id=?1",
                params![id, s(state.clone())],
            );
        }
    }

    pub fn workflow_mark_run(
        &self,
        id: &str,
        status: &str,
        error: Option<&str>,
        state: Option<&Value>,
    ) {
        if let Ok(conn) = self.conn() {
            if let Some(st) = state {
                let _ = conn.execute("UPDATE workflows SET last_run_at=?2,last_status=?3,last_error=?4,trigger_state=?5 WHERE id=?1", params![id, now_ms(), status, error, s(st.clone())]);
            } else {
                let _ = conn.execute(
                    "UPDATE workflows SET last_run_at=?2,last_status=?3,last_error=?4 WHERE id=?1",
                    params![id, now_ms(), status, error],
                );
            }
        }
    }

    // ------------------------------------------------------------ memories
    pub fn memory_add(
        &self,
        text: &str,
        tags: &str,
        embedding: Option<&[f32]>,
    ) -> Result<i64, String> {
        let conn = self.conn()?;
        let emb: Option<String> = embedding.map(|e| serde_json::to_string(e).unwrap_or_default());
        conn.execute(
            "INSERT INTO memories(ts,text,tags,embedding) VALUES(?1,?2,?3,?4)",
            params![now_ms(), text, tags, emb],
        )
        .map_err(|e| e.to_string())?;
        Ok(conn.last_insert_rowid())
    }

    pub fn memories_all(&self) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn
            .prepare("SELECT id,ts,text,tags,embedding FROM memories ORDER BY id DESC LIMIT 5000")
        else {
            return Vec::new();
        };
        let rows = stmt.query_map([], |r| Ok(json!({"id": r.get::<_, i64>(0)?, "ts": r.get::<_, i64>(1)?, "text": r.get::<_, String>(2)?, "tags": r.get::<_, String>(3)?, "embedding": r.get::<_, Option<String>>(4)?.and_then(|s| serde_json::from_str::<Vec<f32>>(&s).ok())}))).ok();
        rows.map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    /// Returns the id of an existing memory with the same normalized text (case/whitespace-insensitive).
    pub fn memory_find_duplicate(&self, text: &str) -> Option<i64> {
        let norm = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if norm.is_empty() {
            return None;
        }
        let conn = self.conn().ok()?;
        let mut stmt = conn
            .prepare("SELECT id, text FROM memories ORDER BY id ASC")
            .ok()?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .ok()?;
        for row in rows.flatten() {
            let n = row
                .1
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            if n == norm {
                return Some(row.0);
            }
        }
        None
    }

    /// Removes empty memories and exact duplicate memories (keeps the oldest of each duplicate).
    pub fn memory_cleanup(&self) -> Result<usize, String> {
        let conn = self.conn()?;
        let rows: Vec<(i64, String)> = {
            let mut stmt = conn
                .prepare("SELECT id, text FROM memories ORDER BY id ASC")
                .map_err(|e| e.to_string())?;
            let mapped = stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                .map_err(|e| e.to_string())?;
            mapped.filter_map(|x| x.ok()).collect()
        };
        let mut seen = std::collections::HashSet::new();
        let mut to_delete = Vec::new();
        for (id, text) in rows {
            let norm = text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            if norm.is_empty() || !seen.insert(norm) {
                to_delete.push(id);
            }
        }
        for id in &to_delete {
            conn.execute("DELETE FROM memories WHERE id=?1", params![id])
                .map_err(|e| e.to_string())?;
        }
        Ok(to_delete.len())
    }

    pub fn memory_delete(&self, id: i64) -> Result<(), String> {
        self.conn()?
            .execute("DELETE FROM memories WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Supprime tous les souvenirs (bouton « Tout effacer » du panneau Mémoire).
    pub fn memory_delete_all(&self) -> Result<usize, String> {
        let conn = self.conn()?;
        let n = conn
            .execute("DELETE FROM memories", [])
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn memory_update(
        &self,
        id: i64,
        text: &str,
        tags: &str,
        embedding: Option<&[f32]>,
    ) -> Result<(), String> {
        let conn = self.conn()?;
        let emb: Option<String> = embedding.map(|e| serde_json::to_string(e).unwrap_or_default());
        let changed = conn
            .execute(
                "UPDATE memories SET text=?2, tags=?3, embedding=?4 WHERE id=?1",
                params![id, text, tags, emb],
            )
            .map_err(|e| e.to_string())?;
        if changed == 0 {
            return Err("Souvenir introuvable.".into());
        }
        Ok(())
    }

    // ------------------------------------------------------------ spaces (interactive artifacts)
    pub fn spaces_list(&self) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT id,title,description,icon,state,created_at,updated_at,share_token,refresh_minutes,last_refresh_at,edit_token FROM spaces ORDER BY updated_at DESC",
        ) else {
            return Vec::new();
        };
        let rows = stmt
            .query_map([], |r| {
                let state: String = r.get(4)?;
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?,
                    "description": r.get::<_, String>(2)?, "icon": r.get::<_, String>(3)?,
                    "state": parse(state), "createdAt": r.get::<_, i64>(5)?, "updatedAt": r.get::<_, i64>(6)?,
                    "shareToken": r.get::<_, Option<String>>(7)?, "refreshMinutes": r.get::<_, i64>(8)?,
                    "lastRefreshAt": r.get::<_, Option<i64>>(9)?, "editToken": r.get::<_, Option<String>>(10)?
                }))
            })
            .ok();
        rows.map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn space_get(&self, id: &str) -> Option<Value> {
        let conn = self.conn().ok()?;
        conn.query_row(
            "SELECT id,title,description,icon,html,state,created_at,updated_at,share_token,refresh_minutes,last_refresh_at,edit_token FROM spaces WHERE id=?1",
            params![id],
            |r| {
                let state: String = r.get(5)?;
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?,
                    "description": r.get::<_, String>(2)?, "icon": r.get::<_, String>(3)?,
                    "html": r.get::<_, String>(4)?, "state": parse(state),
                    "createdAt": r.get::<_, i64>(6)?, "updatedAt": r.get::<_, i64>(7)?,
                    "shareToken": r.get::<_, Option<String>>(8)?, "refreshMinutes": r.get::<_, i64>(9)?,
                    "lastRefreshAt": r.get::<_, Option<i64>>(10)?, "editToken": r.get::<_, Option<String>>(11)?
                }))
            },
        )
        .ok()
    }

    pub fn space_save(
        &self,
        id: Option<&str>,
        title: &str,
        description: &str,
        icon: &str,
        html: &str,
        state: Option<&Value>,
    ) -> Result<Value, String> {
        let now = now_ms();
        let conn = self.conn()?;
        let id = match id.filter(|s| !s.trim().is_empty()) {
            Some(existing) => {
                let current: Option<String> = conn
                    .query_row(
                        "SELECT state FROM spaces WHERE id=?1",
                        params![existing],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?;
                let current = match current {
                    Some(c) => c,
                    None => return Err("Espace introuvable.".into()),
                };
                // Snapshot the previous content before replacing it (keep the 20 latest versions).
                let _ = conn.execute(
                    "INSERT INTO space_versions(space_id,title,description,icon,html,state,author,created_at)
                     SELECT id,title,description,icon,html,state,'user',?2 FROM spaces WHERE id=?1",
                    params![existing, now],
                );
                let _ = conn.execute(
                    "DELETE FROM space_versions WHERE space_id=?1 AND id NOT IN (SELECT id FROM space_versions WHERE space_id=?1 ORDER BY id DESC LIMIT 20)",
                    params![existing],
                );
                let state_json = state.map(|v| s(v.clone())).unwrap_or(current);
                conn.execute(
                    "UPDATE spaces SET title=?2, description=?3, icon=?4, html=?5, state=?6, updated_at=?7 WHERE id=?1",
                    params![existing, title, description, icon, html, state_json, now],
                )
                .map_err(|e| e.to_string())?;
                existing.to_string()
            }
            None => {
                let new_id = format!("spc_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
                conn.execute(
                    "INSERT INTO spaces(id,title,description,icon,html,state,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",
                    params![new_id, title, description, icon, html, s(state.cloned().unwrap_or_else(|| json!({}))), now],
                )
                .map_err(|e| e.to_string())?;
                new_id
            }
        };
        self.space_get(&id)
            .ok_or_else(|| "Espace introuvable après enregistrement.".into())
    }

    pub fn space_set_state(&self, id: &str, state: &Value) -> Result<(), String> {
        let conn = self.conn()?;
        let changed = conn
            .execute(
                "UPDATE spaces SET state=?2, updated_at=?3 WHERE id=?1",
                params![id, s(state.clone()), now_ms()],
            )
            .map_err(|e| e.to_string())?;
        if changed == 0 {
            return Err("Espace introuvable.".into());
        }
        Ok(())
    }

    pub fn space_delete(&self, id: &str) -> Result<(), String> {
        self.conn()?
            .execute("DELETE FROM spaces WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn space_share(
        &self,
        id: &str,
        editable: bool,
    ) -> Result<(String, Option<String>), String> {
        let conn = self.conn()?;
        let existing: Option<(Option<String>, Option<String>)> = conn
            .query_row(
                "SELECT share_token, edit_token FROM spaces WHERE id=?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((mut token, mut edit)) = existing else {
            return Err("Espace introuvable.".into());
        };
        if token.as_deref().map(|s| s.is_empty()).unwrap_or(true) {
            token = Some(format!("spc_{}", uuid::Uuid::new_v4().simple()));
            conn.execute(
                "UPDATE spaces SET share_token=?2 WHERE id=?1",
                params![id, token],
            )
            .map_err(|e| e.to_string())?;
        }
        if editable && edit.as_deref().map(|s| s.is_empty()).unwrap_or(true) {
            edit = Some(format!("spce_{}", uuid::Uuid::new_v4().simple()));
            conn.execute(
                "UPDATE spaces SET edit_token=?2 WHERE id=?1",
                params![id, edit],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok((
            token.unwrap_or_default(),
            if editable { edit } else { None },
        ))
    }

    pub fn space_unshare(&self, id: &str) -> Result<(), String> {
        self.conn()?
            .execute(
                "UPDATE spaces SET share_token=NULL, edit_token=NULL WHERE id=?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn space_by_share_token(&self, token: &str) -> Option<Value> {
        let conn = self.conn().ok()?;
        let id: Option<String> = conn
            .query_row(
                "SELECT id FROM spaces WHERE share_token=?1",
                params![token],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        self.space_get(&id?)
    }

    pub fn space_versions(&self, id: &str) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT id,title,description,icon,author,created_at,length(html) FROM space_versions WHERE space_id=?1 ORDER BY id DESC LIMIT 40",
        ) else {
            return Vec::new();
        };
        let rows = stmt
            .query_map(params![id], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?,
                    "description": r.get::<_, String>(2)?, "icon": r.get::<_, String>(3)?,
                    "author": r.get::<_, String>(4)?, "createdAt": r.get::<_, i64>(5)?,
                    "bytes": r.get::<_, i64>(6)?
                }))
            })
            .ok();
        rows.map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn space_restore_version(&self, id: &str, version_id: i64) -> Result<Value, String> {
        let conn = self.conn()?;
        let row: Option<(String, String, String, String, String)> = conn
            .query_row(
                "SELECT title,description,icon,html,state FROM space_versions WHERE id=?1 AND space_id=?2",
                params![version_id, id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((title, description, icon, html, state_s)) = row else {
            return Err("Version introuvable.".into());
        };
        let now = now_ms();
        let _ = conn.execute(
            "INSERT INTO space_versions(space_id,title,description,icon,html,state,author,created_at)
             SELECT id,title,description,icon,html,state,'restore-before',?2 FROM spaces WHERE id=?1",
            params![id, now],
        );
        conn.execute(
            "UPDATE spaces SET title=?2, description=?3, icon=?4, html=?5, state=?6, updated_at=?7 WHERE id=?1",
            params![id, title, description, icon, html, state_s, now],
        )
        .map_err(|e| e.to_string())?;
        self.space_get(id)
            .ok_or_else(|| "Espace introuvable.".into())
    }

    pub fn space_set_refresh(&self, id: &str, minutes: i64) -> Result<(), String> {
        let conn = self.conn()?;
        let n = conn
            .execute(
                "UPDATE spaces SET refresh_minutes=?2 WHERE id=?1",
                params![id, minutes.clamp(0, 10_080)],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("Espace introuvable.".into());
        }
        Ok(())
    }

    pub fn spaces_due_for_refresh(&self, now: i64) -> Vec<Value> {
        self.spaces_list()
            .into_iter()
            .filter(|s| {
                let mins = s["refreshMinutes"].as_i64().unwrap_or(0);
                if mins <= 0 {
                    return false;
                }
                let last = s["lastRefreshAt"].as_i64().unwrap_or(0);
                last == 0 || now - last >= mins * 60_000
            })
            .collect()
    }

    pub fn space_mark_refreshed(&self, id: &str) {
        if let Ok(conn) = self.conn() {
            let _ = conn.execute(
                "UPDATE spaces SET last_refresh_at=?2 WHERE id=?1",
                params![id, now_ms()],
            );
        }
    }

    // ------------------------------------------------------------ ideas
    pub fn ideas_list(&self) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT id,title,description,status,source,created_at,updated_at FROM ideas ORDER BY CASE status WHEN 'new' THEN 0 WHEN 'accepted' THEN 1 ELSE 2 END, updated_at DESC LIMIT 300",
        ) else {
            return Vec::new();
        };
        let rows = stmt
            .query_map([], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?,
                    "description": r.get::<_, String>(2)?, "status": r.get::<_, String>(3)?,
                    "source": r.get::<_, String>(4)?, "createdAt": r.get::<_, i64>(5)?, "updatedAt": r.get::<_, i64>(6)?
                }))
            })
            .ok();
        rows.map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn idea_get(&self, id: &str) -> Option<Value> {
        self.ideas_list()
            .into_iter()
            .find(|i| i["id"].as_str() == Some(id))
    }

    pub fn idea_save(
        &self,
        id: Option<&str>,
        title: &str,
        description: &str,
        status: &str,
        source: &str,
    ) -> Result<Value, String> {
        let now = now_ms();
        let conn = self.conn()?;
        let status = match status {
            "new" | "accepted" | "done" | "dismissed" => status,
            _ => "new",
        };
        let id = match id.filter(|s| !s.trim().is_empty()) {
            Some(existing) => {
                let changed = conn
                    .execute(
                        "UPDATE ideas SET title=?2, description=?3, status=?4, updated_at=?5 WHERE id=?1",
                        params![existing, title, description, status, now],
                    )
                    .map_err(|e| e.to_string())?;
                if changed == 0 {
                    return Err("Idée introuvable.".into());
                }
                existing.to_string()
            }
            None => {
                let new_id = format!("idea_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
                conn.execute(
                    "INSERT INTO ideas(id,title,description,status,source,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",
                    params![new_id, title, description, status, source, now],
                )
                .map_err(|e| e.to_string())?;
                new_id
            }
        };
        self.idea_get(&id)
            .ok_or_else(|| "Idée introuvable après enregistrement.".into())
    }

    pub fn idea_delete(&self, id: &str) -> Result<(), String> {
        self.conn()?
            .execute("DELETE FROM ideas WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Deletes messages/audit/runs older than `cutoff_ms` and empty old sessions. Returns counts.
    pub fn prune_before(&self, cutoff_ms: i64, vacuum: bool) -> Result<Value, String> {
        let conn = self.conn()?;
        let messages = conn
            .execute(
                "DELETE FROM messages WHERE created_at < ?1",
                params![cutoff_ms],
            )
            .map_err(|e| e.to_string())?;
        let audit = conn
            .execute("DELETE FROM audit WHERE ts < ?1", params![cutoff_ms])
            .map_err(|e| e.to_string())?;
        if audit > 0 {
            let _ = audit_rechain(&conn);
        }
        let runs = conn.execute("DELETE FROM runs WHERE COALESCE(ended_at, created_at) < ?1 AND status != 'running'", params![cutoff_ms]).map_err(|e| e.to_string())?;
        let sessions = conn.execute("DELETE FROM sessions WHERE updated_at < ?1 AND id NOT IN (SELECT DISTINCT session_id FROM messages) AND id NOT IN (SELECT DISTINCT session_id FROM runs)", params![cutoff_ms]).map_err(|e| e.to_string())?;
        if vacuum {
            let _ = conn.execute_batch("VACUUM;");
        }
        Ok(json!({"messages": messages, "audit": audit, "runs": runs, "sessions": sessions}))
    }

    /// Per-category retention (0 = keep forever). Re-signs the audit chain after pruning.
    pub fn prune_fine(
        &self,
        messages_days: i64,
        audit_days: i64,
        runs_days: i64,
    ) -> Result<Value, String> {
        let conn = self.conn()?;
        let now = now_ms();
        let cutoff = |days: i64| now - days.clamp(1, 3650) * 86_400_000;
        let messages = if messages_days > 0 {
            conn.execute(
                "DELETE FROM messages WHERE created_at < ?1",
                params![cutoff(messages_days)],
            )
            .map_err(|e| e.to_string())? as i64
        } else {
            0
        };
        let audit = if audit_days > 0 {
            conn.execute(
                "DELETE FROM audit WHERE ts < ?1",
                params![cutoff(audit_days)],
            )
            .map_err(|e| e.to_string())? as i64
        } else {
            0
        };
        if audit > 0 {
            let _ = audit_rechain(&conn);
        }
        let runs = if runs_days > 0 {
            conn.execute(
                "DELETE FROM runs WHERE COALESCE(ended_at, created_at) < ?1 AND status != 'running'",
                params![cutoff(runs_days)],
            )
            .map_err(|e| e.to_string())? as i64
        } else {
            0
        };
        let old_days = [messages_days, runs_days]
            .into_iter()
            .filter(|d| *d > 0)
            .min()
            .unwrap_or(0);
        let sessions = if old_days > 0 {
            conn.execute(
                "DELETE FROM sessions WHERE updated_at < ?1 AND id NOT IN (SELECT DISTINCT session_id FROM messages) AND id NOT IN (SELECT DISTINCT session_id FROM runs)",
                params![cutoff(old_days)],
            )
            .map_err(|e| e.to_string())? as i64
        } else {
            0
        };
        Ok(json!({
            "messages": messages, "audit": audit, "runs": runs, "sessions": sessions,
            "messagesDays": messages_days, "auditDays": audit_days, "runsDays": runs_days
        }))
    }

    // ------------------------------------------------------------ health & maintenance (0.47)
    /// Database health snapshot: quick_check, page/freelist stats and row counts for the main tables.
    pub fn health_stats(&self) -> Value {
        let Ok(conn) = self.conn() else {
            return json!({"ok": false, "quickCheck": "inaccessible"});
        };
        let quick: String = conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .unwrap_or_else(|_| "error".to_string());
        let pragma_i64 = |name: &str| -> i64 {
            conn.query_row(&format!("PRAGMA {name}"), [], |r| r.get(0))
                .unwrap_or(0)
        };
        let page_size = pragma_i64("page_size");
        let page_count = pragma_i64("page_count");
        let freelist = pragma_i64("freelist_count");
        let journal: String = conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap_or_default();
        let count = |table: &str| -> i64 {
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap_or(0)
        };
        let free_ratio = if page_count > 0 {
            freelist as f64 / page_count as f64
        } else {
            0.0
        };
        json!({
            "ok": quick.eq_ignore_ascii_case("ok"),
            "quickCheck": quick,
            "pageSize": page_size,
            "pageCount": page_count,
            "freelistCount": freelist,
            "freeRatio": (free_ratio * 1000.0).round() / 1000.0,
            "journalMode": journal,
            "tables": {
                "sessions": count("sessions"),
                "messages": count("messages"),
                "runs": count("runs"),
                "audit": count("audit"),
                "memories": count("memories"),
                "usage": count("usage"),
                "ragVectors": count("rag_vectors"),
            }
        })
    }

    /// Runs ANALYZE, PRAGMA optimize and a WAL checkpoint; optionally VACUUMs to reclaim free pages.
    pub fn optimize(&self, vacuum: bool) -> Result<Value, String> {
        let conn = self.conn()?;
        let quick_before: String = conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .unwrap_or_default();
        let page_count_before: i64 = conn
            .query_row("PRAGMA page_count", [], |r| r.get(0))
            .unwrap_or(0);
        let freelist_before: i64 = conn
            .query_row("PRAGMA freelist_count", [], |r| r.get(0))
            .unwrap_or(0);
        conn.execute_batch("ANALYZE; PRAGMA optimize;")
            .map_err(|e| format!("Optimisation SQLite : {e}"))?;
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        let mut vacuumed = false;
        if vacuum {
            conn.execute_batch("VACUUM;")
                .map_err(|e| format!("VACUUM SQLite : {e}"))?;
            vacuumed = true;
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
        let quick_after: String = conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .unwrap_or_default();
        let page_count_after: i64 = conn
            .query_row("PRAGMA page_count", [], |r| r.get(0))
            .unwrap_or(0);
        let freelist_after: i64 = conn
            .query_row("PRAGMA freelist_count", [], |r| r.get(0))
            .unwrap_or(0);
        let ratio = |pages: i64, free: i64| -> f64 {
            if pages > 0 {
                free as f64 / pages as f64
            } else {
                0.0
            }
        };
        Ok(json!({
            "vacuumed": vacuumed,
            "quickCheckBefore": quick_before,
            "quickCheck": quick_after,
            "ok": quick_after.eq_ignore_ascii_case("ok"),
            "freelistBefore": freelist_before,
            "freelistAfter": freelist_after,
            "freeRatioBefore": (ratio(page_count_before, freelist_before) * 1000.0).round() / 1000.0,
            "freeRatioAfter": (ratio(page_count_after, freelist_after) * 1000.0).round() / 1000.0,
        }))
    }

    // ------------------------------------------------------------ usage (observability)
    pub fn usage_add(
        &self,
        run_id: Option<&str>,
        provider_id: &str,
        model: &str,
        kind: &str,
        prompt_tokens: i64,
        completion_tokens: i64,
        cost_usd: f64,
    ) {
        let Ok(conn) = self.conn() else { return };
        let total = (prompt_tokens + completion_tokens).max(0);
        let _ = conn.execute(
            "INSERT INTO usage(ts,run_id,provider_id,model,kind,prompt_tokens,completion_tokens,total_tokens,cost_usd) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![now_ms(), run_id, provider_id, model, kind, prompt_tokens.max(0), completion_tokens.max(0), total, cost_usd.max(0.0)],
        );
    }

    pub fn usage_for_project(&self, project: &str) -> (i64, f64) {
        let Ok(conn) = self.conn() else {
            return (0, 0.0);
        };
        conn.query_row(
            "SELECT COALESCE(SUM(u.total_tokens),0), COALESCE(SUM(u.cost_usd),0) FROM usage u JOIN runs r ON r.id=u.run_id JOIN sessions s ON s.id=r.session_id WHERE s.project=?1",
            params![project],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)),
        )
        .unwrap_or((0, 0.0))
    }

    pub fn usage_for_employee(&self, employee_id: &str) -> (i64, f64) {
        let Ok(conn) = self.conn() else {
            return (0, 0.0);
        };
        conn.query_row(
            "SELECT COALESCE(SUM(u.total_tokens),0), COALESCE(SUM(u.cost_usd),0) FROM usage u JOIN runs r ON r.id=u.run_id JOIN sessions s ON s.id=r.session_id WHERE s.employee_id=?1",
            params![employee_id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)),
        )
        .unwrap_or((0, 0.0))
    }

    pub fn usage_for_workflow(&self, workflow_id: &str) -> (i64, f64) {
        let Ok(conn) = self.conn() else {
            return (0, 0.0);
        };
        conn.query_row(
            "SELECT COALESCE(SUM(u.total_tokens),0), COALESCE(SUM(u.cost_usd),0) FROM usage u JOIN runs r ON r.id=u.run_id WHERE r.origin=?1",
            params![workflow_id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)),
        )
        .unwrap_or((0, 0.0))
    }

    /// Returns cumulative usage (tokens, cost USD) for all runs belonging to a session.
    pub fn session_usage(&self, session_id: &str) -> (i64, f64) {
        let Ok(conn) = self.conn() else {
            return (0, 0.0);
        };
        conn.query_row(
            "SELECT COALESCE(SUM(u.total_tokens),0), COALESCE(SUM(u.cost_usd),0) FROM usage u JOIN runs r ON r.id=u.run_id WHERE r.session_id=?1",
            params![session_id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)),
        )
        .unwrap_or((0, 0.0))
    }

    /// Stable CSV export of usage grouped by provider/model/kind.
    pub fn usage_csv(&self, days: i64) -> Result<String, String> {
        let conn = self.conn()?;
        let cutoff = if days <= 0 {
            0
        } else {
            now_ms() - days.clamp(1, 3650) * 86_400_000
        };
        let mut csv = String::from(
            "provider_id,model,kind,count,prompt_tokens,completion_tokens,total_tokens,cost_usd\n",
        );
        let mut stmt = conn
            .prepare(
                "SELECT COALESCE(provider_id,''), COALESCE(model,''), kind, COUNT(*), COALESCE(SUM(prompt_tokens),0), COALESCE(SUM(completion_tokens),0), COALESCE(SUM(total_tokens),0), COALESCE(SUM(cost_usd),0) FROM usage WHERE ts >= ?1 GROUP BY provider_id, model, kind ORDER BY provider_id, model, kind",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![cutoff], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, f64>(7)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\"").replace('\n', " "));
            csv.push_str(&format!(
                "{},{},{},{},{},{},{},{:.6}\n",
                esc(&row.0),
                esc(&row.1),
                esc(&row.2),
                row.3,
                row.4,
                row.5,
                row.6,
                row.7
            ));
        }
        Ok(csv)
    }

    pub fn usage_summary(&self, days: i64) -> Value {
        let Ok(conn) = self.conn() else {
            return json!({"total": {}, "byModel": []});
        };
        let cutoff = if days <= 0 {
            0
        } else {
            now_ms() - days.clamp(1, 3650) * 86_400_000
        };
        let mut by_model = Vec::new();
        let mut total_tokens = 0i64;
        let mut total_cost = 0.0f64;
        let mut total_runs = 0i64;
        if let Ok(mut stmt) = conn.prepare(
            "SELECT COALESCE(provider_id,''), COALESCE(model,''), kind, COUNT(*), COALESCE(SUM(prompt_tokens),0), COALESCE(SUM(completion_tokens),0), COALESCE(SUM(total_tokens),0), COALESCE(SUM(cost_usd),0) FROM usage WHERE ts >= ?1 GROUP BY provider_id, model, kind ORDER BY SUM(total_tokens) DESC",
        ) {
            if let Ok(rows) = stmt.query_map(params![cutoff], |r| {
                Ok(json!({
                    "providerId": r.get::<_, String>(0)?, "model": r.get::<_, String>(1)?,
                    "kind": r.get::<_, String>(2)?, "count": r.get::<_, i64>(3)?,
                    "promptTokens": r.get::<_, i64>(4)?, "completionTokens": r.get::<_, i64>(5)?,
                    "totalTokens": r.get::<_, i64>(6)?, "costUsd": r.get::<_, f64>(7)?
                }))
            }) {
                for v in rows.flatten() {
                    total_tokens += v["totalTokens"].as_i64().unwrap_or(0);
                    total_cost += v["costUsd"].as_f64().unwrap_or(0.0);
                    total_runs += v["count"].as_i64().unwrap_or(0);
                    by_model.push(v);
                }
            }
        }
        json!({
            "days": days,
            "total": {"count": total_runs, "totalTokens": total_tokens, "costUsd": (total_cost * 1_000_000.0).round() / 1_000_000.0},
            "byModel": by_model
        })
    }

    // ------------------------------------------------------------ local RAG vector index
    pub fn rag_vectors_all(&self) -> Vec<Value> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, kind, ref, chunk_hash, text, embedding, updated_at FROM rag_vectors",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "kind": r.get::<_, String>(1)?,
                "ref": r.get::<_, String>(2)?,
                "chunkHash": r.get::<_, String>(3)?,
                "text": r.get::<_, String>(4)?,
                "embedding": serde_json::from_str::<Vec<f32>>(&r.get::<_, String>(5)?).unwrap_or_default(),
                "updatedAt": r.get::<_, i64>(6)?
            }))
        }) else {
            return Vec::new();
        };
        rows.filter_map(|x| x.ok()).collect()
    }

    /// Applies pending vector upserts and deletions in one transaction.
    pub fn rag_vectors_apply(
        &self,
        upserts: &[(String, String, String, String, Vec<f32>)],
        delete_ids: &[i64],
    ) -> Result<(), String> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let now = now_ms();
        for (kind, r, hash, text, emb) in upserts {
            let emb_json = serde_json::to_string(emb).map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO rag_vectors(kind,ref,chunk_hash,text,embedding,updated_at) VALUES(?1,?2,?3,?4,?5,?6)
                 ON CONFLICT(kind,ref,chunk_hash) DO UPDATE SET text=excluded.text, embedding=excluded.embedding, updated_at=excluded.updated_at",
                params![kind, r, hash, text, emb_json, now],
            )
            .map_err(|e| e.to_string())?;
        }
        for id in delete_ids {
            tx.execute("DELETE FROM rag_vectors WHERE id=?1", params![id])
                .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn rag_vectors_count(&self) -> i64 {
        self.conn()
            .ok()
            .and_then(|c| {
                c.query_row("SELECT count(*) FROM rag_vectors", [], |r| r.get(0))
                    .ok()
            })
            .unwrap_or(0)
    }

    pub fn rag_vectors_clear_kind(&self, kind: &str) {
        if let Ok(conn) = self.conn() {
            let _ = conn.execute("DELETE FROM rag_vectors WHERE kind=?1", params![kind]);
        }
    }

    // ------------------------------------------------------------ global FTS5 search
    pub fn search_global(&self, query: &str, limit: i64) -> Result<Vec<Value>, String> {
        let conn = self.conn()?;
        let dirty: Option<i64> = conn
            .query_row("SELECT dirty FROM search_dirty WHERE k=1", [], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        if dirty.unwrap_or(1) != 0 {
            rebuild_search_index(&conn)?;
        }
        let terms: Vec<String> = query
            .split_whitespace()
            .map(|w| w.replace(['"', '*', '(', ')', ':', '^'], " "))
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty())
            .collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let matcher = terms
            .iter()
            .map(|w| format!("\"{}\"*", w))
            .collect::<Vec<_>>()
            .join(" AND ");
        let mut stmt = conn
            .prepare("SELECT kind, ref, title, snippet(search_fts, 3, '', '', '…', 18) FROM search_fts WHERE search_fts MATCH ?1 ORDER BY bm25(search_fts) LIMIT ?2")
            .map_err(|e| format!("Recherche FTS5 : {e}"))?;
        let rows = stmt
            .query_map(params![matcher, limit.clamp(1, 100)], |r| {
                Ok(json!({
                    "kind": r.get::<_, String>(0)?,
                    "ref": r.get::<_, String>(1)?,
                    "title": r.get::<_, String>(2)?,
                    "snippet": r.get::<_, String>(3)?
                }))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(|x| x.ok()).collect())
    }

    pub fn prune(&self, retention_days: i64) -> Result<Value, String> {
        if retention_days <= 0 {
            return Ok(
                json!({"messages": 0, "audit": 0, "runs": 0, "sessions": 0, "retentionDays": 0}),
            );
        }
        let cutoff = now_ms() - retention_days.clamp(1, 3650) * 86_400_000;
        let mut res = self.prune_before(cutoff, true)?;
        res["retentionDays"] = json!(retention_days);
        Ok(res)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(tag: &str) -> AgentStore {
        let base = std::env::temp_dir().join(format!(
            "wroom-agentdb-{tag}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let store = AgentStore::new(&base);
        store.init().unwrap();
        store
    }

    #[test]
    fn redacts_secrets_in_audit_arguments() {
        let v = redact_args(
            &json!({"password": "p", "nested": {"api_key": "k", "ok": "x"}, "list": [{"token": "t"}]}),
        );
        assert_eq!(v["password"], "•••");
        assert_eq!(v["nested"]["api_key"], "•••");
        assert_eq!(v["nested"]["ok"], "x");
        assert_eq!(v["list"][0]["token"], "•••");
    }

    #[test]
    fn sessions_runs_messages_audit_and_policies_roundtrip() {
        let store = temp_store("crud");
        let sid = store.session_create("Ma session", None).unwrap();
        let rid = store
            .run_create(&sid, "Objectif", "ui", None, None, None, None, None)
            .unwrap();
        store
            .message_add(&sid, Some(&rid), "user", "bonjour", None, None, None)
            .unwrap();
        store
            .message_add(
                &sid,
                Some(&rid),
                "assistant",
                "",
                Some(&json!([{"id": "c1", "name": "t", "arguments": {}}])),
                None,
                None,
            )
            .unwrap();
        store
            .message_add(&sid, Some(&rid), "tool", "ok", None, Some("c1"), Some("t"))
            .unwrap();
        let msgs = store.messages_list(&sid, Some(&rid)).unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[2]["toolName"], "t");
        assert_eq!(store.run_cancelled(&rid), false);
        store
            .run_update(
                &rid,
                &[
                    ("steps", json!(2)),
                    ("status", json!("completed")),
                    ("result", json!("fini")),
                ],
            )
            .unwrap();
        let run = store.run_get(&rid).unwrap();
        assert_eq!(run["status"], "completed");
        assert_eq!(run["steps"], 2);
        store.audit_add(
            Some(&rid),
            Some(&sid),
            "tool",
            Some("t"),
            Some(&json!({"a": 1})),
            Some("approved"),
            "ok",
            Some("résultat"),
            Some(12),
        );
        let audit = store.audit_list(10, Some("t"), Some("ok")).unwrap();
        assert_eq!(audit.len(), 1);
        assert_eq!(audit[0]["tool"], "t");
        store.policy_set("run_shell", "allow").unwrap();
        assert_eq!(store.policy_get("run_shell").as_deref(), Some("allow"));
        store.policy_set("run_shell", "default").unwrap();
        assert!(store.policy_get("run_shell").is_none());
        store.kv_set("maxSteps", "9").unwrap();
        assert_eq!(store.kv_get("maxSteps").as_deref(), Some("9"));
        assert!(store.run_cancel(&rid) == Ok(false));
        let pruned = store.prune_before(now_ms() + 10_000, false).unwrap();
        assert!(pruned["messages"].as_u64().unwrap_or(0) >= 3);
        store.session_delete(&sid).unwrap();
        assert!(store.session_get(&sid).is_none());
    }

    #[test]
    fn eval_cases_and_results_roundtrip() {
        let store = temp_store("evals");
        let cid = store
            .eval_case_save(
                None,
                "Recherche Aube",
                "Cherche les visuels Aube",
                &["web_search".to_string(), "web_search".to_string()],
                &["run_shell".to_string()],
                "packshot",
                None,
                Some("openrouter"),
                Some("model-x"),
                true,
            )
            .unwrap();
        let c = store.eval_case_get(&cid).unwrap();
        assert_eq!(c["expectTools"], json!(["web_search"]));
        assert_eq!(c["forbidTools"], json!(["run_shell"]));
        assert_eq!(c["providerId"], "openrouter");
        assert_eq!(c["enabled"], true);
        store
            .eval_case_save(
                Some(&cid),
                "Recherche Aube v2",
                "Cherche mieux",
                &[],
                &[],
                "",
                None,
                None,
                None,
                false,
            )
            .unwrap();
        assert_eq!(
            store.eval_case_get(&cid).unwrap()["name"],
            "Recherche Aube v2"
        );
        assert_eq!(store.eval_case_get(&cid).unwrap()["enabled"], false);
        assert_eq!(store.eval_cases_list().len(), 1);

        let rid = store
            .eval_result_create(
                Some(&cid),
                "Recherche Aube",
                None,
                Some("openrouter"),
                Some("model-x"),
            )
            .unwrap();
        let running = store.eval_result_get(&rid).unwrap();
        assert_eq!(running["status"], "running");
        assert_eq!(running["passed"], false);
        assert_eq!(running["checks"], json!([]));
        store
            .eval_result_set_run(&rid, "run_123", "ses_123")
            .unwrap();
        store
            .eval_result_finish(
                &rid,
                "completed",
                true,
                &json!([{"name": "completed", "ok": true}]),
                None,
                1200,
                0.0042,
                2300,
            )
            .unwrap();
        let done = store.eval_result_get(&rid).unwrap();
        assert_eq!(done["status"], "completed");
        assert_eq!(done["passed"], true);
        assert_eq!(done["runId"], "run_123");
        assert_eq!(done["sessionId"], "ses_123");
        assert_eq!(done["tokens"], 1200);
        assert!((done["costUsd"].as_f64().unwrap() - 0.0042).abs() < 1e-9);
        assert_eq!(done["durationMs"], 2300);
        assert!(done["endedAt"].as_i64().unwrap_or(0) > 0);
        assert_eq!(store.eval_results_list(10).len(), 1);
        assert!(store.eval_case_delete(&cid).unwrap());
        assert!(store.eval_case_get(&cid).is_none());
        // Les résultats passés restent dans l'historique après suppression du scénario.
        assert_eq!(store.eval_results_list(10).len(), 1);
    }

    #[test]
    fn goals_workflows_skills_and_memories_roundtrip() {
        let store = temp_store("gwsm");
        let gid = store
            .goal_save(
                None,
                "Objectif test",
                "desc",
                "active",
                25,
                &json!([{"text": "étape 1", "done": false}]),
            )
            .unwrap();
        assert_eq!(store.goal_get(&gid).unwrap()["progress"], 25);
        let wid = store
            .workflow_save(
                None,
                "Routine",
                true,
                "interval",
                &json!({"intervalMinutes": 15}),
                "Résume",
                None,
            )
            .unwrap();
        assert_eq!(store.workflow_get(&wid).unwrap()["triggerKind"], "interval");
        store.workflow_set_state(&wid, &json!({"seen": ["a"]}));
        assert_eq!(
            store.workflow_get(&wid).unwrap()["triggerState"]["seen"][0],
            "a"
        );
        store
            .skill_save("mon_outil", "desc", "bash", "echo ok")
            .unwrap();
        assert_eq!(store.skill_get("mon_outil").unwrap()["language"], "bash");
        store
            .skill_delete(
                &store.skill_get("mon_outil").unwrap()["id"]
                    .as_str()
                    .unwrap(),
            )
            .unwrap();
        assert!(store.skill_get("mon_outil").is_none());
        let mid = store
            .memory_add("Wroom est local-first", "notes", Some(&[1.0, 0.0]))
            .unwrap();
        assert!(mid > 0);
        assert_eq!(store.memories_all().len(), 1);
        store.memory_delete(mid).unwrap();
        assert!(store.memories_all().is_empty());
        let backup = std::env::temp_dir().join(format!("wroom-agentdb-backup-{}.db", now_ms()));
        store.backup_to(&backup).unwrap();
        assert!(backup.is_file() && std::fs::metadata(&backup).unwrap().len() > 0);
        let _ = std::fs::remove_file(&backup);
    }
    #[test]
    fn spaces_ideas_and_memory_update_roundtrip() {
        let store = temp_store("spaces-ideas");
        store.init().unwrap();
        let sp = store
            .space_save(
                None,
                "Tracker",
                "Suivi",
                "📊",
                "<h1>Hi</h1>",
                Some(&json!({"count": 2})),
            )
            .unwrap();
        let id = sp["id"].as_str().unwrap();

        store.space_set_state(id, &json!({"count": 5})).unwrap();
        let got = store.space_get(id).unwrap();
        assert_eq!(got["state"]["count"], 5);
        assert_eq!(got["html"], "<h1>Hi</h1>");
        store
            .space_save(Some(id), "Tracker 2", "Suivi", "📊", "<h1>Bye</h1>", None)
            .unwrap();
        assert_eq!(store.space_get(id).unwrap()["title"], "Tracker 2");
        store.space_delete(id).unwrap();
        assert!(store.space_get(id).is_none());

        let idea = store
            .idea_save(None, "Idée", "Desc", "new", "manual")
            .unwrap();
        let iid = idea["id"].as_str().unwrap();
        store
            .idea_save(Some(iid), "Idée", "Desc", "done", "manual")
            .unwrap();
        assert_eq!(store.ideas_list()[0]["status"], "done");
        store.idea_delete(iid).unwrap();

        let mid = store.memory_add("ancien", "tag", None).unwrap();
        store
            .memory_update(mid, "nouveau", "tag2", Some(&[0.1, 0.2]))
            .unwrap();
        let mem = store
            .memories_all()
            .into_iter()
            .find(|m| m["id"] == mid)
            .unwrap();
        assert_eq!(mem["text"], "nouveau");
        assert_eq!(mem["tags"], "tag2");
        assert!(mem["embedding"].is_array());
        let _ = std::fs::remove_dir_all(&store.path.parent().unwrap());
    }
    #[test]
    fn migrates_old_agent_step_and_token_defaults_once() {
        let store = temp_store("limits-migration");
        store.init().unwrap();
        store.kv_set("maxSteps", "12").unwrap();
        store.kv_set("maxTokensPerRun", "60000").unwrap();
        let conn = store.conn().unwrap();
        conn.execute("DELETE FROM kv WHERE key='migration:agentLimitsV2'", [])
            .unwrap();
        drop(conn);
        store.init().unwrap();
        assert_eq!(store.kv_get("maxSteps").as_deref(), Some("30"));
        assert_eq!(store.kv_get("maxTokensPerRun").as_deref(), Some("120000"));
        // A later deliberate choice of 12 is kept across restarts.
        store.kv_set("maxSteps", "12").unwrap();
        store.init().unwrap();
        assert_eq!(store.kv_get("maxSteps").as_deref(), Some("12"));
        let _ = std::fs::remove_dir_all(&store.path.parent().unwrap());
    }
    #[test]
    fn session_rename_and_fork_copy_messages() {
        let store = temp_store("session-fork");
        store.init().unwrap();
        let sid = store.session_create("Principale", None).unwrap();
        store
            .message_add(&sid, None, "user", "Question 1", None, None, None)
            .unwrap();
        store
            .message_add(&sid, None, "assistant", "Réponse 1", None, None, None)
            .unwrap();
        store.session_rename(&sid, "Projet X").unwrap();
        assert_eq!(store.session_get(&sid).unwrap()["title"], "Projet X");
        let side = store.session_fork(&sid, None, "side", None).unwrap();
        let s = store.session_get(&side).unwrap();
        assert_eq!(s["kind"], "side");
        assert_eq!(s["parentId"], sid);
        assert_eq!(store.messages_list(&side, None).unwrap().len(), 2);
        let branch = store
            .session_fork(&sid, Some(0), "fork", Some("Branche vide"))
            .unwrap();
        assert_eq!(store.session_get(&branch).unwrap()["title"], "Branche vide");
        assert_eq!(store.messages_list(&branch, None).unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(&store.path.parent().unwrap());
    }
    #[test]
    fn space_share_versions_refresh_and_restore() {
        let store = temp_store("space-share");
        store.init().unwrap();
        let s = store
            .space_save(
                None,
                "Tracker",
                "v1",
                "📊",
                "<h1>v1</h1>",
                Some(&json!({"n": 1})),
            )
            .unwrap();
        let id = s["id"].as_str().unwrap();
        assert!(s["shareToken"].is_null());
        let (token, edit) = store.space_share(id, false).unwrap();
        assert!(edit.is_none());
        assert!(token.starts_with("spc_"));
        assert_eq!(
            store.space_by_share_token(&token).unwrap()["title"],
            "Tracker"
        );
        let s2 = store
            .space_save(Some(id), "Tracker v2", "v2", "📊", "<h1>v2</h1>", None)
            .unwrap();
        assert_eq!(s2["html"], "<h1>v2</h1>");
        let versions = store.space_versions(id);
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0]["title"], "Tracker");
        let restored = store
            .space_restore_version(id, versions[0]["id"].as_i64().unwrap())
            .unwrap();
        assert_eq!(restored["title"], "Tracker");
        assert_eq!(restored["html"], "<h1>v1</h1>");
        assert_eq!(restored["state"]["n"], 1);
        store.space_set_refresh(id, 15).unwrap();
        let due = store.spaces_due_for_refresh(now_ms());
        assert_eq!(due.len(), 1);
        store.space_mark_refreshed(id);
        assert!(store.spaces_due_for_refresh(now_ms()).is_empty());
        store.space_unshare(id).unwrap();
        assert!(store.space_by_share_token(&token).is_none());
        let _ = std::fs::remove_dir_all(&store.path.parent().unwrap());
    }
    #[test]
    fn audit_delete_many_and_clear() {
        let store = temp_store("audit-del");
        store.init().unwrap();
        for i in 0..4 {
            store.audit_add(
                None,
                None,
                "tool",
                Some("web_fetch"),
                None,
                None,
                "ok",
                Some(&format!("r{i}")),
                Some(1),
            );
        }
        let items = store.audit_list(10, None, None).unwrap();
        assert_eq!(items.len(), 4);
        assert!(store
            .audit_delete(items[0]["id"].as_i64().unwrap())
            .unwrap());
        let deleted = store
            .audit_delete_many(&[
                items[1]["id"].as_i64().unwrap(),
                items[2]["id"].as_i64().unwrap(),
            ])
            .unwrap();
        assert_eq!(deleted, 2);
        assert_eq!(store.audit_list(10, None, None).unwrap().len(), 1);
        assert_eq!(store.audit_clear_all().unwrap(), 1);
        assert!(store.audit_list(10, None, None).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&store.path.parent().unwrap());
    }
    #[test]
    fn audit_chain_detects_tampering_and_survives_legitimate_delete() {
        let store = temp_store("audit-chain");
        store.audit_add(
            None,
            None,
            "tool",
            Some("a"),
            Some(&json!({"x": 1})),
            Some("allowed"),
            "ok",
            Some("r1"),
            Some(12),
        );
        store.audit_add(
            None,
            None,
            "tool",
            Some("b"),
            None,
            Some("allowed"),
            "ok",
            Some("r2"),
            None,
        );
        let ok = store.audit_verify().unwrap();
        assert_eq!(ok["ok"], true, "{ok}");
        assert_eq!(ok["checked"], 2);
        // direct tampering without the HMAC key is detected
        let conn = store.conn().unwrap();
        conn.execute("UPDATE audit SET result='falsifié' WHERE id=1", [])
            .unwrap();
        let bad = store.audit_verify().unwrap();
        assert_eq!(bad["ok"], false, "{bad}");
        assert_eq!(bad["brokenId"], 1);
        // legitimate app deletion re-signs the remaining log
        let entries = store.audit_list(10, None, None).unwrap();
        let first_id = entries.last().unwrap()["id"].as_i64().unwrap();
        assert!(store.audit_delete(first_id).unwrap());
        assert_eq!(store.audit_verify().unwrap()["ok"], true);
    }

    #[test]
    fn global_fts5_search_and_session_meta() {
        let store = temp_store("fts");
        let sid = store.session_create("Recherche projet", None).unwrap();
        store
            .session_set_meta(&sid, "Alpha", "urgent,facture")
            .unwrap();
        let s = store.session_get(&sid).unwrap();
        assert_eq!(s["project"], "Alpha");
        assert_eq!(s["tags"], "urgent,facture");
        assert_eq!(store.session_projects(), vec!["Alpha".to_string()]);
        store
            .message_add(
                &sid,
                None,
                "user",
                "Où est la facture de lumière ?",
                None,
                None,
                None,
            )
            .unwrap();
        let hits = store.search_global("facture", 10).unwrap();
        assert!(
            hits.iter()
                .any(|h| h["kind"] == "message" && h["ref"] == sid.as_str()),
            "{hits:?}"
        );
        assert!(
            hits.iter()
                .any(|h| h["kind"] == "session" && h["title"] == "Recherche projet"),
            "{hits:?}"
        );
        assert!(store
            .search_global("introuvablexyz", 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn usage_summary_and_fine_retention() {
        let store = temp_store("usage-retention");
        store.usage_add(Some("r1"), "openrouter", "model-a", "run", 100, 50, 0.0012);
        store.usage_add(Some("r2"), "openrouter", "model-a", "run", 200, 100, 0.0024);
        let sum = store.usage_summary(30);
        assert_eq!(sum["total"]["totalTokens"], 450);
        assert_eq!(sum["total"]["count"], 2);
        assert_eq!(sum["byModel"][0]["model"], "model-a");
        let sid = store.session_create("Vieille", None).unwrap();
        store
            .message_add(&sid, None, "user", "vieux message", None, None, None)
            .unwrap();
        let res = store.prune_fine(1, 0, 0).unwrap();
        // just created -> not old enough; check config echoed
        assert_eq!(res["messagesDays"], 1);
        assert_eq!(res["auditDays"], 0);
        let res0 = store.prune_fine(0, 0, 0).unwrap();
        assert_eq!(res0["messages"], 0);
        assert_eq!(store.audit_verify().unwrap()["ok"], true);
    }
    #[test]
    fn database_is_sqlcipher_encrypted_and_migrates_plaintext() {
        let base = std::env::temp_dir().join(format!(
            "wroom-sqlcipher-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        let store = AgentStore::new(&base);
        store.init().unwrap();
        let sid = store.session_create("Chiffrée", None).unwrap();
        let raw = std::fs::read(&store.path).unwrap();
        assert!(
            !raw.starts_with(b"SQLite format 3"),
            "agent.db doit être chiffré par SQLCipher"
        );
        let conn = store.conn().unwrap();
        let title: String = conn
            .query_row(
                "SELECT title FROM sessions WHERE id=?1",
                params![sid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(title, "Chiffrée");
        drop(conn);
        let _ = std::fs::remove_dir_all(&base);

        // Legacy plaintext DB migration
        let base2 = std::env::temp_dir().join(format!(
            "wroom-sqlcipher-plain-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::create_dir_all(&base2);
        let db_path = base2.join("agent.db");
        let plain = Connection::open(&db_path).unwrap();
        plain.execute_batch("CREATE TABLE kv(key TEXT PRIMARY KEY, value TEXT NOT NULL); INSERT INTO kv VALUES('legacy','oui');").unwrap();
        drop(plain);
        let store2 = AgentStore::new(&base2);
        store2.init().unwrap();
        let raw2 = std::fs::read(&db_path).unwrap();
        assert!(
            !raw2.starts_with(b"SQLite format 3"),
            "migration SQLCipher attendue"
        );
        assert_eq!(store2.kv_get("legacy").as_deref(), Some("oui"));
        let _ = std::fs::remove_dir_all(&base2);
    }
    #[test]
    fn sqlcipher_key_rotation_rekeys_database() {
        let base =
            std::env::temp_dir().join(format!("wroom-rekey-{}-{}", std::process::id(), now_ms()));
        let store = AgentStore::new(&base);
        store.init().unwrap();
        let sid = store.session_create("Avant rotation", None).unwrap();
        let new_key = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        store.rekey(new_key).unwrap();
        // Old key no longer opens the DB.
        assert!(store.conn().is_err());
        // New key opens it and preserves the data.
        let conn = Connection::open(&store.path).unwrap();
        conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", new_key))
            .unwrap();
        let title: String = conn
            .query_row(
                "SELECT title FROM sessions WHERE id=?1",
                params![sid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(title, "Avant rotation");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn audit_checkpoint_anchors_and_verifies_chain() {
        let base = std::env::temp_dir().join(format!(
            "wroom-audit-checkpoint-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        let store = AgentStore::new(&base);
        store.init().unwrap();
        store.audit_add(
            None,
            None,
            "test",
            Some("demo"),
            None,
            None,
            "ok",
            Some("ancrage"),
            None,
        );
        let cp = store.audit_checkpoint(&base).unwrap();
        let path = std::path::PathBuf::from(cp["path"].as_str().unwrap());
        assert!(path.is_file());
        let ok = store.audit_checkpoint_verify(&path).unwrap();
        assert_eq!(ok["ok"], true);
        // Tampering with the checkpoint HMAC is detected.
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        v["hmac"] = json!("0000");
        let bad = base.join("tampered.json");
        std::fs::write(&bad, v.to_string()).unwrap();
        assert_eq!(store.audit_checkpoint_verify(&bad).unwrap()["ok"], false);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn session_usage_sums_runs_of_session() {
        let store = temp_store("session-usage");
        let sid = store.session_create("Budget", None).unwrap();
        let rid = store
            .run_create(&sid, "goal", "ui", None, None, None, None, None)
            .unwrap();
        store.usage_add(Some(&rid), "openrouter", "m1", "run", 100, 50, 0.001);
        let (tokens, cost) = store.session_usage(&sid);
        assert_eq!(tokens, 150);
        assert!(cost > 0.0009);
    }
    #[test]
    fn concurrent_sqlcipher_writes_are_serialized_without_corruption() {
        let base = std::env::temp_dir().join(format!(
            "wroom-concurrent-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        let store = AgentStore::new(&base);
        store.init().unwrap();
        let mut handles = Vec::new();
        for i in 0..4 {
            let dir = base.clone();
            handles.push(std::thread::spawn(move || {
                let s = AgentStore::new(&dir);
                for j in 0..5 {
                    s.session_create(&format!("Session {i}-{j}"), None).unwrap();
                    s.audit_add(
                        None,
                        None,
                        "test",
                        Some("concurrent"),
                        None,
                        None,
                        "ok",
                        Some("ok"),
                        None,
                    );
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let sessions = store.sessions_list(100).unwrap();
        assert_eq!(sessions.len(), 20);
        assert_eq!(store.audit_verify().unwrap()["ok"], true);
        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn usage_csv_exports_header_and_rows() {
        let store = temp_store("usage-csv");
        store.usage_add(Some("r1"), "openrouter", "model-a", "run", 10, 5, 0.001);
        let csv = store.usage_csv(30).unwrap();
        assert!(csv.starts_with(
            "provider_id,model,kind,count,prompt_tokens,completion_tokens,total_tokens,cost_usd\n"
        ));
        assert!(csv.contains("\"openrouter\",\"model-a\",\"run\",1,10,5,15,0.001000"));
    }
    #[test]
    fn memory_dedup_cleanup_and_scoped_usage() {
        let store = temp_store("memory-v2");
        let id = store.memory_add("Fait important", "tag", None).unwrap();
        assert_eq!(store.memory_find_duplicate("  fait   IMPORTANT "), Some(id));
        store.memory_add("Fait important", "tag2", None).unwrap();
        store.memory_add("   ", "", None).unwrap();
        store.memory_add("Autre fait", "", None).unwrap();
        let removed = store.memory_cleanup().unwrap();
        assert_eq!(removed, 2);
        let all = store.memories_all();
        assert_eq!(all.len(), 2);
        let sid = store.session_create("Projet", None).unwrap();
        store.session_set_meta(&sid, "Alpha", "x").unwrap();
        let rid = store
            .run_create(&sid, "goal", "ui", None, None, None, Some("wf_demo"), None)
            .unwrap();
        store.usage_add(Some(&rid), "openrouter", "m", "run", 100, 50, 0.01);
        assert_eq!(store.usage_for_project("Alpha").0, 150);
        assert_eq!(store.usage_for_workflow("wf_demo").0, 150);
        assert!((store.usage_for_workflow("wf_demo").1 - 0.01).abs() < 1e-9);
    }
    #[test]
    fn connection_pool_reuses_connections_and_checkpoint_roundtrips() {
        let store = temp_store("pool-checkpoint");
        let first = store.conn().unwrap();
        drop(first);
        assert!(
            pooled_idle_for(&store.path) >= 1,
            "la connexion doit retourner au pool"
        );
        let held = store.conn().unwrap();
        let idle_while_held = pooled_idle_for(&store.path);
        drop(held);
        assert!(
            idle_while_held + 1 <= pooled_idle_for(&store.path),
            "une connexion en cache doit être réutilisée"
        );
        for _ in 0..10 {
            let _ = store.kv_get("missing-key");
        }
        assert!(pooled_idle_for(&store.path) >= 1);
        let sid = store.session_create("Checkpoint", None).unwrap();
        let rid = store
            .run_create(&sid, "But", "ui", None, None, None, None, None)
            .unwrap();
        assert_eq!(store.run_get(&rid).unwrap()["hasCheckpoint"], false);
        store
            .run_checkpoint_set(
                &rid,
                &json!({"version": 1, "ts": now_ms(), "messages": [{"role": "user", "content": "x"}], "steps": 2, "tokens": 42}),
            )
            .unwrap();
        let cp = store.run_checkpoint_get(&rid).unwrap();
        assert_eq!(cp["steps"], 2);
        assert_eq!(store.run_get(&rid).unwrap()["hasCheckpoint"], true);
        store.run_checkpoint_clear(&rid);
        assert!(store.run_checkpoint_get(&rid).is_none());
        assert_eq!(store.run_get(&rid).unwrap()["hasCheckpoint"], false);
    }
    #[test]
    fn rag_vectors_apply_replaces_and_deletes() {
        let store = temp_store("rag-vectors");
        let upserts = vec![
            (
                "workspace".to_string(),
                "a.md".to_string(),
                "h1".to_string(),
                "bonjour".to_string(),
                vec![1.0f32, 0.0, 0.0],
            ),
            (
                "library".to_string(),
                "ast_1".to_string(),
                "h2".to_string(),
                "portrait".to_string(),
                vec![0.0f32, 1.0, 0.0],
            ),
        ];
        store.rag_vectors_apply(&upserts, &[]).unwrap();
        assert_eq!(store.rag_vectors_count(), 2);
        let all = store.rag_vectors_all();
        let first_id = all[0]["id"].as_i64().unwrap();
        assert_eq!(all[0]["embedding"].as_array().unwrap().len(), 3);
        store
            .rag_vectors_apply(
                &[(
                    "workspace".to_string(),
                    "a.md".to_string(),
                    "h3".to_string(),
                    "bonjour v2".to_string(),
                    vec![0.5f32, 0.5, 0.0],
                )],
                &[first_id],
            )
            .unwrap();
        assert_eq!(store.rag_vectors_count(), 2);
        store.rag_vectors_clear_kind("library");
        assert_eq!(store.rag_vectors_count(), 1);
    }
    #[test]
    fn concurrent_pool_stress_mixed_reads_and_writes() {
        let store = temp_store("pool-stress");
        let sid = store.session_create("Stress", None).unwrap();
        let mut handles = Vec::new();
        for t in 0..6 {
            let s = store.clone();
            let sid = sid.clone();
            handles.push(std::thread::spawn(move || {
                for i in 0..35 {
                    let _ = s.kv_set(&format!("stress_{t}_{i}"), &i.to_string());
                    let _ = s.kv_get(&format!("stress_{t}_{i}"));
                    let _ = s.message_add(
                        &sid,
                        None,
                        "user",
                        &format!("message {t}-{i}"),
                        None,
                        None,
                        None,
                    );
                    let _ = s.messages_list(&sid, None);
                    let _ = s.session_get(&sid);
                }
            }));
        }
        for h in handles {
            h.join().expect("thread de charge");
        }
        let all = store.messages_list(&sid, None).unwrap();
        assert_eq!(all.len(), 6 * 35);
        assert!(store.kv_get("stress_5_34").is_some());
    }
    #[test]
    fn goal_tasks_dag_validation_and_lifecycle() {
        let store = temp_store("goal-dag");
        let gid = store
            .goal_save(
                None,
                "Campagne Aube",
                "Préparer et publier",
                "active",
                0,
                &json!([]),
            )
            .unwrap();
        let tasks = vec![
            json!({"title": "Recherche", "prompt": "Chercher les visuels"}),
            json!({"title": "Visuel", "prompt": "Générer le packshot", "dependsOn": [0]}),
            json!({"title": "Publication", "prompt": "Publier", "dependsOn": [1]}),
        ];
        let saved = store.goal_tasks_replace(&gid, &tasks).unwrap();
        assert_eq!(saved.len(), 3);
        assert_eq!(saved[0]["status"], "todo");
        assert_eq!(saved[1]["dependsOn"], json!([saved[0]["id"]]));
        assert_eq!(saved[2]["dependsOn"], json!([saved[1]["id"]]));
        assert_eq!(
            store.goal_get(&gid).unwrap()["tasks"]
                .as_array()
                .unwrap()
                .len(),
            3
        );

        // Un cycle, une dépendance inconnue ou une auto-dépendance sont refusés.
        let cycle = vec![
            json!({"title": "A", "dependsOn": [1]}),
            json!({"title": "B", "dependsOn": [0]}),
        ];
        assert!(store.goal_tasks_replace(&gid, &cycle).is_err());
        assert!(store
            .goal_tasks_replace(&gid, &[json!({"title": "A", "dependsOn": [9]})])
            .is_err());
        assert!(store
            .goal_tasks_replace(&gid, &[json!({"title": "A", "dependsOn": [0]})])
            .is_err());
        assert!(store.goal_tasks_replace(&gid, &[]).is_err());
        // Le plan précédent reste intact après un refus.
        assert_eq!(store.goal_tasks_list(&gid).len(), 3);

        let tid = saved[1]["id"].as_str().unwrap().to_string();
        assert!(store.goal_task_claim(&tid, "run_1", "ses_1").unwrap());
        assert!(!store.goal_task_claim(&tid, "run_2", "ses_1").unwrap());
        assert_eq!(store.goal_task_by_run("run_1").unwrap()["id"], tid);
        assert!(store.goal_task_rebind_run(&tid, "run_2", "ses_1").unwrap());
        assert!(store.goal_task_by_run("run_1").is_none());
        assert_eq!(store.goal_task_by_run("run_2").unwrap()["id"], tid);
        // Impossible de replanifier pendant qu'une tâche tourne.
        assert!(store.goal_tasks_replace(&gid, &tasks).is_err());
        assert!(store
            .goal_task_finish(&tid, "failed", None, Some("boom"))
            .unwrap());
        assert_eq!(store.goal_task_get(&tid).unwrap()["error"], "boom");
        assert!(store.goal_task_reset_retry(&tid).unwrap());
        assert_eq!(store.goal_task_get(&tid).unwrap()["status"], "todo");
        assert!(!store.goal_task_reset_retry(&tid).unwrap());

        store.goal_set_orchestration(&gid, "auto", true).unwrap();
        let g = store.goal_get(&gid).unwrap();
        assert_eq!(g["autonomy"], "auto");
        assert_eq!(g["orchestrating"], true);
        store.goal_delete(&gid).unwrap();
        assert!(store.goal_tasks_list(&gid).is_empty());
    }
    #[test]
    fn skills_v2_tracks_source_version_usage_and_enabled() {
        let store = temp_store("skills-v2");
        let id = store
            .skill_save_full(
                "proc_test",
                "desc",
                "procedure",
                "## Étape 1",
                "auto",
                Some("run_1"),
            )
            .unwrap();
        let sk = store.skill_get("proc_test").unwrap();
        assert_eq!(sk["id"], id);
        assert_eq!(sk["source"], "auto");
        assert_eq!(sk["sourceRunId"], "run_1");
        assert_eq!(sk["version"], 1);
        assert_eq!(sk["enabled"], true);
        assert_eq!(sk["usageCount"], 0);
        assert_eq!(sk["code"], "## Étape 1");

        // Même contenu : pas de nouvelle version.
        store
            .skill_save_full(
                "proc_test",
                "desc",
                "procedure",
                "## Étape 1",
                "auto",
                Some("run_2"),
            )
            .unwrap();
        let sk = store.skill_get("proc_test").unwrap();
        assert_eq!(sk["version"], 1);
        assert_eq!(sk["sourceRunId"], "run_2");

        // Contenu modifié : version incrémentée.
        store
            .skill_save_full(
                "proc_test",
                "desc",
                "procedure",
                "## Étape 1\n## Étape 2",
                "auto",
                Some("run_3"),
            )
            .unwrap();
        let sk = store.skill_get("proc_test").unwrap();
        assert_eq!(sk["version"], 2);
        assert_eq!(sk["sourceRunId"], "run_3");

        // Une édition manuelle ne peut pas être rétrogradée en automatique.
        store
            .skill_save("proc_test", "desc", "procedure", "## Étape manuelle")
            .unwrap();
        let sk = store.skill_get("proc_test").unwrap();
        assert_eq!(sk["source"], "manual");
        assert_eq!(sk["sourceRunId"], Value::Null);
        assert_eq!(sk["version"], 3);

        // Statistiques d'usage.
        assert!(store.skill_record_use(&id, true).unwrap());
        assert_eq!(store.skills_record_use(&[id.clone()], false).unwrap(), 1);
        let sk = store.skill_get_by_id(&id).unwrap();
        assert_eq!(sk["usageCount"], 2);
        assert_eq!(sk["successCount"], 1);
        assert_eq!(sk["failureCount"], 1);
        assert!(sk["lastUsedAt"].as_i64().unwrap_or(0) > 0);

        // Activation / désactivation.
        assert!(store.skill_set_enabled(&id, false).unwrap());
        assert_eq!(store.skill_get_by_id(&id).unwrap()["enabled"], false);
        assert_eq!(store.skills_list()[0]["enabled"], false);
        assert!(!store.skill_set_enabled("skl_missing", true).unwrap());
        assert!(store.skill_get("absent").is_none());
    }
    #[test]
    fn agent_profiles_crud_goal_assignment_and_run_link() {
        let store = temp_store("agent-profiles");
        let id = store
            .agent_profile_save(
                None,
                "Chercheur",
                "Recherche & synthèse",
                "Cite tes sources.",
                Some("openrouter"),
                Some("model-x"),
                &[
                    "web_search".to_string(),
                    "read_file".to_string(),
                    " web_search ".to_string(),
                ],
                16,
                "#3b82f6",
                true,
            )
            .unwrap();
        let p = store.agent_profile_get(&id).unwrap();
        assert_eq!(p["name"], "Chercheur");
        assert_eq!(p["providerId"], "openrouter");
        assert_eq!(p["model"], "model-x");
        assert_eq!(p["tools"], json!(["web_search", "read_file"]));
        assert_eq!(p["maxSteps"], 16);
        assert_eq!(p["enabled"], true);
        assert_eq!(store.agent_profiles_list().len(), 1);
        assert!(store
            .agent_profile_save(None, "Chercheur", "", "", None, None, &[], 12, "", true)
            .is_err());

        store
            .agent_profile_save(
                Some(&id),
                "Chercheur Aube",
                "Recherche",
                "Nouvelle consigne",
                None,
                None,
                &[],
                60,
                "#112233",
                false,
            )
            .unwrap();
        let p = store.agent_profile_get(&id).unwrap();
        assert_eq!(p["name"], "Chercheur Aube");
        assert_eq!(p["providerId"], Value::Null);
        assert_eq!(p["tools"], json!([]));
        assert_eq!(p["enabled"], false);
        assert_eq!(p["maxSteps"], 60);
        assert!(store.agent_profile_set_enabled(&id, true).unwrap());
        assert_eq!(store.agent_profile_get(&id).unwrap()["enabled"], true);

        // Affectation d'une tâche DAG à un profil.
        let gid = store
            .goal_save(None, "Campagne", "", "active", 0, &json!([]))
            .unwrap();
        let tasks = vec![
            json!({"title": "Recherche", "agentId": id}),
            json!({"title": "Rédaction"}),
        ];
        let saved = store.goal_tasks_replace(&gid, &tasks).unwrap();
        assert_eq!(saved[0]["agentId"], id);
        assert_eq!(saved[1]["agentId"], Value::Null);
        assert_eq!(store.goal_tasks_list(&gid)[0]["agentId"], json!(id));
        assert!(store
            .goal_tasks_replace(&gid, &[json!({"title": "X", "agentId": "prof_missing"})])
            .is_err());

        // Lien run → profil (agentId) relu par run_get et runs_list.
        let sid = store.session_create("Session profil", None).unwrap();
        let rid = store
            .run_create(&sid, "Tâche", "goal_task", None, None, None, None, None)
            .unwrap();
        store.run_update(&rid, &[("agent_id", json!(id))]).unwrap();
        assert_eq!(store.run_get(&rid).unwrap()["agentId"], id);
        assert_eq!(
            store.runs_list(Some(&sid), 1, false).unwrap()[0]["agentId"],
            id
        );

        // Supprimer le profil détache les tâches mais conserve l'historique des runs.
        assert!(store.agent_profile_delete(&id).unwrap());
        assert!(store.agent_profile_get(&id).is_none());
        assert_eq!(store.goal_tasks_list(&gid)[0]["agentId"], Value::Null);
        assert_eq!(store.run_get(&rid).unwrap()["agentId"], id);
    }
}
