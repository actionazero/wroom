//! Publication d'un média de la Bibliothèque vers Instagram ou une Page Facebook.
//!
//! Instagram exige une URL publique pour récupérer le média : on enregistre un jeton
//! temporaire imprévisible servi par `GET /v1/public/media/{token}` sur l'API locale,
//! exposée par le tunnel public Wroom (cloudflared) ou une URL publique de base fournie.
//! Les appels Graph API et les secrets des connecteurs restent dans le worker isolé.
use crate::models::{now_ms, Asset, CmdError};
use crate::store::AppState;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct PublicMedia {
    pub path: PathBuf,
    pub asset_id: String,
    pub mime: String,
    pub expires_at: i64,
}

fn public_media_store() -> &'static Mutex<HashMap<String, PublicMedia>> {
    static STORE: OnceLock<Mutex<HashMap<String, PublicMedia>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Registers a local file behind an unguessable temporary public token (default 1 h).
pub fn register_public_media(
    path: PathBuf,
    asset_id: &str,
    mime: &str,
    ttl_secs: i64,
) -> (String, i64) {
    let now = now_ms();
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let expires_at = now + ttl_secs.max(60) * 1000;
    let mut map = public_media_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    map.retain(|_, m| m.expires_at > now);
    map.insert(
        token.clone(),
        PublicMedia {
            path,
            asset_id: asset_id.to_string(),
            mime: mime.to_string(),
            expires_at,
        },
    );
    (token, expires_at)
}

pub fn resolve_public_media(token: &str) -> Option<PublicMedia> {
    let mut map = public_media_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let now = now_ms();
    if let Some(m) = map.get(token) {
        if m.expires_at > now {
            return Some(m.clone());
        }
    }
    map.remove(token);
    None
}

pub fn unregister_public_media(token: &str) {
    public_media_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(token);
}

pub fn mime_for_path(path: &str) -> String {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
    .to_string()
}

fn safe_stem(id: &str) -> String {
    let s: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    if s.is_empty() {
        "media".to_string()
    } else {
        s
    }
}

async fn publish_cache_dir(data_dir: &Path) -> Result<PathBuf, CmdError> {
    let dir = data_dir.join("publish-cache");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| CmdError::internal(format!("Dossier de publication : {e}")))?;
    // Remove converted copies older than 24 h (publication tokens live at most 1 h).
    if let Ok(mut rd) = tokio::fs::read_dir(&dir).await {
        let now = std::time::SystemTime::now();
        while let Ok(Some(entry)) = rd.next_entry().await {
            let Ok(meta) = entry.metadata().await else {
                continue;
            };
            let old = meta
                .modified()
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .map(|d| d.as_secs() > 24 * 3600)
                .unwrap_or(false);
            if old {
                let _ = tokio::fs::remove_file(entry.path()).await;
            }
        }
    }
    Ok(dir)
}

fn convert_image_to_jpeg(src: &Path, out: &Path) -> Result<(), String> {
    let img = image::open(src).map_err(|e| format!("Lecture de l'image impossible : {e}"))?;
    let (w, h) = (img.width(), img.height());
    let img = if w.max(h) > 2048 {
        img.resize(2048, 2048, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let rgb = img.to_rgb8();
    let file = std::fs::File::create(out).map_err(|e| format!("Écriture JPEG : {e}"))?;
    let mut enc =
        image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 92);
    enc.encode_image(&image::DynamicImage::ImageRgb8(rgb))
        .map_err(|e| format!("Conversion JPEG impossible : {e}"))
}

async fn convert_video_to_mp4(src: &Path, out: &Path) -> Result<(), String> {
    let mut cmd = tokio::process::Command::new("ffmpeg");
    cmd.kill_on_drop(true);
    cmd.arg("-y")
        .arg("-v")
        .arg("error")
        .arg("-i")
        .arg(src)
        .arg("-c:v")
        .arg("libx264")
        .arg("-preset")
        .arg("veryfast")
        .arg("-pix_fmt")
        .arg("yuv420p")
        .arg("-c:a")
        .arg("aac")
        .arg("-movflags")
        .arg("+faststart")
        .arg(out)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    let output = tokio::time::timeout(Duration::from_secs(240), cmd.output())
        .await
        .map_err(|_| "Conversion vidéo Instagram : délai dépassé.".to_string())?
        .map_err(|e| format!("ffmpeg indisponible pour la conversion Instagram : {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Conversion vidéo Instagram impossible : {}",
            crate::sandbox::truncate_chars(err.trim(), 240)
        ));
    }
    Ok(())
}

