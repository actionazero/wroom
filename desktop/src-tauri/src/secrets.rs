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

pub fn keyring_available() -> bool {
    static AVAIL: OnceLock<bool> = OnceLock::new();
    *AVAIL.get_or_init(|| match keyring::Entry::new(SERVICE, "__wroom_probe__") {
        Ok(e) => match e.get_password() {
            Ok(_) => true,
            Err(keyring::Error::NoEntry) => true,
            Err(_) => false,
        },
        Err(_) => false,
    })
}

pub fn set_secret(id: &str, value: &str) -> Result<(), String> {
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

pub fn get_secret(id: &str) -> Option<String> {
    if keyring_available() {
        if let Ok(e) = keyring::Entry::new(SERVICE, id) {
            match e.get_password() {
                Ok(v) if !v.is_empty() => return Some(v),
                _ => {}
            }
        }
    }
    load_fallback().get(id).cloned().filter(|s| !s.is_empty())
}

pub fn has_secret(id: &str) -> bool {
    get_secret(id).map(|s| !s.is_empty()).unwrap_or(false)
}

pub fn delete_secret(id: &str) {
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
