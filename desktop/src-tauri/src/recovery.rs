//! SQLCipher recovery-key export/import. The blob contains the agent.db and workspace keys
//! encrypted with a user passphrase (AES-256-CBC + PBKDF2 via openssl) and can restore access
//! to the encrypted databases even if the OS keyring lost or overwrote its entries.
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const PREFIX: &str = "WROOM-RECOVERY-1:";

fn valid_key(k: &str) -> bool {
    let k = k.trim();
    k.len() >= 32 && k.bytes().all(|b| b.is_ascii_hexdigit())
}

fn run_openssl(decrypt: bool, input: &str, passphrase: &str) -> Result<String, String> {
    if passphrase.trim().is_empty() {
        return Err("Mot de passe de récupération requis.".into());
    }
    let base = std::env::temp_dir().join(format!(
        "wroom-recovery-pass-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::write(&base, passphrase.as_bytes())
        .map_err(|e| format!("Fichier mot de passe temporaire : {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o600));
    }
    let mut cmd = Command::new("openssl");
    cmd.args(["enc", "-aes-256-cbc", "-pbkdf2", "-salt", "-base64", "-A"]);
    if decrypt {
        cmd.arg("-d");
    }
    cmd.arg("-pass").arg(format!("file:{}", base.display()));
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_file(&base);
            return Err(format!("openssl indisponible : {e}"));
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&base);
    let out = out?;
    if !out.status.success() {
        return Err(format!(
            "Opération de récupération chiffrée échouée : {}",
            crate::sandbox::truncate_chars(&String::from_utf8_lossy(&out.stderr), 160)
        ));
    }
    String::from_utf8(out.stdout)
        .map(|s| s.trim().to_string())
        .map_err(|e| format!("Réponse openssl invalide : {e}"))
}

pub fn encrypt_recovery(plain: &str, passphrase: &str) -> Result<String, String> {
    if passphrase.trim().chars().count() < 8 {
        return Err("Le mot de passe de récupération doit contenir au moins 8 caractères.".into());
    }
    let token = run_openssl(false, plain, passphrase)?;
    Ok(format!("{PREFIX}{token}"))
}

pub fn decrypt_recovery(blob: &str, passphrase: &str) -> Result<String, String> {
    let token = blob
        .trim()
        .strip_prefix(PREFIX)
        .ok_or("Format de clé de récupération invalide (préfixe WROOM-RECOVERY-1 manquant).")?;
    run_openssl(true, token, passphrase)
}

fn save_recovery_file(data_dir: &Path, blob: &str) -> Result<String, String> {
    let dir = if cfg!(test) {
        data_dir.join("recovery-test")
    } else {
        dirs::config_dir()
            .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| data_dir.to_path_buf()))
            .join("wroom")
            .join("recovery")
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("Dossier récupération : {e}"))?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let path = dir.join(format!("wroom-recovery-{stamp}.wroom"));
    std::fs::write(&path, blob).map_err(|e| format!("Écriture clé de récupération : {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(path.to_string_lossy().to_string())
}

pub fn export_recovery(data_dir: &Path, passphrase: &str) -> Result<Value, String> {
    let agent_key = crate::agent_db::current_db_key()?;
    let workspace_key = crate::workspace::current_workspace_key()?;
    let payload = json!({
        "version": 1,
        "exportedAt": crate::models::now_ms(),
        "agentDbKey": agent_key,
        "workspaceDbKey": workspace_key
    });
    let blob = encrypt_recovery(&payload.to_string(), passphrase)?;
    let path = save_recovery_file(data_dir, &blob)?;
    Ok(json!({
        "blob": blob,
        "path": path,
        "createdAt": crate::models::now_ms(),
        "note": "Conservez ce fichier hors de cet ordinateur : il permet de rouvrir agent.db et workspace.db avec votre mot de passe."
    }))
}

fn validate_key_for_db(path: &Path, key: &str, query: &str) -> Result<(), String> {
    let conn = rusqlite::Connection::open(path).map_err(|e| format!("Base : {e}"))?;
    conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", key))
        .map_err(|e| format!("Clé SQLCipher : {e}"))?;
    conn.query_row(query, [], |r| r.get::<_, i64>(0))
        .map_err(|e| format!("Clé incorrecte ou base illisible : {e}"))?;
    Ok(())
}

pub fn import_recovery(
    data_dir: &Path,
    blob_or_path: &str,
    passphrase: &str,
) -> Result<Value, String> {
    let raw = blob_or_path.trim();
    if raw.is_empty() {
        return Err("Clé de récupération vide.".into());
    }
    let blob = if raw.starts_with(PREFIX) {
        raw.to_string()
    } else {
        let path = Path::new(raw);
        if path.is_file() {
            std::fs::read_to_string(path)
                .map_err(|e| format!("Lecture fichier de récupération : {e}"))?
                .trim()
                .to_string()
        } else {
            raw.to_string()
        }
    };
    let plain = decrypt_recovery(&blob, passphrase)?;
    let parsed: Value = serde_json::from_str(&plain)
        .map_err(|e| format!("Contenu de récupération invalide : {e}"))?;
    let agent_key = parsed["agentDbKey"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    let workspace_key = parsed["workspaceDbKey"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if !valid_key(&agent_key) || !valid_key(&workspace_key) {
        return Err("Clés de récupération invalides.".into());
    }
    let agent_path = data_dir.join("agent.db");
    let ws_path = data_dir.join("workspace.db");
    if agent_path.is_file() {
        validate_key_for_db(
            &agent_path,
            &agent_key,
            "SELECT count(*) FROM sqlite_master",
        )?;
    }
    if ws_path.is_file() {
        validate_key_for_db(
            &ws_path,
            &workspace_key,
            "SELECT count(*) FROM sqlite_master",
        )?;
    }
    crate::secrets::set_secret("agentDbKey", &agent_key)?;
    crate::agent_db::set_cached_db_key(&agent_key);
    crate::secrets::set_secret("workspaceDbKey", &workspace_key)?;
    crate::workspace::set_cached_workspace_key(&workspace_key);
    crate::workspace::unmount(data_dir);
    Ok(json!({
        "restored": true,
        "agentDb": agent_path.is_file(),
        "workspaceDb": ws_path.is_file(),
        "restoredAt": crate::models::now_ms()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_blob_roundtrip_and_wrong_passphrase_rejected() {
        let plain =
            json!({"version":1,"agentDbKey":"a".repeat(64),"workspaceDbKey":"b".repeat(64)})
                .to_string();
        let blob = encrypt_recovery(&plain, "motdepasse-solide").unwrap();
        assert!(blob.starts_with(PREFIX));
        let back = decrypt_recovery(&blob, "motdepasse-solide").unwrap();
        let v: Value = serde_json::from_str(&back).unwrap();
        assert_eq!(v["agentDbKey"], "a".repeat(64));
        assert!(decrypt_recovery(&blob, "mauvais-mot-de-passe").is_err());
        assert!(decrypt_recovery("pas-un-blob", "motdepasse-solide").is_err());
    }

    #[test]
    fn recovery_import_restores_keys_for_existing_databases() {
        let base = std::env::temp_dir().join(format!(
            "wroom-recovery-import-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        let store = crate::agent_db::AgentStore::new(&base);
        store.init().unwrap();
        let rt = crate::workspace::workspace_dir(&base);
        std::fs::write(rt.join("rec.txt"), b"ok").unwrap();
        crate::workspace::sync(&base).unwrap();
        let exported = export_recovery(&base, "recuperation-123").unwrap();
        let blob = exported["blob"].as_str().unwrap().to_string();
        assert!(exported["path"]
            .as_str()
            .unwrap()
            .starts_with(base.to_string_lossy().as_ref()));
        let restored = import_recovery(&base, &blob, "recuperation-123").unwrap();
        assert_eq!(restored["restored"], true);
        crate::workspace::unmount(&base);
        // Data still opens with the imported key (cfg(test) keys are fixed, so simply verify files).
        assert!(base.join("agent.db").is_file());
        let _ = std::fs::remove_dir_all(&base);
    }
}
