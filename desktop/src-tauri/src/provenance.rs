//! Local C2PA-compatible provenance manifests (unsigned: no certificate/private key is required).
//! A sidecar `<media>.c2pa.json` is written next to generated assets with SHA-256, actions, prompt and
//! parent ingredients; `verify_manifest` detects file tampering.
use base64::Engine as _;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn sha256_file(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).map_err(|e| format!("Lecture média : {e}"))?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

pub fn sidecar_path(path: &Path) -> PathBuf {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("media");
    path.with_file_name(format!("{name}.c2pa.json"))
}

fn unsigned_payload(manifest: &Value) -> String {
    let mut copy = manifest.clone();
    if let Some(obj) = copy.as_object_mut() {
        obj.remove("signature");
        obj.remove("signed");
    }
    serde_json::to_string(&copy).unwrap_or_default()
}

fn temp_file(suffix: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let path = std::env::temp_dir().join(format!(
        "wroom-c2pa-{}-{}.{}",
        std::process::id(),
        uuid::Uuid::new_v4().simple(),
        suffix
    ));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(path)
}

fn openssl_run(mut cmd: Command, stdin_data: Option<&[u8]>) -> Result<Vec<u8>, String> {
    cmd.stdin(if stdin_data.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("openssl indisponible : {e}"))?;
    if let (Some(data), Some(mut stdin)) = (stdin_data, child.stdin.take()) {
        let _ = stdin.write_all(data);
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "openssl : {}",
            crate::sandbox::truncate_chars(&String::from_utf8_lossy(&out.stderr), 300)
        ));
    }
    Ok(out.stdout)
}

/// Signs the manifest with a user X.509 certificate/private key (PEM) using openssl.
pub fn sign_manifest_with(
    manifest: &mut Value,
    cert_pem: &str,
    key_pem: &str,
) -> Result<(), String> {
    let payload = unsigned_payload(manifest);
    let key_file = temp_file("key.pem", key_pem.as_bytes())?;
    let mut cmd = Command::new("openssl");
    cmd.args(["dgst", "-sha256", "-sign"]).arg(&key_file);
    let sig = openssl_run(cmd, Some(payload.as_bytes()));
    let _ = std::fs::remove_file(&key_file);
    let sig = sig?;
    let cert_file = temp_file("cert.pem", cert_pem.as_bytes())?;
    let cert_ok = Command::new("openssl")
        .args(["x509", "-in"])
        .arg(&cert_file)
        .args(["-noout", "-subject"])
        .output();
    let subject = cert_ok
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let _ = std::fs::remove_file(&cert_file);
    if subject.is_empty() {
        return Err("Certificat X.509 invalide.".into());
    }
    use sha2::{Digest, Sha256};
    let cert_sha = hex::encode(Sha256::digest(cert_pem.as_bytes()));
    manifest["signed"] = json!(true);
    manifest["signature"] = json!({
        "alg": "x509-sha256",
        "signed": true,
        "value": base64::engine::general_purpose::STANDARD.encode(&sig),
        "certificatePem": cert_pem,
        "certificateSha256": cert_sha,
        "subject": subject
    });
    Ok(())
}

/// Signs with the certificate/private key stored in the OS keyring, if configured.
pub fn sign_manifest_in_place(manifest: &mut Value) -> Result<bool, String> {
    if cfg!(test) {
        return Ok(false);
    }
    let Some(cert) =
        crate::secrets::get_secret("provenanceCertPem").filter(|s| !s.trim().is_empty())
    else {
        return Ok(false);
    };
    let Some(key) = crate::secrets::get_secret("provenanceKeyPem").filter(|s| !s.trim().is_empty())
    else {
        return Ok(false);
    };
    sign_manifest_with(manifest, &cert, &key)?;
    Ok(true)
}

