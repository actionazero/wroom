//! At-rest encryption vault for `agent.db` and `workspace/`.
//!
//! When a passphrase is stored in the OS keyring (`atRestPassphrase`), Wroom encrypts both the
//! agent database and the workspace on exit (AES-256-CBC + PBKDF2 via openssl, streamed through
//! stdin so the passphrase never appears on the command line) and unlocks them transparently at
//! the next startup. While Wroom is running the working files are necessarily decrypted in the
//! user's data directory (the local-first tools need normal filesystem paths); an unclean crash
//! leaves the plaintext working copies in place, which is documented in the UI.
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const DB_VAULT: &str = "agent.db.vault";
const WORKSPACE_VAULT: &str = "workspace.vault.enc";

pub fn passphrase() -> Option<String> {
    crate::secrets::get_secret("atRestPassphrase").filter(|s| !s.trim().is_empty())
}

pub fn status(data_dir: &Path) -> serde_json::Value {
    serde_json::json!({
        "enabled": passphrase().is_some(),
        "lockedOnDisk": data_dir.join(DB_VAULT).is_file(),
        "dbVault": data_dir.join(DB_VAULT).is_file(),
        "workspaceVault": data_dir.join(WORKSPACE_VAULT).is_file(),
        "note": "Le chiffrement au repos s'applique à la fermeture propre de Wroom et est déverrouillé au démarrage."
    })
}

fn openssl_crypt(decrypt: bool, input: &Path, output: &Path, pass: &str) -> Result<(), String> {
    let mut cmd = Command::new("openssl");
    cmd.arg("enc")
        .arg("-aes-256-cbc")
        .arg("-pbkdf2")
        .arg("-salt");
    if decrypt {
        cmd.arg("-d");
    }
    cmd.arg("-in").arg(input);
    cmd.arg("-out").arg(output);
    cmd.arg("-pass").arg("stdin");
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("openssl introuvable pour le coffre : {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(pass.as_bytes());
        let _ = stdin.write_all(b"\n");
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("Coffre openssl : {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "openssl a échoué : {}",
            crate::sandbox::truncate_chars(&String::from_utf8_lossy(&out.stderr), 200)
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(output, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn checkpoint_db(data_dir: &Path) {
    if let Ok(conn) = rusqlite::Connection::open(data_dir.join("agent.db")) {
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
}

/// Decrypts vault files if present. Returns true when a vault was opened.
pub fn unlock(data_dir: &Path) -> Result<bool, String> {
    unlock_with_pass(data_dir, passphrase().as_deref().unwrap_or(""))
}

pub fn unlock_with_pass(data_dir: &Path, pass: &str) -> Result<bool, String> {
    let db_vault = data_dir.join(DB_VAULT);
    let ws_vault = data_dir.join(WORKSPACE_VAULT);
    if !db_vault.is_file() && !ws_vault.is_file() {
        return Ok(false);
    }
    if pass.trim().is_empty() {
        return Err(
            "Coffre au repos chiffré détecté mais mot de passe absent du trousseau.".into(),
        );
    }
    let mut unlocked = false;
    if db_vault.is_file() {
        let tmp = data_dir.join("agent.db.unlock.tmp");
        openssl_crypt(true, &db_vault, &tmp, pass)?;
        std::fs::rename(&tmp, data_dir.join("agent.db"))
            .map_err(|e| format!("Déverrouillage agent.db : {e}"))?;
        let _ = std::fs::remove_file(&db_vault);
        unlocked = true;
    }
    if ws_vault.is_file() {
        let tmp_tar = data_dir.join("workspace.unlock.tar");
        openssl_crypt(true, &ws_vault, &tmp_tar, pass)?;
        let status = Command::new("tar")
            .arg("-xf")
            .arg(&tmp_tar)
            .arg("-C")
            .arg(data_dir)
            .status()
            .map_err(|e| format!("tar workspace : {e}"))?;
        let _ = std::fs::remove_file(&tmp_tar);
        let _ = std::fs::remove_file(&ws_vault);
        if !status.success() {
            return Err("Extraction du coffre workspace impossible.".into());
        }
        unlocked = true;
    }
    Ok(unlocked)
}

/// Encrypts `agent.db` and `workspace/` on clean exit, then removes the plaintext copies.
pub fn lock(data_dir: &Path) -> Result<bool, String> {
    lock_with_pass(data_dir, passphrase().as_deref().unwrap_or(""))
}

pub fn lock_with_pass(data_dir: &Path, pass: &str) -> Result<bool, String> {
    if pass.trim().is_empty() {
        return Ok(false);
    }
    if !crate::sandbox::binary_available("openssl") {
        return Err("openssl absent : chiffrement au repos impossible.".into());
    }
    let db = data_dir.join("agent.db");
    let ws = data_dir.join("workspace");
    if !db.is_file() && !ws.is_dir() {
        return Ok(false);
    }
    if db.is_file() {
        checkpoint_db(data_dir);
        let db_vault = data_dir.join(DB_VAULT);
        openssl_crypt(false, &db, &db_vault, pass)?;
        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_file(data_dir.join("agent.db-wal"));
        let _ = std::fs::remove_file(data_dir.join("agent.db-shm"));
    }
    if ws.is_dir() {
        let tmp_tar = data_dir.join("workspace.lock.tar");
        let status = Command::new("tar")
            .arg("-cf")
            .arg(&tmp_tar)
            .arg("-C")
            .arg(data_dir)
            .arg("workspace")
            .status()
            .map_err(|e| format!("tar workspace : {e}"))?;
        if !status.success() {
            let _ = std::fs::remove_file(&tmp_tar);
            return Err("Archivage du workspace impossible.".into());
        }
        let ws_vault = data_dir.join(WORKSPACE_VAULT);
        let res = openssl_crypt(false, &tmp_tar, &ws_vault, pass);
        let _ = std::fs::remove_file(&tmp_tar);
        res?;
        std::fs::remove_dir_all(&ws).map_err(|e| format!("Nettoyage workspace : {e}"))?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_roundtrip_encrypts_db_and_workspace() {
        if !crate::sandbox::binary_available("openssl") {
            return;
        }
        let base = std::env::temp_dir().join(format!(
            "wroom-vault-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        std::fs::create_dir_all(base.join("workspace/docs")).unwrap();
        std::fs::write(base.join("agent.db"), b"secret-db-content").unwrap();
        std::fs::write(base.join("workspace/docs/note.txt"), b"bonjour vault").unwrap();
        assert!(lock_with_pass(&base, "motdepasse-test").unwrap());
        assert!(!base.join("agent.db").exists());
        assert!(!base.join("workspace").exists());
        assert!(base.join(DB_VAULT).is_file());
        assert!(base.join(WORKSPACE_VAULT).is_file());
        let enc = std::fs::read(base.join(DB_VAULT)).unwrap();
        assert!(!enc.windows(18).any(|w| w == b"secret-db-content"));
        assert!(unlock_with_pass(&base, "mauvais-mot-de-passe").is_err());
        assert!(unlock_with_pass(&base, "motdepasse-test").unwrap());
        assert_eq!(
            std::fs::read(base.join("agent.db")).unwrap(),
            b"secret-db-content"
        );
        assert_eq!(
            std::fs::read(base.join("workspace/docs/note.txt")).unwrap(),
            b"bonjour vault"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
