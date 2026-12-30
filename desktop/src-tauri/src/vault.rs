//! Legacy 0.26 openssl-vault unlock + status for the 0.28 continuous encryption.
//!
//! `agent.db` is now encrypted continuously with SQLCipher (key in OS keyring) and the
//! workspace lives in an encrypted SQLCipher store with a memory-backed runtime view.
//! Legacy `agent.db.vault` / `workspace.vault.enc` files created by Wroom 0.26 are still
//! transparently unlocked at startup (and the legacy plaintext workspace is imported into the
//! encrypted workspace store on first use).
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
        "enabled": true,
        "continuous": true,
        "lockedOnDisk": data_dir.join(DB_VAULT).is_file(),
        "dbVault": data_dir.join(DB_VAULT).is_file(),
        "workspaceVault": data_dir.join(WORKSPACE_VAULT).is_file(),
        "note": "Chiffrement continu actif : agent.db (SQLCipher AES-256) et workspace (base chiffrée + vue de travail en mémoire tmpfs)."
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

/// Decrypts legacy 0.26 vault files if present. Returns true when a vault was opened.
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

/// Kept as a compatibility no-op: continuous encryption replaces the exit-time openssl vault.
pub fn lock(_data_dir: &Path) -> Result<bool, String> {
    Ok(false)
}

pub fn lock_with_pass(_data_dir: &Path, _pass: &str) -> Result<bool, String> {
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reports_continuous_encryption() {
        let base =
            std::env::temp_dir().join(format!("wroom-vault-{}", uuid::Uuid::new_v4().simple()));
        let st = status(&base);
        assert_eq!(st["enabled"], true);
        assert_eq!(st["continuous"], true);
        assert!(st["note"].as_str().unwrap().contains("Chiffrement continu"));
    }
}