pub fn certificate_status() -> Value {
    let cert = crate::secrets::get_secret("provenanceCertPem").filter(|s| !s.trim().is_empty());
    let has_key = crate::secrets::get_secret("provenanceKeyPem")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let subject = cert.as_ref().and_then(|pem| {
        let file = temp_file("cert.pem", pem.as_bytes()).ok()?;
        let out = Command::new("openssl")
            .args(["x509", "-in"])
            .arg(&file)
            .args(["-noout", "-subject"])
            .output()
            .ok()?;
        let _ = std::fs::remove_file(&file);
        if out.status.success() {
            Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            None
        }
    });
    json!({"configured": cert.is_some() && has_key, "hasCertificate": cert.is_some(), "hasKey": has_key, "subject": subject})
}

pub fn store_certificate(cert_pem: &str, key_pem: &str) -> Result<Value, String> {
    if !cert_pem.contains("BEGIN CERTIFICATE") || !key_pem.contains("PRIVATE KEY") {
        return Err("Certificat X.509 et clé privée PEM requis.".into());
    }
    // Validate pair by signing a test payload.
    let mut test = json!({"probe": true});
    sign_manifest_with(&mut test, cert_pem, key_pem)?;
    crate::secrets::set_secret("provenanceCertPem", cert_pem)?;
    crate::secrets::set_secret("provenanceKeyPem", key_pem)?;
    Ok(certificate_status())
}

pub fn clear_certificate() {
    crate::secrets::delete_secret("provenanceCertPem");
    crate::secrets::delete_secret("provenanceKeyPem");
}

pub fn manifest_for(
    path: &Path,
    prompt: &str,
    kind: &str,
    parent_asset_id: Option<&str>,
    sha256: &str,
) -> Value {
    json!({
        "spec": "c2pa-compatible-local-provenance/0.1",
        "claim_generator": format!("Wroom/{}", env!("CARGO_PKG_VERSION")),
        "signed": false,
        "signature": {
            "alg": "none",
            "note": "Manifeste de provenance local non signé (aucun certificat C2PA configuré)."
        },
        "asset": {
            "file": path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
            "sha256": sha256,
            "alg": "SHA-256",
            "bytes": std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
            "kind": kind
        },
        "assertions": [
            {
                "label": "c2pa.actions",
                "data": {
                    "actions": [{
                        "action": if parent_asset_id.is_some() { "c2pa.derived" } else { "c2pa.created" },
                        "when": crate::models::now_ms(),
                        "softwareAgent": format!("Wroom/{}", env!("CARGO_PKG_VERSION")),
                        "digitalSourceType": "trainedAlgorithmicMedia"
                    }]
                }
            },
            {
                "label": "wroom.prompt",
                "data": {"prompt": prompt, "kind": kind}
            },
            {
                "label": "wroom.ingredients",
                "data": {"parentAssetId": parent_asset_id}
            }
        ]
    })
}

