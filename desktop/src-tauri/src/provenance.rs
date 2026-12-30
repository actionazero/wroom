//! Local C2PA-compatible provenance manifests (unsigned: no certificate/private key is required).
//! A sidecar `<media>.c2pa.json` is written next to generated assets with SHA-256, actions, prompt and
//! parent ingredients; `verify_manifest` detects file tampering.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn sha256_file(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).map_err(|e| format!("Lecture média : {e}"))?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

pub fn sidecar_path(path: &Path) -> PathBuf {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("media");
    path.with_file_name(format!("{name}.c2pa.json"))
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
    Ok(!expected.is_empty() && expected.eq_ignore_ascii_case(&actual))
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
}