/// Prepares the file served to Instagram: JPEG for images (converted if needed), MP4/MOV for Reels.
pub async fn prepare_instagram_media(
    asset: &Asset,
    data_dir: &Path,
) -> Result<(PathBuf, String), CmdError> {
    let src = PathBuf::from(&asset.path);
    if !src.is_file() {
        return Err(CmdError::not_found(
            "Fichier du média introuvable sur le disque.",
        ));
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if asset.kind == "image" {
        if ext == "jpg" || ext == "jpeg" {
            return Ok((src, "image/jpeg".to_string()));
        }
        let dir = publish_cache_dir(data_dir).await?;
        let out = dir.join(format!("{}-{}.jpg", safe_stem(&asset.id), now_ms()));
        let out_for_task = out.clone();
        let src_for_task = src.clone();
        tokio::task::spawn_blocking(move || convert_image_to_jpeg(&src_for_task, &out_for_task))
            .await
            .map_err(|e| CmdError::internal(format!("Conversion image interrompue : {e}")))?
            .map_err(CmdError::validation)?;
        return Ok((out, "image/jpeg".to_string()));
    }
    if asset.kind == "video" {
        match ext.as_str() {
            "mp4" | "m4v" => return Ok((src, "video/mp4".to_string())),
            "mov" => return Ok((src, "video/quicktime".to_string())),
            _ => {}
        }
        if !crate::sandbox::binary_available("ffmpeg") {
            return Err(CmdError::validation(
                "Format vidéo non pris en charge par Instagram (MP4/MOV requis) et ffmpeg introuvable pour convertir.",
            ));
        }
        let dir = publish_cache_dir(data_dir).await?;
        let out = dir.join(format!("{}-{}.mp4", safe_stem(&asset.id), now_ms()));
        convert_video_to_mp4(&src, &out)
            .await
            .map_err(CmdError::validation)?;
        return Ok((out, "video/mp4".to_string()));
    }
    Err(CmdError::validation(
        "Seuls les images et vidéos peuvent être publiés.",
    ))
}

fn pick_connector(
    rows: &[Value],
    kind: &str,
    wanted: Option<&str>,
) -> Result<(String, String), CmdError> {
    let kind_label = if kind == "instagram" {
        "Instagram"
    } else {
        "Facebook"
    };
    let candidates: Vec<&Value> = rows
        .iter()
        .filter(|r| {
            r.get("kind").and_then(|v| v.as_str()) == Some(kind)
                && r.get("enabled").and_then(|v| v.as_bool()) != Some(false)
        })
        .collect();
    if let Some(w) = wanted.filter(|w| !w.trim().is_empty()) {
        if let Some(r) = candidates
            .iter()
            .find(|r| r.get("id").and_then(|v| v.as_str()) == Some(w.trim()))
        {
            let id = r["id"].as_str().unwrap_or("").to_string();
            let label = r["label"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(kind_label)
                .to_string();
            return Ok((id, label));
        }
        return Err(CmdError::not_found(format!(
            "Connecteur {kind_label} introuvable ou désactivé : {}",
            w.trim()
        )));
    }
    let Some(r) = candidates.first() else {
        return Err(CmdError::validation(format!(
            "Aucun connecteur {kind_label} activé — configurez-le dans Connecteurs."
        )));
    };
    let id = r["id"].as_str().unwrap_or("").to_string();
    let label = r["label"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(kind_label)
        .to_string();
    Ok((id, label))
}

async fn publish_to(
    state: &AppState,
    asset: &Asset,
    target: &str,
    connector_id: &str,
    connector_label: &str,
    caption: &str,
    input: &Value,
) -> Result<Value, CmdError> {
    let media_kind = if asset.kind == "video" {
        "video"
    } else {
        "image"
    };
    if target == "instagram" {
        let api_listening = state.api_listening.load(Ordering::Relaxed);
        let port = state.api_port_bound.load(Ordering::Relaxed);
        if !api_listening || port == 0 {
            return Err(CmdError::new(
                "L'API locale est désactivée : activez-la (Réglages › API & agent) pour publier sur Instagram.",
                "api_disabled",
            ));
        }
        let custom_base = input
            .get("publicBaseUrl")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let (public_base, via) = if let Some(u) = custom_base {
            let parsed = crate::net_guard::validate_url_syntax(u).map_err(CmdError::validation)?;
            (
                parsed.as_str().trim_end_matches('/').to_string(),
                "custom".to_string(),
            )
        } else {
            let st = crate::tunnel::status().await;
            let running = st["running"].as_bool().unwrap_or(false);
            let url = st["url"].as_str().unwrap_or("").to_string();
            let kind = st["kind"].as_str().unwrap_or("").to_string();
            let same_port = st["port"]
                .as_u64()
                .map(|p| p == port as u64)
                .unwrap_or(false);
            if running && !url.is_empty() && same_port {
                if kind == "tailscale" {
                    return Err(CmdError::new(
                        "Instagram exige une URL publique accessible depuis Internet : le tunnel Tailscale n'est pas joignable par Meta. Démarrez un tunnel Cloudflare ou renseignez une URL publique de base.",
                        "tunnel",
                    ));
                }
                (url.trim_end_matches('/').to_string(), kind)
            } else {
                if running {
                    crate::tunnel::stop().await;
                }
                match crate::tunnel::start(port).await {
                    Ok(v) => {
                        let kind = v["kind"].as_str().unwrap_or("cloudflared").to_string();
                        if kind == "tailscale" {
                            crate::tunnel::stop().await;
                            return Err(CmdError::new(
                                "Instagram exige une URL publique accessible depuis Internet : installez cloudflared (tunnel public) ou renseignez une URL publique de base.",
                                "tunnel",
                            ));
                        }
                        (
                            v["url"]
                                .as_str()
                                .unwrap_or("")
                                .trim_end_matches('/')
                                .to_string(),
                            kind,
                        )
                    }
                    Err(e) => {
                        return Err(CmdError::new(
                            format!(
                                "Instagram exige une URL publique pour récupérer le média. Démarrez le tunnel public dans Connecteurs ou renseignez une URL publique de base. Détail : {e}"
                            ),
                            "tunnel",
                        ))
                    }
                }
            }
        };
        if public_base.is_empty() {
            return Err(CmdError::new(
                "URL publique indisponible pour publier sur Instagram.",
                "tunnel",
            ));
        }
        let (path, mime) = prepare_instagram_media(asset, &state.paths.data_dir).await?;
        let (token, expires_at) = register_public_media(path, &asset.id, &mime, 3600);
        let media_url = format!("{}/v1/public/media/{}", public_base, token);
        let req = json!({
            "network": "instagram",
            "connectorId": connector_id,
            "mediaKind": media_kind,
            "mediaUrl": media_url,
            "caption": caption
        });
        match crate::worker::publish_asset(&state.paths.data_dir, req).await {
            Ok(v) => Ok(json!({
                "published": true,
                "network": "instagram",
                "connectorId": connector_id,
                "connectorLabel": connector_label,
                "assetId": asset.id,
                "kind": media_kind,
                "mediaId": v.get("mediaId").cloned().unwrap_or(Value::Null),
                "permalink": v.get("permalink").cloned().unwrap_or(Value::Null),
                "via": via,
                "expiresAt": expires_at,
                "at": now_ms()
            })),
            Err(e) => {
                unregister_public_media(&token);
                Err(CmdError::new(e, "publish"))
            }
        }
    } else {
        let mime = if asset.mime.trim().is_empty() || asset.mime == "application/octet-stream" {
            mime_for_path(&asset.path)
        } else {
            asset.mime.clone()
        };
        let file_name = asset
            .filename
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                Path::new(&asset.path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("media")
                    .to_string()
            });
        let req = json!({
            "network": "facebook",
            "connectorId": connector_id,
            "mediaKind": media_kind,
            "path": asset.path,
            "fileName": file_name,
            "mime": mime,
            "caption": caption
        });
        let v = crate::worker::publish_asset(&state.paths.data_dir, req)
            .await
            .map_err(|e| CmdError::new(e, "publish"))?;
        Ok(json!({
            "published": true,
            "network": "facebook",
            "connectorId": connector_id,
            "connectorLabel": connector_label,
            "assetId": asset.id,
            "kind": media_kind,
            "mediaId": v.get("mediaId").cloned().unwrap_or(Value::Null),
            "postId": v.get("postId").cloned().unwrap_or(Value::Null),
            "permalink": v.get("permalink").cloned().unwrap_or(Value::Null),
            "at": now_ms()
        }))
    }
}

/// `library.publish` — publishes one Library asset to Instagram or a Facebook Page.
pub async fn cmd_publish(state: &AppState, input: &Value) -> Result<Value, CmdError> {
    let asset_id = input
        .get("assetId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if asset_id.is_empty() {
        return Err(CmdError::validation("Identifiant de média manquant."));
    }
    let asset = {
        let db = state.db.lock().await;
        db.assets.iter().find(|a| a.id == asset_id).cloned()
    }
    .ok_or_else(|| CmdError::not_found("Média introuvable dans la bibliothèque."))?;
    if asset.trashed_at.is_some() {
        return Err(CmdError::validation("Ce média est dans la corbeille."));
    }
    if asset.kind != "image" && asset.kind != "video" {
        return Err(CmdError::validation(
            "Seuls les images et vidéos peuvent être publiés.",
        ));
    }
    if !Path::new(&asset.path).is_file() {
        return Err(CmdError::not_found(
            "Fichier du média introuvable sur le disque.",
        ));
    }
    let target = input
        .get("target")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if target != "instagram" && target != "facebook" {
        return Err(CmdError::validation(
            "Réseau cible invalide (instagram ou facebook).",
        ));
    }
    let wanted = input
        .get("connectorId")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let rows = state.agent.connectors_list(true).unwrap_or_default();
    let (connector_id, connector_label) = pick_connector(&rows, &target, wanted.as_deref())?;
    let caption = input
        .get("caption")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if target == "instagram" && caption.chars().count() > 2200 {
        return Err(CmdError::validation(
            "Légende Instagram trop longue : 2200 caractères maximum.",
        ));
    }
    let started = now_ms();
    let tool = if target == "instagram" {
        "instagram_publish"
    } else {
        "facebook_page_publish"
    };
    let audit_args = json!({
        "assetId": asset.id,
        "network": target,
        "connectorId": connector_id,
        "caption": caption.chars().take(200).collect::<String>()
    });
    let res = publish_to(
        state,
        &asset,
        &target,
        &connector_id,
        &connector_label,
        &caption,
        input,
    )
    .await;
    let duration = now_ms() - started;
    match &res {
        Ok(v) => state.agent.audit_add(
            None,
            None,
            "publish",
            Some(tool),
            Some(&audit_args),
            Some("allowed"),
            "ok",
            Some(&v.to_string()),
            Some(duration),
        ),
        Err(e) => state.agent.audit_add(
            None,
            None,
            "publish",
            Some(tool),
            Some(&audit_args),
            Some("allowed"),
            "error",
            Some(&e.message),
            Some(duration),
        ),
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_asset(id: &str, path: &Path, kind: &str, mime: &str) -> Asset {
        Asset {
            id: id.to_string(),
            job_id: "job_1".into(),
            batch_id: None,
            path: path.to_string_lossy().to_string(),
            sha256: "abc".into(),
            kind: kind.to_string(),
            mime: mime.to_string(),
            width: 32,
            height: 32,
            duration_ms: None,
            filename: None,
            bytes: 10,
            favorite: false,
            trashed_at: None,
            missing: false,
            account_alias: None,
            prompt: "Test".into(),
            site: "muse".into(),
            parent_asset_id: None,
            chain_id: None,
            step_index: None,
            source_status: None,
            source_owner_id: None,
            source_via: None,
            tags: vec![],
            collection_id: None,
            created_at: 1,
            rev: 1,
        }
    }

    #[test]
    fn public_media_tokens_resolve_and_expire() {
        let (token, _) = register_public_media(
            PathBuf::from("/tmp/does-not-matter.jpg"),
            "ast_1",
            "image/jpeg",
            60,
        );
        assert!(token.len() >= 32);
        let m = resolve_public_media(&token).expect("token should resolve");
        assert_eq!(m.asset_id, "ast_1");
        assert_eq!(m.mime, "image/jpeg");
        unregister_public_media(&token);
        assert!(resolve_public_media(&token).is_none());
        assert!(resolve_public_media("inconnu").is_none());
    }

    #[tokio::test]
    async fn converts_png_to_jpeg_for_instagram() {
        let dir = std::env::temp_dir().join(format!(
            "wroom-publish-png-{}-{}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("source.png");
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]));
        img.save(&png).unwrap();
        let asset = test_asset("ast_png", &png, "image", "image/png");
        let (path, mime) = prepare_instagram_media(&asset, &dir).await.unwrap();
        assert_eq!(mime, "image/jpeg");
        assert_ne!(path, png);
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() > 4);
        assert_eq!(&bytes[..2], &[0xFF, 0xD8], "JPEG magic expected");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn keeps_jpeg_as_is() {
        let dir = std::env::temp_dir().join(format!(
            "wroom-publish-jpg-{}-{}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let jpg = dir.join("source.jpg");
        let img = image::RgbImage::from_pixel(8, 8, image::Rgb([0, 255, 0]));
        img.save(&jpg).unwrap();
        let asset = test_asset("ast_jpg", &jpg, "image", "image/jpeg");
        let (path, mime) = prepare_instagram_media(&asset, &dir).await.unwrap();
        assert_eq!(path, jpg);
        assert_eq!(mime, "image/jpeg");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn picks_enabled_connector_by_kind_or_id() {
        let rows = vec![
            json!({"id": "con_ig1", "kind": "instagram", "label": "IG principal", "enabled": true}),
            json!({"id": "con_ig2", "kind": "instagram", "label": "IG test", "enabled": false}),
            json!({"id": "con_fb1", "kind": "facebook", "label": "Page test", "enabled": true}),
        ];
        assert_eq!(
            pick_connector(&rows, "instagram", None).unwrap(),
            ("con_ig1".into(), "IG principal".into())
        );
        assert_eq!(
            pick_connector(&rows, "facebook", Some("con_fb1")).unwrap(),
            ("con_fb1".into(), "Page test".into())
        );
        assert!(pick_connector(&rows, "instagram", Some("con_ig2")).is_err());
        assert!(pick_connector(&rows, "facebook", Some("absent")).is_err());
        assert!(pick_connector(&[], "instagram", None).is_err());
    }

    #[test]
    fn mime_fallback_by_extension() {
        assert_eq!(mime_for_path("/tmp/a.png"), "image/png");
        assert_eq!(mime_for_path("/tmp/a.JPG"), "image/jpeg");
        assert_eq!(mime_for_path("/tmp/a.webm"), "video/webm");
        assert_eq!(mime_for_path("/tmp/a.bin"), "application/octet-stream");
    }
}
