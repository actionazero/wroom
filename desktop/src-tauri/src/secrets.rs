// API keys and secrets live in the encrypted connections vault (`connections_vault`),
// stored outside the data directory. Legacy OS keyring entries and the old `secrets.json`
// fallback are migrated transparently on first use or at startup.
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

const SERVICE: &str = "app.wroom.desktop";

fn fallback_path() -> PathBuf {
    // Legacy plaintext fallback (pre-0.55). Kept only to read/migrate/delete old entries.
    let base = dirs::config_dir()
        .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")))
        .join("wroom");
    let _ = fs::create_dir_all(&base);
    base.join("secrets.json")
}

fn load_fallback() -> HashMap<String, String> {
    fs::read_to_string(fallback_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_fallback(map: &HashMap<String, String>) {
    let path = fallback_path();
    if let Ok(s) = serde_json::to_string(map) {
        let _ = fs::write(&path, s);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
    }
}

fn test_store() -> &'static std::sync::Mutex<HashMap<String, String>> {
    static STORE: OnceLock<std::sync::Mutex<HashMap<String, String>>> = OnceLock::new();
    STORE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

pub fn keyring_available() -> bool {
    if cfg!(test) {
        return false;
    }
    // Cache only a successful probe: if the keyring is temporarily locked or the daemon is
    // restarting, later calls retry instead of permanently downgrading to the file fallback.
    static AVAIL: OnceLock<bool> = OnceLock::new();
    if let Some(v) = AVAIL.get() {
        return *v;
    }
    let ok = match keyring::Entry::new(SERVICE, "__wroom_probe__") {
        Ok(e) => match e.get_password() {
            Ok(_) => true,
            Err(keyring::Error::NoEntry) => true,
            Err(_) => false,
        },
        Err(_) => false,
    };
    if ok {
        let _ = AVAIL.set(true);
    }
    ok
}

fn legacy_keyring_get(id: &str) -> Option<String> {
    if !keyring_available() {
        return None;
    }
    keyring::Entry::new(SERVICE, id)
        .ok()
        .and_then(|e| e.get_password().ok())
        .filter(|s| !s.is_empty())
}

fn legacy_get(id: &str) -> Option<String> {
    legacy_keyring_get(id).or_else(|| load_fallback().get(id).cloned().filter(|s| !s.is_empty()))
}

fn legacy_delete(id: &str) {
    if keyring_available() {
        if let Ok(e) = keyring::Entry::new(SERVICE, id) {
            let _ = e.delete_credential();
        }
    }
    let mut map = load_fallback();
    if map.remove(id).is_some() {
        save_fallback(&map);
    }
}

pub fn set_secret(id: &str, value: &str) -> Result<(), String> {
    if cfg!(test) {
        if let Ok(mut map) = test_store().lock() {
            map.insert(id.to_string(), value.to_string());
        }
        return Ok(());
    }
    crate::connections_vault::set(id, value)
}

/// Reads a secret while distinguishing an absent entry from a transient keyring/vault failure
/// (locked keyring or locked connections vault, corrupted vault). Encryption-key callers must
/// use this function so a locked vault never looks like a missing key and triggers key
/// regeneration.
pub fn get_secret_checked(id: &str) -> Result<Option<String>, String> {
    if cfg!(test) {
        return Ok(test_store()
            .lock()
            .ok()
            .and_then(|m| m.get(id).cloned())
            .filter(|s| !s.is_empty()));
    }
    match crate::connections_vault::get(id) {
        Ok(Some(v)) if !v.is_empty() => return Ok(Some(v)),
        Ok(Some(_)) => return Ok(None),
        Err(e) => return Err(e),
        Ok(None) => {}
    }
    // Lazy migration from legacy OS keyring entries (old connector/provider keys, etc.).
    let Some(value) = legacy_get(id) else {
        return Ok(None);
    };
    crate::connections_vault::set(id, &value)?;
    legacy_delete(id);
    Ok(Some(value))
}

pub fn get_secret(id: &str) -> Option<String> {
    get_secret_checked(id).ok().flatten()
}

/// Scoped read used by connector/MCP code paths (worker least privilege): the secret id must
/// belong to the expected owner scope (`connector:<id>`, `mcp:<id>` or `global`).
pub fn get_secret_scoped(id: &str, scope: &str) -> Result<Option<String>, String> {
    if !crate::connections_vault::scope_allows(scope, id) {
        return Err(format!(
            "Accès secret refusé : {id} n'appartient pas à la portée {scope}."
        ));
    }
    get_secret_checked(id)
}

pub fn set_secret_scoped(id: &str, value: &str, scope: &str) -> Result<(), String> {
    if !crate::connections_vault::scope_allows(scope, id) {
        return Err(format!(
            "Accès secret refusé : {id} n'appartient pas à la portée {scope}."
        ));
    }
    set_secret(id, value)
}

pub fn delete_secret_scoped(id: &str, scope: &str) -> Result<bool, String> {
    if !crate::connections_vault::scope_allows(scope, id) {
        return Err(format!(
            "Accès secret refusé : {id} n'appartient pas à la portée {scope}."
        ));
    }
    delete_secret_checked(id)
}

pub fn has_secret_checked(id: &str) -> Result<bool, String> {
    Ok(get_secret_checked(id)?
        .map(|s| !s.is_empty())
        .unwrap_or(false))
}

pub fn has_secret(id: &str) -> bool {
    get_secret(id).map(|s| !s.is_empty()).unwrap_or(false)
}

pub fn vault_locked() -> bool {
    crate::connections_vault::locked()
}

pub fn has_secret_prefix(prefix: &str) -> bool {
    crate::connections_vault::has_prefix(prefix)
}

pub fn delete_secret_checked(id: &str) -> Result<bool, String> {
    if cfg!(test) {
        if let Ok(mut map) = test_store().lock() {
            map.remove(id);
        }
        return Ok(true);
    }
    let deleted = crate::connections_vault::delete(id)?;
    legacy_delete(id);
    Ok(deleted)
}

pub fn delete_secret(id: &str) {
    let _ = delete_secret_checked(id);
}

/// Migrates legacy keyring/fallback entries for known secret ids into the encrypted vault
/// (called at startup for connectors, MCP servers, providers and global secrets).
pub fn migrate_legacy_ids(ids: &[String]) {
    if cfg!(test) {
        return;
    }
    for id in ids {
        if id.trim().is_empty() || crate::connections_vault::has_entry(id) {
            continue;
        }
        let _ = get_secret_checked(id);
    }
}

fn is_valid_encryption_key(key: &str) -> bool {
    let k = key.trim();
    k.len() >= 32 && k.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Resolves SQLCipher key material without ever overwriting an existing key after a transient
/// keyring error. A new key is generated only when the lookup succeeded and explicitly found no
/// entry AND the caller confirmed this is a new/plaintext database (`allow_create`).
pub fn resolve_key_material(
    found: Result<Option<String>, String>,
    allow_create: bool,
    new_key: impl FnOnce() -> String,
    save: impl FnOnce(&str) -> Result<(), String>,
) -> Result<String, String> {
    match found {
        Ok(Some(k)) if is_valid_encryption_key(&k) => Ok(k.trim().to_string()),
        Ok(Some(_)) => Err("Clé de chiffrement invalide dans le trousseau.".into()),
        Err(e) => Err(format!(
            "Trousseau système indisponible ({e}) : clé de chiffrement non lue, aucune nouvelle clé générée."
        )),
        Ok(None) if allow_create => {
            let key = new_key();
            save(&key)?;
            Ok(key)
        }
        Ok(None) => Err(
            "Clé de chiffrement absente du trousseau (trousseau verrouillé ou clé supprimée)."
                .into(),
        ),
    }
}

pub fn backend_name() -> &'static str {
    if keyring_available() {
        "gnome_libsecret"
    } else {
        "file"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn key_resolution_never_regenerates_on_lookup_error_or_existing_db() {
        let saved = Cell::new(false);
        let err = resolve_key_material(
            Err("verrouillé".into()),
            true,
            || "a".repeat(64),
            |_| {
                saved.set(true);
                Ok(())
            },
        );
        assert!(err.is_err());
        assert!(!saved.get());
        let none_existing = resolve_key_material(
            Ok(None),
            false,
            || "b".repeat(64),
            |_| {
                saved.set(true);
                Ok(())
            },
        );
        assert!(none_existing.is_err());
        assert!(!saved.get());
        let created = resolve_key_material(
            Ok(None),
            true,
            || "c".repeat(64),
            |_| {
                saved.set(true);
                Ok(())
            },
        );
        assert_eq!(created.unwrap(), "c".repeat(64));
        assert!(saved.get());
        let existing = resolve_key_material(
            Ok(Some("d".repeat(64))),
            false,
            || unreachable!(),
            |_| unreachable!(),
        )
        .unwrap();
        assert_eq!(existing, "d".repeat(64));
    }

    #[test]
    fn scoped_secret_access_rejects_cross_owner_ids() {
        assert!(get_secret_scoped("connector:a:token", "connector:b").is_err());
        assert!(set_secret_scoped("connector:a:token", "x", "connector:b").is_err());
        assert!(delete_secret_scoped("connector:a:token", "connector:b").is_err());
        assert!(get_secret_scoped("mcp:m1:headers", "mcp:m2").is_err());
        assert!(set_secret_scoped("connector:a:token", "x", "connector:a").is_ok());
        assert_eq!(
            get_secret_scoped("connector:a:token", "connector:a")
                .unwrap()
                .as_deref(),
            Some("x")
        );
    }
}
