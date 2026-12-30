// API keys and secrets are kept in the OS keyring (Secret Service on Linux) and never in state.json.
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

const SERVICE: &str = "app.wroom.desktop";

fn fallback_path() -> PathBuf {
    // Keep the keyring fallback outside the data directory (where agent.db/workspace.db live)
    // so copying the data directory alone does not copy the encryption keys with the databases.
    let base = dirs::config_dir()
        .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")))
        .join("wroom");
    let _ = fs::create_dir_all(&base);
    let new_path = base.join("secrets.json");
    // One-time migration from the legacy location (same folder as the data).
    if !new_path.exists() {
        if let Some(legacy_base) = dirs::data_dir() {
            let legacy = legacy_base.join("wroom").join("secrets.json");
            if legacy.is_file() {
                if let Ok(raw) = fs::read_to_string(&legacy) {
                    let _ = fs::write(&new_path, raw);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = fs::set_permissions(&new_path, fs::Permissions::from_mode(0o600));
                    }
                    let _ = fs::remove_file(&legacy);
                }
            }
        }
    }
    new_path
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

pub fn set_secret(id: &str, value: &str) -> Result<(), String> {
    if cfg!(test) {
        if let Ok(mut map) = test_store().lock() {
            map.insert(id.to_string(), value.to_string());
        }
        return Ok(());
    }
    if keyring_available() {
        match keyring::Entry::new(SERVICE, id).and_then(|e| e.set_password(value)) {
            Ok(()) => {
                let mut map = load_fallback();
                if map.remove(id).is_some() {
                    save_fallback(&map);
                }
                return Ok(());
            }
            Err(e) => return Err(format!("Trousseau système indisponible : {}", e)),
        }
    }
    let mut map = load_fallback();
    map.insert(id.to_string(), value.to_string());
    save_fallback(&map);
    Ok(())
}

/// Reads a secret while distinguishing an absent entry from a transient keyring failure
/// (locked collection, crashed daemon, permission error). Encryption-key callers must use this
/// function so a locked keyring never looks like a missing key and triggers key regeneration.
pub fn get_secret_checked(id: &str) -> Result<Option<String>, String> {
    if cfg!(test) {
        return Ok(test_store()
            .lock()
            .ok()
            .and_then(|m| m.get(id).cloned())
            .filter(|s| !s.is_empty()));
    }
    if keyring_available() {
        match keyring::Entry::new(SERVICE, id) {
            Ok(e) => match e.get_password() {
                Ok(v) if !v.is_empty() => return Ok(Some(v)),
                Ok(_) | Err(keyring::Error::NoEntry) => {}
                Err(e) => {
                    if let Some(v) = load_fallback().get(id).cloned().filter(|s| !s.is_empty()) {
                        return Ok(Some(v));
                    }
                    return Err(e.to_string());
                }
            },
            Err(e) => {
                if let Some(v) = load_fallback().get(id).cloned().filter(|s| !s.is_empty()) {
                    return Ok(Some(v));
                }
                return Err(e.to_string());
            }
        }
    }
    Ok(load_fallback().get(id).cloned().filter(|s| !s.is_empty()))
}

pub fn get_secret(id: &str) -> Option<String> {
    get_secret_checked(id).ok().flatten()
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

pub fn has_secret(id: &str) -> bool {
    get_secret(id).map(|s| !s.is_empty()).unwrap_or(false)
}

pub fn delete_secret(id: &str) {
    if cfg!(test) {
        if let Ok(mut map) = test_store().lock() {
            map.remove(id);
        }
        return;
    }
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
}