pub fn write_sidecar(path: &Path, manifest: &Value) -> Result<PathBuf, String> {
    let dest = sidecar_path(path);
    std::fs::write(
        &dest,
        serde_json::to_string_pretty(manifest).unwrap_or_else(|_| "{}".into()),
    )
    .map_err(|e| format!("Écriture manifeste de provenance : {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o600));
    }
    Ok(dest)
}

pub fn read_sidecar(path: &Path) -> Option<Value> {
    std::fs::read_to_string(sidecar_path(path))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
}

pub fn verify_manifest(path: &Path, manifest: &Value) -> Result<bool, String> {
    let actual = sha256_file(path)?;
    let expected = manifest
        .pointer("/asset/sha256")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if expected.is_empty() || !expected.eq_ignore_ascii_case(&actual) {
        return Ok(false);
    }
    let signed = manifest
        .get("signed")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !signed {
        return Ok(true);
    }
    let Some(sig_b64) = manifest
        .pointer("/signature/value")
        .and_then(|v| v.as_str())
    else {
        return Ok(false);
    };
    let Some(cert_pem) = manifest
        .pointer("/signature/certificatePem")
        .and_then(|v| v.as_str())
    else {
        return Ok(false);
    };
    let Ok(sig) = base64::engine::general_purpose::STANDARD.decode(sig_b64) else {
        return Ok(false);
    };
    let payload = unsigned_payload(manifest);
    let cert_file = temp_file("cert.pem", cert_pem.as_bytes())?;
    let sig_file = temp_file("sig.bin", &sig)?;
    let payload_file = temp_file("payload.json", payload.as_bytes())?;
    let pubkey = Command::new("openssl")
        .args(["x509", "-in"])
        .arg(&cert_file)
        .args(["-pubkey", "-noout"])
        .output();
    let pubkey_ok = pubkey.as_ref().map(|o| o.status.success()).unwrap_or(false);
    let mut verified = false;
    if pubkey_ok {
        let pub_file = temp_file("pub.pem", &pubkey.unwrap().stdout)?;
        let out = Command::new("openssl")
            .args(["dgst", "-sha256", "-verify"])
            .arg(&pub_file)
            .arg("-signature")
            .arg(&sig_file)
            .arg(&payload_file)
            .output();
        verified = out.map(|o| o.status.success()).unwrap_or(false);
        let _ = std::fs::remove_file(&pub_file);
    }
    let _ = std::fs::remove_file(&cert_file);
    let _ = std::fs::remove_file(&sig_file);
    let _ = std::fs::remove_file(&payload_file);
    Ok(verified)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provenance_sidecar_roundtrip_and_tamper_detection() {
        let path = std::env::temp_dir().join(format!(
            "wroom-provenance-{}.png",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::write(&path, b"fake-png-bytes").unwrap();
        let sha = sha256_file(&path).unwrap();
        let manifest = manifest_for(&path, "Un chat", "image", None, &sha);
        let sidecar = write_sidecar(&path, &manifest).unwrap();
        assert_eq!(manifest["spec"], "c2pa-compatible-local-provenance/0.1");
        assert_eq!(manifest["signed"], false);
        let read = read_sidecar(&path).unwrap();
        assert_eq!(read["asset"]["sha256"], sha.as_str());
        assert!(verify_manifest(&path, &read).unwrap());
        std::fs::write(&path, b"tampered-bytes").unwrap();
        assert!(!verify_manifest(&path, &read).unwrap());
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&sidecar);
    }
    #[test]
    fn signed_manifest_with_user_certificate_verifies_and_detects_forgery() {
        if !crate::sandbox::binary_available("openssl") {
            return;
        }
        let base = std::env::temp_dir().join(format!(
            "wroom-c2pa-sign-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = std::fs::create_dir_all(&base);
        let cert = base.join("cert.pem");
        let key = base.join("key.pem");
        let ok = Command::new("openssl")
            .args(["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout"])
            .arg(&key)
            .arg("-out")
            .arg(&cert)
            .args(["-days", "1", "-subj", "/CN=Wroom Test Signer"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !ok {
            let _ = std::fs::remove_dir_all(&base);
            return;
        }
        let cert_pem = std::fs::read_to_string(&cert).unwrap();
        let key_pem = std::fs::read_to_string(&key).unwrap();
        let media = base.join("image.png");
        std::fs::write(&media, b"fake-png").unwrap();
        let sha = sha256_file(&media).unwrap();
        let mut manifest = manifest_for(&media, "Un chat", "image", None, &sha);
        sign_manifest_with(&mut manifest, &cert_pem, &key_pem).unwrap();
        assert_eq!(manifest["signed"], true);
        assert_eq!(manifest["signature"]["signed"], true);
        assert!(manifest["signature"]["subject"]
            .as_str()
            .unwrap()
            .contains("Wroom Test Signer"));
        assert!(verify_manifest(&media, &manifest).unwrap());
        // Tampering with the manifest invalidates the signature.
        let mut forged = manifest.clone();
        forged["assertions"][1]["data"]["prompt"] = json!("Un chien");
        assert!(!verify_manifest(&media, &forged).unwrap());
        // Tampering with the media invalidates the hash.
        std::fs::write(&media, b"tampered").unwrap();
        assert!(!verify_manifest(&media, &manifest).unwrap());
        let _ = std::fs::remove_dir_all(&base);
    }
}
