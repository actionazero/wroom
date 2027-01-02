use crate::api_server;
use crate::computer;
use crate::jobs::*;
use crate::models::*;
use crate::staff;
use crate::store::*;
use rand::RngCore;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub async fn dispatch(
    app: AppHandle,
    state: &AppState,
    command: &str,
    input: Value,
) -> CommandResult {
    let started = std::time::Instant::now();
    let res = dispatch_inner(app, state, command, input).await;
    crate::health::record_command(command, started.elapsed());
    res
}

async fn dispatch_inner(
    app: AppHandle,
    state: &AppState,
    command: &str,
    input: Value,
) -> CommandResult {
    if command.starts_with("update.") {
        return crate::update::handle_command(app.clone(), state, command, &input).await;
    }
    if command.starts_with("agent.")
        || command.starts_with("agentProfile.")
        || command.starts_with("goal.")
        || command.starts_with("sentinel.")
        || command.starts_with("workflow.")
        || command.starts_with("connector.")
        || command.starts_with("space.")
        || command.starts_with("idea.")
        || command.starts_with("mcpServer.")
        || command.starts_with("skill.")
        || command.starts_with("browser.")
        || command.starts_with("voice.")
        || command.starts_with("tunnel.")
        || command.starts_with("memory.")
        || command.starts_with("search.")
        || command.starts_with("vault.")
        || command.starts_with("vaultConnections.")
        || command.starts_with("media.")
        || command.starts_with("usage.")
        || command.starts_with("provenance.")
        || command.starts_with("workspace.")
        || command.starts_with("diagnostics.")
    {
        if let Some(res) = crate::agent::handle_command(app.clone(), state, command, &input).await {
            return res;
        }
    }
    if !is_known_command(command) {
        return CommandResult::err("Lệnh không hợp lệ", "unknown_command");
    }
    if command == "computer.testScreenshot" {
        return match computer::run_tool(
            &app,
            &state.db,
            &state.paths,
            &state.approvals,
            "screenshot",
            &input,
            true,
        )
        .await
        {
            Ok(v) => CommandResult::ok(v),
            Err(e) => CommandResult::err(e, "computer"),
        };
    }
    if command == "computer.preview" {
        return match computer::preview_data_url(&state.paths).await {
            Ok(data_url) => CommandResult::ok(json!({ "dataUrl": data_url })),
            Err(e) => CommandResult::err(e, "computer"),
        };
    }
    if command == "library.publish" {
        return match crate::publish::cmd_publish(state, &input).await {
            Ok(v) => CommandResult::ok(v),
            Err(e) => CommandResult::err(e.message, e.code),
        };
    }
    let mut db = state.db.lock().await;
    let mut events: Vec<EventItem> = Vec::new();
    let res = run(&app, state, &mut db, &mut events, command, &input).await;
    save_db(&state.paths, &db);
    drop(db);
    if !events.is_empty() {
        let _ = app.emit("muse:events", &events);
    }
    match res {
        Ok(v) => CommandResult::ok(v),
        Err(e) => CommandResult::err(e.message, e.code),
    }
}

fn is_known_command(c: &str) -> bool {
    matches!(
        c,
        "app.snapshot"
            | "app.ping"
            | "app.markReady"
            | "app.setRoute"
            | "app.dismissRecovered"
            | "app.quit"
            | "app.quitInfo"
            | "app.trayExplained"
            | "app.openUrl"
            | "win.minimize"
            | "win.maximize"
            | "win.close"
            | "job.create"
            | "job.cancel"
            | "job.retry"
            | "job.retryNow"
            | "job.prioritize"
            | "job.changeAccount"
            | "job.resolveReview"
            | "job.get"
            | "job.query"
            | "job.stateCounts"
            | "job.markFailedSeen"
            | "job.delete"
            | "job.clearFinished"
            | "batch.parse"
            | "batch.pickFile"
            | "batch.saveDraft"
            | "batch.start"
            | "batch.pause"
            | "batch.resume"
            | "batch.cancelRemaining"
            | "batch.retryFailed"
            | "batch.delete"
            | "batch.exportCsv"
            | "batch.openFolder"
            | "batch.fromAssets"
            | "reference.pick"
            | "reference.addPath"
            | "reference.addBytes"
            | "reference.fromAsset"
            | "bridge.checkNow"
            | "chat.create"
            | "chat.compare"
            | "chat.comparison"
            | "chat.pickAttachment"
            | "chat.attachPath"
            | "chat.attachBytes"
            | "chat.conversation"
            | "chat.readText"
            | "extend.start"
            | "chain.get"
            | "chain.list"
            | "chain.cancel"
            | "chain.continue"
            | "library.query"
            | "library.facets"
            | "library.reveal"
            | "library.open"
            | "library.copyFile"
            | "library.trash"
            | "library.favorite"
            | "library.rescan"
            | "library.get"
            | "library.collections"
            | "library.collectionSave"
            | "library.collectionDelete"
            | "library.setMeta"
            | "library.duplicates"
            | "library.metadata"
            | "library.exportZip"
            | "library.publish"
            | "image.edit"
            | "image.batchEdit"
            | "image.upscale"
            | "image.retouch"
            | "image.socialPreset"
            | "media.socialPresets"
            | "character.list"
            | "character.save"
            | "character.delete"
            | "promptPreset.list"
            | "promptPreset.save"
            | "promptPreset.delete"
            | "promptPreset.favorite"
            | "library.views"
            | "library.viewSave"
            | "library.viewDelete"
            | "video.trim"
            | "video.frame"
            | "video.frames"
            | "video.timeline"
            | "video.extractAudio"
            | "video.replaceAudio"
            | "video.subtitles"
            | "video.subtitlesApply"
            | "video.batchProcess"
            | "video.batchExport"
            | "timeline.list"
            | "timeline.save"
            | "timeline.delete"
            | "timeline.duplicate"
            | "asset.provenance"
            | "settings.set"
            | "settings.pickLibraryDir"
            | "settings.openDataDir"
            | "diagnostics.export"
            | "engine.clearUiChanged"
            | "update.status"
            | "update.check"
            | "update.download"
            | "update.cancel"
            | "update.install"
            | "update.rollback"
            | "update.dismissJustUpdated"
            | "update.openPage"
            | "provider.list"
            | "provider.save"
            | "provider.remove"
            | "provider.test"
            | "provider.detectModels"
            | "provider.setModels"
            | "provider.pullModel"
            | "api.status"
            | "api.setEnabled"
            | "api.setPort"
            | "api.setAccess"
            | "api.setNamedTunnel"
            | "api.clearTunnelToken"
            | "api.retryTunnel"
            | "api.setDomain"
            | "api.domainRetry"
            | "api.domainCheck"
            | "api.createKey"
            | "api.revokeKey"
            | "api.revokeClient"
            | "api.dismissConsent"
            | "api.requestLog"
            | "api.openDocs"
            | "skill.info"
            | "skill.install"
            | "skill.saveZip"
            | "employee.detail"
            | "employee.create"
            | "employee.importZip"
            | "employee.update"
            | "employee.remove"
            | "employee.detach"
            | "employee.sync"
            | "employee.readFile"
            | "employee.writeFile"
            | "employee.restore"
            | "employee.exportZip"
            | "employee.previewSwap"
            | "employee.swap"
            | "employee.retrySwap"
            | "employee.undoSwap"
            | "task.list"
            | "task.detail"
            | "task.assign"
            | "task.reply"
            | "task.rerun"
            | "task.cancel"
            | "task.remove"
            | "computer.status"
            | "computer.resolveApproval"
            | "computer.testScreenshot"
            | "computer.preview"
    )
}

fn derived_asset(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    source: &Asset,
    kind: &str,
    path: &Path,
    prompt: String,
    duration_ms: Option<i64>,
) -> Asset {
    let sha = crate::provenance::sha256_file(path).unwrap_or_default();
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let (width, height) = if kind == "image" {
        image::image_dimensions(path)
            .map(|(w, h)| (w as i64, h as i64))
            .unwrap_or((source.width, source.height))
    } else {
        (source.width, source.height)
    };
    let id = new_id("ast_", 14);
    let rev = db.bump();
    let asset = Asset {
        id: id.clone(),
        job_id: source.job_id.clone(),
        batch_id: source.batch_id.clone(),
        path: path.to_string_lossy().to_string(),
        sha256: sha.clone(),
        kind: kind.to_string(),
        mime: if kind == "video" {
            "video/mp4".into()
        } else {
            match path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str()
            {
                "png" => "image/png".into(),
                "webp" => "image/webp".into(),
                _ => "image/jpeg".into(),
            }
        },
        width,
        height,
        duration_ms,
        filename: None,
        bytes: bytes as i64,
        favorite: false,
        trashed_at: None,
        missing: false,
        account_alias: source.account_alias.clone(),
        prompt,
        site: "muse".into(),
        parent_asset_id: Some(source.id.clone()),
        chain_id: source.chain_id.clone(),
        step_index: source.step_index,
        source_status: None,
        source_owner_id: None,
        source_via: None,
        tags: Vec::new(),
        collection_id: None,
        created_at: now_ms(),
        rev,
    };
    let mut manifest =
        crate::provenance::manifest_for(path, &asset.prompt, kind, Some(&source.id), &sha);
    let _ = crate::provenance::sign_manifest_in_place(&mut manifest);
    let _ = crate::provenance::write_sidecar(path, &manifest);
    db.assets.push(asset.clone());
    emit(
        db,
        events,
        "asset",
        serde_json::to_value(&asset).unwrap_or(json!({})),
    );
    asset
}

async fn cmd_video_trim(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let source = db
        .assets
        .iter()
        .find(|a| a.id == id && a.kind == "video")
        .cloned()
        .ok_or_else(|| CmdError::not_found("Vidéo introuvable."))?;
    let start = input
        .get("startS")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .max(0.0);
    let end = input.get("endS").and_then(|v| v.as_f64()).unwrap_or(0.0);
    if !(end > start) || start < 0.0 {
        return Err(CmdError::validation(
            "Intervalle invalide : la fin doit être après le début.",
        ));
    }
    let src_path = std::path::PathBuf::from(&source.path);
    if !src_path.is_file() {
        return Err(CmdError::not_found(
            "Fichier vidéo introuvable sur le disque.",
        ));
    }
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let out = src_path.with_file_name(format!(
        "{stem}-trim-{}-{}.mp4",
        start.round() as i64,
        end.round() as i64
    ));
    crate::media::trim_video(&src_path, &out, start, end)
        .await
        .map_err(CmdError::validation)?;
    let duration = crate::media::probe_duration_ms(&out);
    let prompt = format!("Découpe {:.1}–{:.1} s — {}", start, end, source.prompt);
    let asset = derived_asset(db, events, &source, "video", &out, prompt, duration);
    Ok(json!({"asset": serde_json::to_value(&asset).unwrap_or(json!({}))}))
}

async fn cmd_video_frame(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let source = db
        .assets
        .iter()
        .find(|a| a.id == id && a.kind == "video")
        .cloned()
        .ok_or_else(|| CmdError::not_found("Vidéo introuvable."))?;
    let at = input
        .get("atS")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .max(0.0);
    let src_path = std::path::PathBuf::from(&source.path);
    if !src_path.is_file() {
        return Err(CmdError::not_found(
            "Fichier vidéo introuvable sur le disque.",
        ));
    }
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let out = src_path.with_file_name(format!("{stem}-frame-{:.2}s.jpg", at).replace('.', "_"));
    crate::media::extract_frame(&src_path, &out, at)
        .await
        .map_err(CmdError::validation)?;
    let prompt = format!("Image clé à {:.2} s — {}", at, source.prompt);
    let asset = derived_asset(db, events, &source, "image", &out, prompt, None);
    Ok(json!({"asset": serde_json::to_value(&asset).unwrap_or(json!({}))}))
}

async fn cmd_video_frames(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let source = db
        .assets
        .iter()
        .find(|a| a.id == id && a.kind == "video")
        .cloned()
        .ok_or_else(|| CmdError::not_found("Vidéo introuvable."))?;
    let times: Vec<f64> = input
        .get("times")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_f64())
                .filter(|t| *t >= 0.0)
                .take(12)
                .collect()
        })
        .unwrap_or_default();
    if times.is_empty() {
        return Err(CmdError::validation(
            "Indiquez au moins un timestamp (times).",
        ));
    }
    let src_path = std::path::PathBuf::from(&source.path);
    if !src_path.is_file() {
        return Err(CmdError::not_found(
            "Fichier vidéo introuvable sur le disque.",
        ));
    }
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let mut assets = Vec::new();
    for at in times {
        let out = src_path.with_file_name(format!("{stem}-frame-{:.2}s.jpg", at).replace('.', "_"));
        crate::media::extract_frame(&src_path, &out, at)
            .await
            .map_err(CmdError::validation)?;
        let prompt = format!("Image clé à {:.2} s — {}", at, source.prompt);
        let asset = derived_asset(db, events, &source, "image", &out, prompt, None);
        assets.push(serde_json::to_value(&asset).unwrap_or(json!({})));
    }
    Ok(json!({"assets": assets}))
}

fn parse_export_options(input: &Value) -> (crate::media::ExportOptions, String) {
    let preset = input
        .get("exportPreset")
        .and_then(|v| v.as_str())
        .unwrap_or("timeline")
        .trim()
        .to_ascii_lowercase();
    let mut opts = match preset.as_str() {
        "youtube-1080" => crate::media::ExportOptions {
            width: 1920,
            height: 1080,
            fps: 30,
            crf: 22,
            format: "mp4".into(),
            audio_bitrate_kbps: 192,
        },
        "reels-9x16" => crate::media::ExportOptions {
            width: 720,
            height: 1280,
            fps: 30,
            crf: 23,
            format: "mp4".into(),
            audio_bitrate_kbps: 160,
        },
        "square" => crate::media::ExportOptions {
            width: 720,
            height: 720,
            fps: 30,
            crf: 23,
            format: "mp4".into(),
            audio_bitrate_kbps: 160,
        },
        "webm-720" => crate::media::ExportOptions {
            width: 1280,
            height: 720,
            fps: 24,
            crf: 32,
            format: "webm".into(),
            audio_bitrate_kbps: 128,
        },
        _ => crate::media::ExportOptions::default(),
    };
    if let Some(w) = input.get("exportWidth").and_then(|v| v.as_u64()) {
        opts.width = (w as u32).clamp(64, 4096);
    }
    if let Some(h) = input.get("exportHeight").and_then(|v| v.as_u64()) {
        opts.height = (h as u32).clamp(64, 4096);
    }
    if let Some(f) = input.get("exportFps").and_then(|v| v.as_u64()) {
        opts.fps = (f as u32).clamp(1, 60);
    }
    if let Some(c) = input.get("exportCrf").and_then(|v| v.as_u64()) {
        opts.crf = (c as u32).clamp(10, 51);
    }
    if let Some(fmt) = input.get("exportFormat").and_then(|v| v.as_str()) {
        if fmt.eq_ignore_ascii_case("webm") {
            opts.format = "webm".into();
        } else if fmt.eq_ignore_ascii_case("mp4") {
            opts.format = "mp4".into();
        }
    }
    let label = match preset.as_str() {
        "timeline" | "" => "timeline".to_string(),
        other => other.to_string(),
    };
    (opts, label)
}

async fn cmd_video_timeline(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
    data_dir: &Path,
) -> Result<Value, CmdError> {
    let segs = input
        .get("segments")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if segs.is_empty() {
        return Err(CmdError::validation(
            "Ajoutez au moins un segment à la timeline.",
        ));
    }
    if segs.len() > 12 {
        return Err(CmdError::validation("Timeline limitée à 12 segments."));
    }
    let mut clips: Vec<crate::media::VideoClip> = Vec::new();
    let mut first: Option<Asset> = None;
    for seg in &segs {
        let id = get_s(seg, "assetId");
        let source = db
            .assets
            .iter()
            .find(|a| a.id == id && a.kind == "video")
            .cloned()
            .ok_or_else(|| CmdError::not_found("Segment vidéo introuvable."))?;
        let start = seg
            .get("startS")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
            .max(0.0);
        let end = seg.get("endS").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if !(end > start) {
            return Err(CmdError::validation(
                "Chaque segment doit avoir une fin après son début.",
            ));
        }
        let speed = seg
            .get("speed")
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0)
            .clamp(0.25, 4.0);
        let mut clip =
            crate::media::VideoClip::plain(std::path::PathBuf::from(&source.path), start, end);
        clip.speed = speed;
        clip.reverse = seg
            .get("reverse")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        clip.zoom_from = seg
            .get("zoomFrom")
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0)
            .clamp(1.0, 4.0);
        clip.zoom_to = seg
            .get("zoomTo")
            .and_then(|v| v.as_f64())
            .unwrap_or(clip.zoom_from)
            .clamp(1.0, 4.0);
        clip.pan_x = seg
            .get("panX")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
            .clamp(-1.0, 1.0);
        clip.pan_y = seg
            .get("panY")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
            .clamp(-1.0, 1.0);
        if first.is_none() {
            first = Some(source.clone());
        }
        clips.push(clip);
    }
    let source = first.unwrap();
    let transition = input
        .get("transition")
        .and_then(|v| v.as_str())
        .unwrap_or("fade");
    let transition_s = input
        .get("transitionS")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.5);
    let ws = crate::sandbox::workspace_dir(data_dir);
    let mut tracks: Vec<crate::media::AudioTrack> = Vec::new();
    if let Some(arr) = input.get("audioTracks").and_then(|v| v.as_array()) {
        for a in arr.iter().take(8) {
            let rel = a.get("path").and_then(|v| v.as_str()).unwrap_or("").trim();
            if rel.is_empty() {
                continue;
            }
            let path = crate::sandbox::safe_join(&ws, rel).map_err(CmdError::validation)?;
            tracks.push(crate::media::AudioTrack {
                path,
                volume: a
                    .get("volume")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1.0)
                    .clamp(0.0, 2.0),
                fade_in_s: a
                    .get("fadeInS")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
                    .clamp(0.0, 60.0),
                fade_out_s: a
                    .get("fadeOutS")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
                    .clamp(0.0, 60.0),
                duck: a.get("duck").and_then(|v| v.as_bool()).unwrap_or(false),
            });
        }
    }
    if tracks.is_empty() {
        if let Some(arr) = input.get("audioPaths").and_then(|v| v.as_array()) {
            for a in arr {
                if let Some(rel) = a.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    let path = crate::sandbox::safe_join(&ws, rel).map_err(CmdError::validation)?;
                    tracks.push(crate::media::AudioTrack {
                        path,
                        volume: 1.0,
                        fade_in_s: 0.0,
                        fade_out_s: 0.0,
                        duck: false,
                    });
                }
            }
        }
    }
    if tracks.is_empty() {
        if let Some(rel) = input
            .get("audioPath")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let path = crate::sandbox::safe_join(&ws, rel).map_err(CmdError::validation)?;
            tracks.push(crate::media::AudioTrack {
                path,
                volume: 1.0,
                fade_in_s: 0.0,
                fade_out_s: 0.0,
                duck: false,
            });
        }
    }
    let mut overlays: Vec<crate::media::TextOverlay> = Vec::new();
    if let Some(arr) = input.get("textOverlays").and_then(|v| v.as_array()) {
        for ov in arr.iter().take(8) {
            let text = ov.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
            if text.is_empty() {
                continue;
            }
            overlays.push(crate::media::TextOverlay {
                text: crate::sandbox::truncate_chars(text, 240),
                position: ov
                    .get("position")
                    .and_then(|v| v.as_str())
                    .unwrap_or("bottom")
                    .to_string(),
                font_size: ov
                    .get("fontSize")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(42)
                    .clamp(10, 160) as u32,
                start_s: ov
                    .get("startS")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
                    .max(0.0),
                end_s: ov
                    .get("endS")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
                    .max(0.0),
            });
        }
    }
    let logo = input
        .get("overlayImage")
        .and_then(|v| v.as_object())
        .and_then(|o| o.get("path").and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|rel| -> Result<crate::media::OverlayImage, CmdError> {
            let path = crate::sandbox::safe_join(&ws, rel).map_err(CmdError::validation)?;
            Ok(crate::media::OverlayImage {
                path,
                height: input
                    .get("overlayImage")
                    .and_then(|v| v.get("height"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(64)
                    .clamp(16, 512) as u32,
                position: input
                    .get("overlayImage")
                    .and_then(|v| v.get("position"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("bottom-right")
                    .to_string(),
            })
        })
        .transpose()?;
    let (export, preset_label) = parse_export_options(input);
    let src_path = std::path::PathBuf::from(&source.path);
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let ext = if export.format == "webm" {
        "webm"
    } else {
        "mp4"
    };
    let out = src_path.with_file_name(format!(
        "{stem}-timeline-{}-{}.{ext}",
        preset_label.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', ""),
        now_ms()
    ));
    crate::media::compose_timeline_advanced(
        &clips,
        transition,
        transition_s,
        &tracks,
        &overlays,
        logo.as_ref(),
        &out,
        &export,
    )
    .await
    .map_err(CmdError::validation)?;
    let duration = crate::media::probe_duration_ms(&out);
    let prompt = format!(
        "Montage timeline ({} segments, transition {}, export {}) — {}",
        clips.len(),
        transition,
        if preset_label == "timeline" {
            format!("{}x{}", export.width, export.height)
        } else {
            preset_label.clone()
        },
        source.prompt
    );
    let asset = derived_asset(db, events, &source, "video", &out, prompt, duration);
    Ok(json!({"asset": serde_json::to_value(&asset).unwrap_or(json!({}))}))
}

fn cmd_timeline_save(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let name = get_s(input, "name").trim().to_string();
    let name = if name.is_empty() {
        "Montage sans titre".to_string()
    } else {
        crate::sandbox::truncate_chars(&name, 80)
    };
    let mut data = input.get("data").cloned().unwrap_or_else(|| json!({}));
    if !data.is_object() {
        return Err(CmdError::validation("Données de timeline invalides."));
    }
    if serde_json::to_string(&data).map(|s| s.len()).unwrap_or(0) > 400_000 {
        return Err(CmdError::validation("Projet de timeline trop volumineux."));
    }
    if let Some(obj) = data.as_object_mut() {
        obj.insert("name".into(), json!(name));
    }
    let id_in = get_s(input, "id");
    let now = now_ms();
    let item = if !id_in.is_empty() {
        if let Some(existing) = db.timeline_projects.iter_mut().find(|p| p.id == id_in) {
            existing.name = name;
            existing.data = data;
            existing.updated_at = now;
            existing.clone()
        } else {
            let item = TimelineProject {
                id: id_in,
                name,
                data,
                created_at: now,
                updated_at: now,
            };
            db.timeline_projects.push(item.clone());
            item
        }
    } else {
        let item = TimelineProject {
            id: new_id("tl_", 12),
            name,
            data,
            created_at: now,
            updated_at: now,
        };
        db.timeline_projects.push(item.clone());
        item
    };
    if db.timeline_projects.len() > 100 {
        db.timeline_projects
            .sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        db.timeline_projects.truncate(100);
    }
    let v = serde_json::to_value(&item).unwrap_or(json!({}));
    emit(db, events, "timeline", v.clone());
    Ok(json!({"item": v}))
}

fn cmd_timeline_delete(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let before = db.timeline_projects.len();
    db.timeline_projects.retain(|p| p.id != id);
    let deleted = before != db.timeline_projects.len();
    if deleted {
        emit(db, events, "timeline", json!({"deletedId": id}));
    }
    Ok(json!({"deleted": deleted}))
}

fn cmd_timeline_duplicate(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let Some(src) = db.timeline_projects.iter().find(|p| p.id == id).cloned() else {
        return Err(CmdError::not_found("Projet de timeline introuvable."));
    };
    let now = now_ms();
    let name = crate::sandbox::truncate_chars(&format!("Copie de {}", src.name), 80);
    let mut data = src.data;
    if let Some(obj) = data.as_object_mut() {
        obj.insert("name".into(), json!(name));
    }
    let item = TimelineProject {
        id: new_id("tl_", 12),
        name,
        data,
        created_at: now,
        updated_at: now,
    };
    db.timeline_projects.push(item.clone());
    let v = serde_json::to_value(&item).unwrap_or(json!({}));
    emit(db, events, "timeline", v.clone());
    Ok(json!({"item": v}))
}

async fn cmd_video_batch_export(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
    _data_dir: &Path,
) -> Result<Value, CmdError> {
    let ids: Vec<String> = input
        .get("assetIds")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .take(20)
                .collect()
        })
        .unwrap_or_default();
    let sources: Vec<Asset> = db
        .assets
        .iter()
        .filter(|a| ids.contains(&a.id) && a.kind == "video" && !a.missing)
        .cloned()
        .collect();
    if sources.is_empty() {
        return Err(CmdError::validation(
            "Sélectionnez au moins une vidéo valide.",
        ));
    }
    let (export, preset_label) = parse_export_options(input);
    let ext = if export.format == "webm" {
        "webm"
    } else {
        "mp4"
    };
    let mut assets: Vec<Value> = Vec::new();
    let mut failed: Vec<Value> = Vec::new();
    for (i, source) in sources.iter().enumerate() {
        let src = std::path::PathBuf::from(&source.path);
        let stem: String = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("video")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(40)
            .collect();
        let stem = if stem.is_empty() {
            "video".to_string()
        } else {
            stem
        };
        let out = src.with_file_name(format!(
            "{stem}-export-{}-{}-{i}.{ext}",
            preset_label.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', ""),
            now_ms()
        ));
        match crate::media::export_video(&src, &out, &export).await {
            Ok(()) => {
                let duration = crate::media::probe_duration_ms(&out);
                let prompt = format!(
                    "Export vidéo {} ({}x{}) — {}",
                    preset_label, export.width, export.height, source.prompt
                );
                let asset = derived_asset(db, events, source, "video", &out, prompt, duration);
                assets.push(serde_json::to_value(&asset).unwrap_or(json!({})));
            }
            Err(e) => failed.push(json!({"assetId": source.id, "error": e})),
        }
    }
    Ok(json!({
        "assets": assets,
        "failed": failed,
        "processed": sources.len(),
        "preset": preset_label
    }))
}

async fn cmd_video_subtitles_apply(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
    _data_dir: &Path,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let source = db
        .assets
        .iter()
        .find(|a| a.id == id && a.kind == "video")
        .cloned()
        .ok_or_else(|| CmdError::not_found("Vidéo introuvable."))?;
    let src_path = std::path::PathBuf::from(&source.path);
    if !src_path.is_file() {
        return Err(CmdError::not_found(
            "Fichier vidéo introuvable sur le disque.",
        ));
    }
    let srt = input
        .get("srt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if srt.is_empty() {
        return Err(CmdError::validation("Le contenu SRT est vide."));
    }
    let language = sanitize_language(input, "language");
    let burn = input.get("burn").and_then(|v| v.as_bool()).unwrap_or(true);
    let font_size = input
        .get("fontSize")
        .and_then(|v| v.as_u64())
        .unwrap_or(20)
        .clamp(10, 96) as u32;
    let position = match input
        .get("position")
        .and_then(|v| v.as_str())
        .unwrap_or("bottom")
    {
        "top" => "top",
        "center" | "middle" => "center",
        _ => "bottom",
    };
    let srt_path = crate::media::write_srt_sidecar(&src_path, &format!("{srt}\n"), &language)
        .map_err(CmdError::validation)?;
    let mut asset_value = Value::Null;
    if burn {
        let stem = src_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("video");
        let out = src_path.with_file_name(format!("{stem}-subtitled-{}.mp4", now_ms()));
        crate::media::burn_subtitles_styled(&src_path, &srt_path, &out, font_size, position)
            .await
            .map_err(CmdError::validation)?;
        let duration = crate::media::probe_duration_ms(&out);
        let prompt = format!(
            "Sous-titres incrustés ({language}, {font_size}px, {position}) — {}",
            source.prompt
        );
        let asset = derived_asset(db, events, &source, "video", &out, prompt, duration);
        asset_value = serde_json::to_value(&asset).unwrap_or(json!({}));
    }
    Ok(json!({
        "srt": srt,
        "srtPath": srt_path.to_string_lossy(),
        "language": language,
        "burned": burn,
        "asset": asset_value
    }))
}

async fn cmd_video_batch_process(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
    data_dir: &Path,
) -> Result<Value, CmdError> {
    let action = input
        .get("action")
        .and_then(|v| v.as_str())
        .unwrap_or("trim")
        .to_string();
    if !matches!(action.as_str(), "trim" | "extractAudio" | "subtitles") {
        return Err(CmdError::validation(
            "Action lot vidéo inconnue (trim, extractAudio ou subtitles).",
        ));
    }
    let ids: Vec<String> = input
        .get("assetIds")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .take(20)
                .collect()
        })
        .unwrap_or_default();
    let sources: Vec<Asset> = db
        .assets
        .iter()
        .filter(|a| ids.contains(&a.id) && a.kind == "video" && !a.missing)
        .cloned()
        .collect();
    if sources.is_empty() {
        return Err(CmdError::validation(
            "Sélectionnez au moins une vidéo valide.",
        ));
    }
    let start = input
        .get("startS")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .max(0.0);
    let end = input.get("endS").and_then(|v| v.as_f64()).unwrap_or(0.0);
    if action == "trim" && !(end > start) {
        return Err(CmdError::validation(
            "Indiquez une fin après le début pour la découpe par lot.",
        ));
    }
    let audio_format = match input
        .get("format")
        .and_then(|v| v.as_str())
        .unwrap_or("mp3")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "wav" => "wav",
        "m4a" | "aac" => "m4a",
        _ => "mp3",
    };
    let language = sanitize_language(input, "language");
    let burn = input.get("burn").and_then(|v| v.as_bool()).unwrap_or(true);
    let font_size = input
        .get("fontSize")
        .and_then(|v| v.as_u64())
        .unwrap_or(20)
        .clamp(10, 96) as u32;
    let position = match input
        .get("position")
        .and_then(|v| v.as_str())
        .unwrap_or("bottom")
    {
        "top" => "top",
        "center" | "middle" => "center",
        _ => "bottom",
    };
    let ws = crate::sandbox::workspace_dir(data_dir);
    let uploads = ws.join("uploads");
    if action == "extractAudio" {
        fs::create_dir_all(&uploads)
            .map_err(|e| CmdError::validation(format!("Dossier audio : {e}")))?;
    }
    let stamp = now_ms();
    let mut assets: Vec<Value> = Vec::new();
    let mut files: Vec<Value> = Vec::new();
    let mut failed: Vec<Value> = Vec::new();
    for (i, source) in sources.iter().enumerate() {
        let src = std::path::PathBuf::from(&source.path);
        let stem: String = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("video")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(40)
            .collect();
        let stem = if stem.is_empty() {
            "video".to_string()
        } else {
            stem
        };
        let res: Result<Option<Asset>, String> = match action.as_str() {
            "trim" => {
                let out = src.with_file_name(format!("{stem}-batch-trim-{start}-{end}.mp4"));
                match crate::media::trim_video(&src, &out, start, end).await {
                    Ok(()) => {
                        let duration = crate::media::probe_duration_ms(&out);
                        let prompt =
                            format!("Découpe par lot {start:.1}–{end:.1} s — {}", source.prompt);
                        Ok(Some(derived_asset(
                            db, events, source, "video", &out, prompt, duration,
                        )))
                    }
                    Err(e) => Err(e),
                }
            }
            "extractAudio" => {
                let out = uploads.join(format!("audio-{stem}-{stamp}-{i}.{audio_format}"));
                match crate::media::extract_audio(&src, &out, audio_format).await {
                    Ok(()) => {
                        let rel = out
                            .strip_prefix(&ws)
                            .map(|p| p.to_string_lossy().replace('\\', "/"))
                            .unwrap_or_else(|_| out.to_string_lossy().to_string());
                        let bytes = fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
                        let duration = crate::media::probe_duration_ms(&out);
                        files.push(json!({"assetId": source.id, "path": rel, "bytes": bytes, "durationMs": duration}));
                        Ok(None)
                    }
                    Err(e) => Err(e),
                }
            }
            "subtitles" => match generate_srt_sidecar(&src, data_dir, &language).await {
                Ok((_srt, srt_path)) => {
                    files.push(json!({"assetId": source.id, "path": srt_path.to_string_lossy()}));
                    if burn {
                        let out = src.with_file_name(format!("{stem}-subtitled-{stamp}.mp4"));
                        match crate::media::burn_subtitles_styled(
                            &src, &srt_path, &out, font_size, position,
                        )
                        .await
                        {
                            Ok(()) => {
                                let duration = crate::media::probe_duration_ms(&out);
                                let prompt = format!(
                                    "Sous-titres incrustés ({language}) — {}",
                                    source.prompt
                                );
                                Ok(Some(derived_asset(
                                    db, events, source, "video", &out, prompt, duration,
                                )))
                            }
                            Err(e) => Err(e),
                        }
                    } else {
                        Ok(None)
                    }
                }
                Err(e) => Err(e.message),
            },
            _ => Err("Action inconnue".into()),
        };
        match res {
            Ok(Some(asset)) => assets.push(serde_json::to_value(&asset).unwrap_or(json!({}))),
            Ok(None) => {}
            Err(e) => failed.push(json!({"assetId": source.id, "error": e})),
        }
    }
    Ok(json!({
        "assets": assets,
        "files": files,
        "failed": failed,
        "processed": sources.len(),
        "action": action
    }))
}

async fn cmd_video_extract_audio(
    db: &mut Db,
    _events: &mut Vec<EventItem>,
    input: &Value,
    data_dir: &Path,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let source = db
        .assets
        .iter()
        .find(|a| a.id == id && a.kind == "video")
        .cloned()
        .ok_or_else(|| CmdError::not_found("Vidéo introuvable."))?;
    let src_path = std::path::PathBuf::from(&source.path);
    if !src_path.is_file() {
        return Err(CmdError::not_found(
            "Fichier vidéo introuvable sur le disque.",
        ));
    }
    let format = match input
        .get("format")
        .and_then(|v| v.as_str())
        .unwrap_or("mp3")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "wav" => "wav",
        "m4a" | "aac" => "m4a",
        _ => "mp3",
    };
    let ws = crate::sandbox::workspace_dir(data_dir);
    let uploads = ws.join("uploads");
    fs::create_dir_all(&uploads)
        .map_err(|e| CmdError::validation(format!("Dossier audio : {e}")))?;
    let stem: String = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect();
    let stem = if stem.is_empty() {
        "video".to_string()
    } else {
        stem
    };
    let out = uploads.join(format!("audio-{stem}-{}.{format}", now_ms()));
    crate::media::extract_audio(&src_path, &out, format)
        .await
        .map_err(CmdError::validation)?;
    let rel = out
        .strip_prefix(&ws)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| out.to_string_lossy().to_string());
    let bytes = fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    let duration_ms = crate::media::probe_duration_ms(&out);
    Ok(json!({
        "path": rel,
        "absolute": out.to_string_lossy(),
        "format": format,
        "bytes": bytes,
        "durationMs": duration_ms
    }))
}

async fn cmd_video_replace_audio(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
    data_dir: &Path,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let source = db
        .assets
        .iter()
        .find(|a| a.id == id && a.kind == "video")
        .cloned()
        .ok_or_else(|| CmdError::not_found("Vidéo introuvable."))?;
    let src_path = std::path::PathBuf::from(&source.path);
    if !src_path.is_file() {
        return Err(CmdError::not_found(
            "Fichier vidéo introuvable sur le disque.",
        ));
    }
    let rel = input
        .get("audioPath")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if rel.is_empty() {
        return Err(CmdError::validation(
            "Indiquez une piste audio du workspace (ex. uploads/audio.mp3).",
        ));
    }
    let ws = crate::sandbox::workspace_dir(data_dir);
    let audio = crate::sandbox::safe_join(&ws, rel).map_err(CmdError::validation)?;
    let volume = input
        .get("volume")
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0)
        .clamp(0.0, 2.0);
    let fade_in = input
        .get("fadeInS")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .clamp(0.0, 60.0);
    let fade_out = input
        .get("fadeOutS")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .clamp(0.0, 60.0);
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let out = src_path.with_file_name(format!("{stem}-audio-{}.mp4", now_ms()));
    crate::media::replace_video_audio(&src_path, &audio, &out, volume, fade_in, fade_out)
        .await
        .map_err(CmdError::validation)?;
    let duration = crate::media::probe_duration_ms(&out);
    let prompt = format!(
        "Bande-son remplacée ({rel}, volume {volume:.2}, fondu {fade_in:.1}/{fade_out:.1} s) — {}",
        source.prompt
    );
    let asset = derived_asset(db, events, &source, "video", &out, prompt, duration);
    Ok(json!({"asset": serde_json::to_value(&asset).unwrap_or(json!({}))}))
}

/// Extracts a temporary WAV, transcribes it with whisper.cpp to SRT, and writes the `.srt`
/// sidecar next to the source video. Temporary files are always removed.
/// Extracts a temporary WAV, transcribes it with whisper.cpp to SRT, and writes the `.srt`
/// sidecar next to the source video. Temporary files are always removed.
async fn generate_srt_sidecar(
    src_path: &Path,
    data_dir: &Path,
    language: &str,
) -> Result<(String, std::path::PathBuf), CmdError> {
    let store = crate::agent_db::AgentStore::new(data_dir);
    let model = store.kv_get("voiceModelPath");
    let tmp_dir =
        std::env::temp_dir().join(format!("wroom-subs-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(&tmp_dir)
        .map_err(|e| CmdError::validation(format!("Dossier temporaire : {e}")))?;
    let wav = tmp_dir.join("audio.wav");
    let extract = crate::media::extract_audio(src_path, &wav, "wav").await;
    if let Err(e) = extract {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(CmdError::validation(e));
    }
    let srt_res = crate::voice::transcribe_to_srt(&wav, data_dir, model.as_deref(), language).await;
    let _ = fs::remove_dir_all(&tmp_dir);
    let srt = srt_res.map_err(CmdError::validation)?;
    let srt_path =
        crate::media::write_srt_sidecar(src_path, &srt, language).map_err(CmdError::validation)?;
    Ok((srt, srt_path))
}

fn sanitize_language(input: &Value, key: &str) -> String {
    let raw: String = input
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("auto")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(8)
        .collect();
    if raw.is_empty() {
        "auto".to_string()
    } else {
        raw
    }
}

async fn cmd_video_subtitles(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
    data_dir: &Path,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let source = db
        .assets
        .iter()
        .find(|a| a.id == id && a.kind == "video")
        .cloned()
        .ok_or_else(|| CmdError::not_found("Vidéo introuvable."))?;
    let src_path = std::path::PathBuf::from(&source.path);
    if !src_path.is_file() {
        return Err(CmdError::not_found(
            "Fichier vidéo introuvable sur le disque.",
        ));
    }
    let language = sanitize_language(input, "language");
    let burn = get_b(input, "burn");
    let (srt, srt_path) = generate_srt_sidecar(&src_path, data_dir, &language).await?;
    let mut asset_value = Value::Null;
    if burn {
        let stem = src_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("video");
        let out = src_path.with_file_name(format!("{stem}-subtitled-{}.mp4", now_ms()));
        crate::media::burn_subtitles(&src_path, &srt_path, &out)
            .await
            .map_err(CmdError::validation)?;
        let duration = crate::media::probe_duration_ms(&out);
        let prompt = format!("Sous-titres incrustés ({language}) — {}", source.prompt);
        let asset = derived_asset(db, events, &source, "video", &out, prompt, duration);
        asset_value = serde_json::to_value(&asset).unwrap_or(json!({}));
    }
    Ok(json!({
        "srt": srt,
        "srtPath": srt_path.to_string_lossy(),
        "language": language,
        "burned": burn,
        "asset": asset_value
    }))
}

fn cmd_image_edit(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let source = db
        .assets
        .iter()
        .find(|a| a.id == id && a.kind == "image")
        .cloned()
        .ok_or_else(|| CmdError::not_found("Image introuvable"))?;
    let src_path = Path::new(&source.path);
    if !src_path.is_file() {
        return Err(CmdError::validation(
            "Fichier image introuvable sur le disque",
        ));
    }
    let crop = input.get("crop").and_then(|c| {
        if c.is_null() {
            return None;
        }
        let x = c.get("x")?.as_u64()? as u32;
        let y = c.get("y")?.as_u64()? as u32;
        let w = c.get("w")?.as_u64()? as u32;
        let h = c.get("h")?.as_u64()? as u32;
        Some((x, y, w, h))
    });
    let format = input
        .get("format")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "png" | "jpg" | "jpeg" | "webp"))
        .unwrap_or_else(|| {
            src_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("png")
                .to_ascii_lowercase()
        });
    let opts = crate::media::ImageEdit {
        rotate: input.get("rotate").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        flip_h: get_b(input, "flipH"),
        flip_v: get_b(input, "flipV"),
        crop,
        width: input
            .get("width")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32),
        height: input
            .get("height")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32),
        format: Some(format.clone()),
        quality: input
            .get("quality")
            .and_then(|v| v.as_u64())
            .map(|v| v as u8),
    };
    let ext = if format == "jpeg" {
        "jpg"
    } else {
        format.as_str()
    };
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    let out = src_path.with_file_name(format!("{stem}-edit-{}.{}", now_ms(), ext));
    crate::media::transform_image(src_path, &out, &opts).map_err(CmdError::validation)?;
    let summary = format!(
        "Image éditée ({size} Ko, {dims}) — {format}",
        size = std::fs::metadata(&out).map(|m| m.len() / 1024).unwrap_or(0),
        dims = image::image_dimensions(&out)
            .map(|(w, h)| format!("{w}x{h}"))
            .unwrap_or_else(|_| "?".into()),
        format = format
    );
    let prompt = format!("{summary} — {}", source.prompt);
    let asset = derived_asset(db, events, &source, "image", &out, prompt, None);
    Ok(json!({"asset": serde_json::to_value(&asset).unwrap_or(json!({}))}))
}

fn cmd_prompt_preset_list(db: &Db) -> Result<Value, CmdError> {
    Ok(json!({"items": db.prompt_presets}))
}

fn cmd_prompt_preset_save(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let title = get_s(input, "title").trim().to_string();
    let prompt = get_s(input, "prompt").trim().to_string();
    if title.is_empty() {
        return Err(CmdError::validation("Titre du prompt requis."));
    }
    if title.chars().count() > 80 {
        return Err(CmdError::validation(
            "Titre du prompt trop long (80 caractères max).",
        ));
    }
    if prompt.is_empty() {
        return Err(CmdError::validation("Texte du prompt requis."));
    }
    if prompt.chars().count() > 4000 {
        return Err(CmdError::validation(
            "Prompt trop long (4000 caractères max).",
        ));
    }
    let kind = {
        let k = input
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("image")
            .trim()
            .to_ascii_lowercase();
        if matches!(k.as_str(), "image" | "video" | "chat" | "agent" | "any") {
            k
        } else {
            "image".into()
        }
    };
    let tags = input
        .get("tags")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(200)
        .collect::<String>();
    let now = now_ms();
    let id = get_opt_s(input, "id").unwrap_or_default();
    let preset = if id.is_empty() {
        let favorite = input
            .get("favorite")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let p = PromptPreset {
            id: new_id("prs_", 12),
            title,
            prompt,
            kind,
            tags,
            favorite,
            created_at: now,
            updated_at: now,
        };
        db.prompt_presets.push(p.clone());
        p
    } else {
        let p = db
            .prompt_presets
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| CmdError::not_found("Prompt enregistré introuvable."))?;
        p.title = title;
        p.prompt = prompt;
        p.kind = kind;
        p.tags = tags;
        if let Some(fav) = input.get("favorite").and_then(|v| v.as_bool()) {
            p.favorite = fav;
        }
        p.updated_at = now;
        p.clone()
    };
    db.bump();
    emit(db, events, "promptPresets", json!(db.prompt_presets));
    Ok(json!({"preset": preset, "items": db.prompt_presets}))
}

fn cmd_prompt_preset_delete(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let before = db.prompt_presets.len();
    db.prompt_presets.retain(|p| p.id != id);
    if db.prompt_presets.len() == before {
        return Err(CmdError::not_found("Prompt enregistré introuvable."));
    }
    db.bump();
    emit(db, events, "promptPresets", json!(db.prompt_presets));
    Ok(json!({"deleted": true, "items": db.prompt_presets}))
}

fn cmd_prompt_preset_favorite(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let value = get_b(input, "value");
    let preset = {
        let p = db
            .prompt_presets
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| CmdError::not_found("Prompt enregistré introuvable."))?;
        p.favorite = value;
        p.updated_at = now_ms();
        p.clone()
    };
    db.bump();
    emit(db, events, "promptPresets", json!(db.prompt_presets));
    Ok(json!({"preset": preset, "items": db.prompt_presets}))
}

fn cmd_library_views(db: &Db) -> Result<Value, CmdError> {
    let mut items = db.saved_views.clone();
    items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(json!({"items": items}))
}

fn cmd_library_view_save(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let name = get_s(input, "name").trim().to_string();
    if name.is_empty() {
        return Err(CmdError::validation("Nom de la vue requis."));
    }
    if name.chars().count() > 80 {
        return Err(CmdError::validation(
            "Nom de la vue trop long (80 caractères max).",
        ));
    }
    let filter = input.get("filter").cloned().unwrap_or_else(|| json!({}));
    if !filter.is_object() {
        return Err(CmdError::validation("Filtre de vue invalide."));
    }
    if filter.to_string().len() > 4000 {
        return Err(CmdError::validation("Filtre de vue trop volumineux."));
    }
    let now = now_ms();
    let id = get_opt_s(input, "id").unwrap_or_default();
    let view = if id.is_empty() {
        let v = SavedView {
            id: new_id("view_", 12),
            name,
            filter,
            created_at: now,
            updated_at: now,
        };
        db.saved_views.push(v.clone());
        v
    } else {
        let v = db
            .saved_views
            .iter_mut()
            .find(|v| v.id == id)
            .ok_or_else(|| CmdError::not_found("Vue enregistrée introuvable."))?;
        v.name = name;
        v.filter = filter;
        v.updated_at = now;
        v.clone()
    };
    db.bump();
    let mut items = db.saved_views.clone();
    items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    emit(db, events, "savedViews", json!(items));
    Ok(json!({"view": view, "items": items}))
}

fn cmd_library_view_delete(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let before = db.saved_views.len();
    db.saved_views.retain(|v| v.id != id);
    if db.saved_views.len() == before {
        return Err(CmdError::not_found("Vue enregistrée introuvable."));
    }
    db.bump();
    let mut items = db.saved_views.clone();
    items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    emit(db, events, "savedViews", json!(items));
    Ok(json!({"deleted": true, "items": items}))
}

fn image_output_format(input: &Value, src_path: &Path, default: &str) -> String {
    let raw = input
        .get("format")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "png" | "jpg" | "jpeg" | "webp"));
    let format = raw.unwrap_or_else(|| {
        let ext = src_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or(default)
            .to_ascii_lowercase();
        if matches!(ext.as_str(), "png" | "webp" | "jpeg" | "jpg") {
            ext
        } else {
            default.to_string()
        }
    });
    if format == "jpg" {
        "jpeg".to_string()
    } else {
        format
    }
}

fn cmd_image_upscale(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let source = db
        .assets
        .iter()
        .find(|a| a.id == id && a.kind == "image")
        .cloned()
        .ok_or_else(|| CmdError::not_found("Image introuvable"))?;
    let src_path = Path::new(&source.path);
    if !src_path.is_file() {
        return Err(CmdError::validation(
            "Fichier image introuvable sur le disque",
        ));
    }
    let factor = input
        .get("factor")
        .and_then(|v| v.as_f64())
        .unwrap_or(2.0)
        .clamp(1.0, 8.0) as f32;
    if factor < 1.05 {
        return Err(CmdError::validation(
            "Le facteur d'agrandissement doit être supérieur à 1.",
        ));
    }
    let max_dimension = input
        .get("maxDimension")
        .and_then(|v| v.as_u64())
        .map(|v| v.clamp(64, 16384) as u32);
    let format = image_output_format(input, src_path, "png");
    let ext = if format == "jpeg" {
        "jpg"
    } else {
        format.as_str()
    };
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    let out = src_path.with_file_name(format!("{stem}-upscale-{}.{}", now_ms(), ext));
    let opts = crate::media::UpscaleOptions {
        factor,
        max_dimension,
        sharpen: input
            .get("sharpen")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        format: Some(format.clone()),
        quality: input
            .get("quality")
            .and_then(|v| v.as_u64())
            .map(|v| v as u8),
    };
    crate::media::upscale_image(src_path, &out, &opts).map_err(CmdError::validation)?;
    let (nw, nh) =
        image::image_dimensions(&out).unwrap_or((source.width as u32, source.height as u32));
    let prompt = format!(
        "Upscale ×{factor:.1} ({}x{} → {nw}x{nh}, Lanczos{}) — {}",
        source.width,
        source.height,
        if opts.sharpen { " + netteté" } else { "" },
        source.prompt
    );
    let asset = derived_asset(db, events, &source, "image", &out, prompt, None);
    Ok(json!({"asset": serde_json::to_value(&asset).unwrap_or(json!({}))}))
}

fn cmd_image_retouch(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let source = db
        .assets
        .iter()
        .find(|a| a.id == id && a.kind == "image")
        .cloned()
        .ok_or_else(|| CmdError::not_found("Image introuvable"))?;
    let src_path = Path::new(&source.path);
    if !src_path.is_file() {
        return Err(CmdError::validation(
            "Fichier image introuvable sur le disque",
        ));
    }
    let num = |key: &str| -> f32 { input.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32 };
    let opts = crate::media::RetouchOptions {
        brightness: num("brightness").clamp(-100.0, 100.0),
        contrast: num("contrast").clamp(-100.0, 100.0),
        saturation: num("saturation").clamp(-100.0, 100.0),
        warmth: num("warmth").clamp(-100.0, 100.0),
        sharpen: num("sharpen").clamp(0.0, 100.0),
        auto: get_b(input, "auto"),
        format: Some(image_output_format(input, src_path, "png")),
        quality: input
            .get("quality")
            .and_then(|v| v.as_u64())
            .map(|v| v as u8),
    };
    if opts.is_identity() {
        return Err(CmdError::validation("Réglez au moins une retouche (auto, luminosité, contraste, saturation, chaleur ou netteté)."));
    }
    let format = opts.format.clone().unwrap_or_else(|| "png".into());
    let ext = if format == "jpeg" {
        "jpg"
    } else {
        format.as_str()
    };
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    let out = src_path.with_file_name(format!("{stem}-retouch-{}.{}", now_ms(), ext));
    crate::media::retouch_image(src_path, &out, &opts).map_err(CmdError::validation)?;
    let mut parts: Vec<String> = Vec::new();
    if opts.auto {
        parts.push("auto-niveaux".into());
    }
    if opts.brightness.abs() > 0.01 {
        parts.push(format!("luminosité {:+.0}", opts.brightness));
    }
    if opts.contrast.abs() > 0.01 {
        parts.push(format!("contraste {:+.0}", opts.contrast));
    }
    if opts.saturation.abs() > 0.01 {
        parts.push(format!("saturation {:+.0}", opts.saturation));
    }
    if opts.warmth.abs() > 0.01 {
        parts.push(format!("chaleur {:+.0}", opts.warmth));
    }
    if opts.sharpen > 0.1 {
        parts.push(format!("netteté {:.0}", opts.sharpen));
    }
    let prompt = format!("Retouche ({}) — {}", parts.join(", "), source.prompt);
    let asset = derived_asset(db, events, &source, "image", &out, prompt, None);
    Ok(json!({"asset": serde_json::to_value(&asset).unwrap_or(json!({}))}))
}

fn cmd_image_social_preset(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let source = db
        .assets
        .iter()
        .find(|a| a.id == id && a.kind == "image")
        .cloned()
        .ok_or_else(|| CmdError::not_found("Image introuvable"))?;
    let src_path = Path::new(&source.path);
    if !src_path.is_file() {
        return Err(CmdError::validation(
            "Fichier image introuvable sur le disque",
        ));
    }
    let key = get_s(input, "preset");
    if crate::media::social_preset(&key).is_none() {
        return Err(CmdError::validation(format!(
            "Format réseau social inconnu : {key}"
        )));
    }
    let format = image_output_format(input, src_path, "jpeg");
    let ext = if format == "jpeg" {
        "jpg"
    } else {
        format.as_str()
    };
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    let out = src_path.with_file_name(format!("{stem}-{key}-{}.{}", now_ms(), ext));
    let quality = input
        .get("quality")
        .and_then(|v| v.as_u64())
        .map(|v| v.clamp(10, 100) as u8);
    let preset = crate::media::apply_social_preset(src_path, &out, &key, Some(&format), quality)
        .map_err(CmdError::validation)?;
    let prompt = format!(
        "Format {} ({}x{}) — {}",
        preset.label, preset.width, preset.height, source.prompt
    );
    let asset = derived_asset(db, events, &source, "image", &out, prompt, None);
    Ok(json!({
        "asset": serde_json::to_value(&asset).unwrap_or(json!({})),
        "preset": {"key": preset.key, "label": preset.label, "width": preset.width, "height": preset.height}
    }))
}

fn cmd_character_list(db: &Db) -> Result<Value, CmdError> {
    Ok(json!({"items": db.characters}))
}

fn cmd_character_save(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let name = get_s(input, "name").trim().to_string();
    if name.is_empty() {
        return Err(CmdError::validation("Nom du personnage requis."));
    }
    if name.chars().count() > 80 {
        return Err(CmdError::validation(
            "Nom du personnage trop long (80 caractères max).",
        ));
    }
    let description = get_s(input, "description").trim().to_string();
    let style = input
        .get("style")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let negative = input
        .get("negative")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if description.is_empty() && style.is_empty() {
        return Err(CmdError::validation("Décrivez le personnage ou son style."));
    }
    if description.chars().count() > 600 {
        return Err(CmdError::validation(
            "Description du personnage trop longue (600 caractères max).",
        ));
    }
    if style.chars().count() > 300 {
        return Err(CmdError::validation(
            "Style du personnage trop long (300 caractères max).",
        ));
    }
    if negative.chars().count() > 300 {
        return Err(CmdError::validation(
            "Éléments à éviter trop longs (300 caractères max).",
        ));
    }
    let reference_asset_id = input
        .get("referenceAssetId")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    if let Some(aid) = &reference_asset_id {
        if !db.assets.iter().any(|a| &a.id == aid && a.kind == "image") {
            return Err(CmdError::validation("Image de référence introuvable."));
        }
    }
    let now = now_ms();
    let id = get_opt_s(input, "id").unwrap_or_default();
    let character = if id.is_empty() {
        let c = CharacterProfile {
            id: new_id("chr_", 12),
            name,
            description,
            style,
            negative,
            reference_asset_id,
            created_at: now,
            updated_at: now,
        };
        db.characters.push(c.clone());
        c
    } else {
        let c = db
            .characters
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| CmdError::not_found("Profil personnage introuvable"))?;
        c.name = name;
        c.description = description;
        c.style = style;
        c.negative = negative;
        c.reference_asset_id = reference_asset_id;
        c.updated_at = now;
        c.clone()
    };
    db.bump();
    emit(db, events, "characters", json!(db.characters));
    Ok(json!({"character": character, "items": db.characters}))
}

fn cmd_character_delete(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let before = db.characters.len();
    db.characters.retain(|c| c.id != id);
    if db.characters.len() == before {
        return Err(CmdError::not_found("Profil personnage introuvable"));
    }
    db.bump();
    emit(db, events, "characters", json!(db.characters));
    Ok(json!({"deleted": true, "items": db.characters}))
}

fn cmd_image_batch_edit(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let ids: Vec<String> = input
        .get("assetIds")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .take(100)
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return Err(CmdError::validation("Sélectionnez au moins une image."));
    }
    let width = input
        .get("width")
        .and_then(|v| v.as_u64())
        .filter(|v| *v > 0)
        .map(|v| v.min(16384) as u32);
    let height = input
        .get("height")
        .and_then(|v| v.as_u64())
        .filter(|v| *v > 0)
        .map(|v| v.min(16384) as u32);
    let requested_format = input
        .get("format")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "png" | "jpeg" | "jpg" | "webp" | "keep"));
    let quality = input
        .get("quality")
        .and_then(|v| v.as_u64())
        .map(|v| (v as u8).clamp(10, 100));
    let preset = input
        .get("preset")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    if let Some(key) = &preset {
        if crate::media::social_preset(key).is_none() {
            return Err(CmdError::validation(format!(
                "Format réseau social inconnu : {key}"
            )));
        }
    }
    let sources: Vec<Asset> = db
        .assets
        .iter()
        .filter(|a| ids.contains(&a.id) && a.kind == "image" && !a.missing)
        .cloned()
        .collect();
    if sources.is_empty() {
        return Err(CmdError::validation(
            "Aucune image valide parmi les éléments sélectionnés.",
        ));
    }
    let stamp = now_ms();
    let mut assets: Vec<Value> = Vec::new();
    let mut failed: Vec<Value> = Vec::new();
    for (i, source) in sources.iter().enumerate() {
        let src_path = Path::new(&source.path);
        let format = match requested_format.as_deref() {
            Some("png") => "png".to_string(),
            Some("webp") => "webp".to_string(),
            Some("jpeg") | Some("jpg") => "jpeg".to_string(),
            _ if preset.is_some() => "jpeg".to_string(),
            _ => src_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("png")
                .to_ascii_lowercase(),
        };
        let ext = if format == "jpeg" {
            "jpg"
        } else {
            format.as_str()
        };
        let stem = src_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("image");
        let out_suffix = preset.as_deref().unwrap_or("batch");
        let out = src_path.with_file_name(format!("{stem}-{out_suffix}-{stamp}-{i}.{ext}"));
        let result = if let Some(key) = preset.as_deref() {
            crate::media::apply_social_preset(src_path, &out, key, Some(&format), quality)
                .map(|p| format!("Format {} ({}x{})", p.label, p.width, p.height))
        } else {
            let opts = crate::media::ImageEdit {
                rotate: 0,
                flip_h: false,
                flip_v: false,
                crop: None,
                width,
                height,
                format: Some(format.clone()),
                quality,
            };
            crate::media::transform_image(src_path, &out, &opts).map(|()| {
                let dims = image::image_dimensions(&out)
                    .map(|(w, h)| format!("{w}x{h}"))
                    .unwrap_or_else(|_| "?".into());
                format!("{dims}, {format}")
            })
        };
        match result {
            Ok(label) => {
                let prompt = format!("Traitement par lot ({label}) — {}", source.prompt);
                let asset = derived_asset(db, events, source, "image", &out, prompt, None);
                assets.push(serde_json::to_value(&asset).unwrap_or(json!({})));
            }
            Err(e) => failed.push(json!({"assetId": source.id, "error": e})),
        }
    }
    Ok(json!({"assets": assets, "failed": failed, "processed": sources.len()}))
}

fn cmd_asset_provenance(db: &Db, input: &Value) -> Result<Value, CmdError> {
    let id = get_s(input, "assetId");
    let asset = db
        .assets
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| CmdError::not_found("Téléversement introuvable."))?;
    let path = Path::new(&asset.path);
    let mut manifest = crate::provenance::read_sidecar(path).unwrap_or_else(|| {
        let mut m = crate::provenance::manifest_for(
            path,
            &asset.prompt,
            &asset.kind,
            asset.parent_asset_id.as_deref(),
            &asset.sha256,
        );
        let _ = crate::provenance::sign_manifest_in_place(&mut m);
        m
    });
    if crate::provenance::read_sidecar(path).is_none() && path.is_file() {
        let _ = crate::provenance::write_sidecar(path, &manifest);
    }
    let verified = crate::provenance::verify_manifest(path, &manifest).unwrap_or(false);
    if let Some(obj) = manifest.as_object_mut() {
        obj.insert("verified".into(), json!(verified));
    }
    Ok(json!({
        "manifest": manifest,
        "verified": verified,
        "signed": false,
        "sidecarPath": crate::provenance::sidecar_path(path).to_string_lossy()
    }))
}

pub fn emit_api_event(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    state: &AppState,
    error: Option<String>,
) {
    let listening = state
        .api_listening
        .load(std::sync::atomic::Ordering::Relaxed);
    let port = state
        .api_port_bound
        .load(std::sync::atomic::Ordering::Relaxed);
    let status = api_status_value(db, listening, port, error);
    emit(db, events, "api", status);
}

async fn run(
    app: &AppHandle,
    state: &AppState,
    db: &mut Db,
    events: &mut Vec<EventItem>,
    command: &str,
    input: &Value,
) -> Result<Value, CmdError> {
    let paths = &state.paths;
    match command {
        // ------------------------------------------------------------ providers
        "provider.list" => Ok(json!(providers_view(db))),
        "provider.save" => cmd_provider_save(db, events, input),
        "provider.remove" => cmd_provider_remove(db, events, input),
        "provider.test" => cmd_provider_test(db, events, input).await,
        "provider.detectModels" => cmd_provider_detect_models(db, events, input).await,
        "provider.setModels" => cmd_provider_set_models(db, events, input),
        "provider.pullModel" => cmd_provider_pull_model(app, state, db, input).await,
        // ------------------------------------------------------------ app / window
        "app.snapshot" => {
            let listening = state
                .api_listening
                .load(std::sync::atomic::Ordering::Relaxed);
            let port = state
                .api_port_bound
                .load(std::sync::atomic::Ordering::Relaxed);
            Ok(build_snapshot(db, paths, listening, port, None))
        }
        "app.ping" => Ok(json!({"t": now_ms()})),
        "app.markReady" => {
            let ms = state.started.elapsed().as_millis() as i64;
            let field_ms = |key: &str| -> u64 {
                input
                    .get(key)
                    .and_then(|v| v.as_f64())
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .map(|v| v.round() as u64)
                    .unwrap_or(0)
            };
            let ui_ready = field_ms("ms");
            let script = field_ms("scriptMs");
            let snap = field_ms("snapMs");
            if ui_ready > 0 {
                state
                    .ui_ready_ms
                    .store(ui_ready, std::sync::atomic::Ordering::Relaxed);
            }
            if script > 0 {
                state
                    .ui_script_ms
                    .store(script, std::sync::atomic::Ordering::Relaxed);
            }
            if snap > 0 {
                state
                    .ui_snapshot_ms
                    .store(snap, std::sync::atomic::Ordering::Relaxed);
            }
            Ok(json!({
                "processMs": ms,
                "first": true,
                "uiReadyMs": state.ui_ready_ms.load(std::sync::atomic::Ordering::Relaxed),
                "scriptMs": state.ui_script_ms.load(std::sync::atomic::Ordering::Relaxed),
                "snapMs": state.ui_snapshot_ms.load(std::sync::atomic::Ordering::Relaxed)
            }))
        }
        "app.setRoute" => {
            let route = get_s(input, "route");
            db.settings.last_route = route;
            let s = serde_json::to_value(&db.settings).unwrap_or(json!({}));
            emit(db, events, "settings", s);
            Ok(Value::Null)
        }
        "app.dismissRecovered" => Ok(Value::Null),
        "app.quit" => {
            let force = get_b(input, "force");
            let running = db.jobs.iter().filter(|j| is_job_running(&j.state)).count() as i64;
            if !force && running > 0 {
                return Ok(json!({"needsConfirm": true, "running": running}));
            }
            let app2 = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(150)).await;
                app2.exit(0);
            });
            Ok(json!({"needsConfirm": false, "running": running}))
        }
        "app.quitInfo" => {
            let running = db.jobs.iter().filter(|j| is_job_running(&j.state)).count() as i64;
            Ok(json!({"running": running}))
        }
        "app.trayExplained" => {
            db.settings.close_to_tray_explained = true;
            let s = serde_json::to_value(&db.settings).unwrap_or(json!({}));
            emit(db, events, "settings", s);
            Ok(Value::Null)
        }
        "app.openUrl" => {
            let url = get_s(input, "url");
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err(CmdError::new(
                    "Chỉ mở được liên kết http hoặc https",
                    "validation",
                ));
            }
            let _ = open::that(url);
            Ok(Value::Null)
        }
        "win.minimize" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.minimize();
            }
            Ok(Value::Null)
        }
        "win.maximize" => {
            if let Some(w) = app.get_webview_window("main") {
                if w.is_maximized().unwrap_or(false) {
                    let _ = w.unmaximize();
                } else {
                    let _ = w.maximize();
                }
            }
            Ok(Value::Null)
        }
        "win.close" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.close();
            }
            Ok(Value::Null)
        }

        // ------------------------------------------------------------ settings
        "computer.status" => Ok(computer::status_with(
            db.settings.computer_enabled,
            db.settings.computer_scope.clone(),
            paths,
        )),
        "computer.resolveApproval" => {
            let id = get_s(input, "id");
            let allow = get_b(input, "allow");
            let scope = get_opt_s(input, "scope");
            if let Some(s) = scope.as_deref() {
                if !matches!(s, "once" | "task" | "site" | "always" | "session" | "hour") {
                    return Err(CmdError::validation("Portée d'approbation invalide"));
                }
            }
            let resolved = crate::agent::resolve_approval_scoped(
                &app,
                &state.approvals,
                &id,
                allow,
                if allow { scope.as_deref() } else { None },
            )
            .await;
            Ok(json!({ "resolved": resolved, "scope": scope }))
        }
        "settings.set" => {
            let key = get_s(input, "key");
            let value = input.get("value").cloned().unwrap_or(Value::Null);
            match key.as_str() {
                "perAccountConcurrency" => {
                    let n = value.as_i64().unwrap_or(1).clamp(1, 8);
                    db.settings.per_account_concurrency = n;
                }
                "globalConcurrency" => {
                    let n = value
                        .as_i64()
                        .ok_or_else(|| CmdError::validation("Giá trị cài đặt không hợp lệ"))?;
                    if !(1..=100).contains(&n) {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.global_concurrency = n;
                }
                "preSubmitRetries" => {
                    let n = value.as_i64().unwrap_or(2);
                    if !(0..=2).contains(&n) {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.pre_submit_retries = n;
                }
                "notifications" => db.settings.notifications = value.as_bool().unwrap_or(true),
                "launchAtLogin" => {
                    let on = value
                        .as_bool()
                        .ok_or_else(|| CmdError::validation("Giá trị cài đặt không hợp lệ"))?;
                    db.settings.launch_at_login = on;
                }
                "displayMode" => {
                    let v = value.as_str().unwrap_or("auto");
                    if !matches!(v, "auto" | "full" | "light" | "solid") {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.display_mode = v.into();
                }
                "onboardingStep" => {
                    let n = value.as_i64().unwrap_or(0);
                    if !(0..=4).contains(&n) {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.onboarding_step = n;
                }
                "riskAccepted" => db.settings.risk_accepted = value.as_bool().unwrap_or(false),
                "lastRoute" => {
                    db.settings.last_route = value.as_str().unwrap_or("/studio").to_string()
                }
                "closeToTrayExplained" => {
                    db.settings.close_to_tray_explained = value.as_bool().unwrap_or(false)
                }
                "extendMaxSteps" => {
                    let n = value.as_i64().unwrap_or(6);
                    if !(1..=60).contains(&n) {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.extend_max_steps = n;
                }
                "bridgeHttpEnabled" => {
                    db.settings.bridge_http_enabled = value.as_bool().unwrap_or(true)
                }
                "concurrencyUiPages" => {
                    let n = value.as_i64().unwrap_or(1);
                    if !(1..=8).contains(&n) {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    if n > db.settings.global_concurrency {
                        return Err(CmdError::validation(
                            "Số trang giao diện không được lớn hơn tổng việc cùng lúc",
                        ));
                    }
                    db.settings.concurrency_ui_pages = n;
                }
                "language" => {
                    let v = value.as_str().unwrap_or("fr");
                    if !matches!(v, "fr" | "en") {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.language = v.into();
                }
                "updateCheck" => db.settings.update_check = value.as_bool().unwrap_or(true),
                "computerEnabled" => {
                    db.settings.computer_enabled = value.as_bool().unwrap_or(false)
                }
                "computerScope" => {
                    let v = value.as_str().unwrap_or("ask");
                    if !matches!(v, "ask" | "always") {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.computer_scope = v.into();
                }
                "theme" => {
                    let v = value.as_str().unwrap_or("system");
                    if !matches!(v, "system" | "light" | "dark") {
                        return Err(CmdError::validation("Giá trị cài đặt không hợp lệ"));
                    }
                    db.settings.theme = v.into();
                }
                _ => return Err(CmdError::validation("Giá trị cài đặt không hợp lệ")),
            }
            let s = serde_json::to_value(&db.settings).unwrap_or(json!({}));
            emit(db, events, "settings", s.clone());
            if key == "bridgeHttpEnabled" {
                emit(db, events, "engine", engine_status(db));
            }
            Ok(s)
        }
        "settings.pickLibraryDir" => {
            let Some(dir) = rfd::FileDialog::new().pick_folder() else {
                return Ok(Value::Null);
            };
            let dir_s = dir.to_string_lossy().to_string();
            let probe = dir.join(format!(".wroom-write-test-{}", std::process::id()));
            match fs::write(&probe, b"ok") {
                Ok(_) => {
                    let _ = fs::remove_file(&probe);
                }
                Err(_) => {
                    return Err(CmdError::new(
                        "Không ghi được vào thư mục này — chọn thư mục khác",
                        "not_writable",
                    ))
                }
            }
            db.settings.library_dir = dir_s;
            let s = serde_json::to_value(&db.settings).unwrap_or(json!({}));
            emit(db, events, "settings", s.clone());
            Ok(s)
        }
        "settings.openDataDir" => {
            let _ = open::that(&paths.data_dir);
            Ok(Value::Null)
        }
        "diagnostics.export" => {
            let Some(dest) = rfd::FileDialog::new()
                .set_file_name("Wroom-chan-doan.zip")
                .add_filter("ZIP", &["zip"])
                .save_file()
            else {
                return Ok(Value::Null);
            };
            let file = fs::File::create(&dest).map_err(|e| CmdError::internal(e.to_string()))?;
            let mut zipw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zipw.start_file("state.json", opts)
                .map_err(|e| CmdError::internal(e.to_string()))?;
            let _ = zipw.write_all(
                serde_json::to_string_pretty(db)
                    .unwrap_or_default()
                    .as_bytes(),
            );
            if let Ok(bytes) = fs::read(paths.data_dir.join("agent.db")) {
                zipw.start_file("agent.db", opts)
                    .map_err(|e| CmdError::internal(e.to_string()))?;
                let _ = zipw.write_all(&bytes);
            }
            if let Ok(rd) = fs::read_dir(&paths.logs_dir) {
                for e in rd.flatten() {
                    if e.path().is_file() {
                        if let Ok(bytes) = fs::read(e.path()) {
                            zipw.start_file(
                                format!("logs/{}", e.file_name().to_string_lossy()),
                                opts,
                            )
                            .map_err(|err| CmdError::internal(err.to_string()))?;
                            let _ = zipw.write_all(&bytes);
                        }
                    }
                }
            }
            let file = zipw
                .finish()
                .map_err(|e| CmdError::internal(e.to_string()))?;
            let bytes = file.metadata().map(|m| m.len() as i64).unwrap_or(0);
            Ok(json!({"path": dest.to_string_lossy(), "bytes": bytes}))
        }
        "engine.clearUiChanged" => {
            db.ui_changed_kinds.clear();
            emit(db, events, "engine", engine_status(db));
            Ok(Value::Null)
        }

        // ------------------------------------------------------------ jobs
        "job.create" => cmd_job_create(db, events, input),
        "job.cancel" => cmd_job_cancel(db, events, input),
        "job.retry" => cmd_job_retry(db, events, input),
        "job.retryNow" => cmd_job_retry_now(db, events, input),
        "job.prioritize" => cmd_job_prioritize(db, events, input),
        "job.changeAccount" => cmd_job_change_account(db, events, input),
        "job.resolveReview" => cmd_job_resolve_review(db, events, input),
        "job.get" => cmd_job_get(db, input),
        "job.query" => cmd_job_query(db, input),
        "job.stateCounts" => cmd_job_state_counts(db, input),
        "job.markFailedSeen" => cmd_job_mark_failed_seen(db, events),
        "job.delete" => cmd_job_delete(db, events, input),
        "job.clearFinished" => cmd_job_clear_finished(db, events, input),

        // ------------------------------------------------------------ batches
        "batch.parse" => cmd_batch_parse(db, input),
        "batch.pickFile" => cmd_batch_pick_file(input),
        "batch.saveDraft" => cmd_batch_save_draft(db, events, input),
        "batch.start" => cmd_batch_start(db, events, paths, input),
        "batch.pause" => cmd_batch_pause(db, events, input),
        "batch.resume" => cmd_batch_resume(db, events, input),
        "batch.cancelRemaining" => cmd_batch_cancel_remaining(db, events, input),
        "batch.retryFailed" => cmd_batch_retry_failed(db, events, input),
        "batch.delete" => cmd_batch_delete(db, events, input),
        "batch.exportCsv" => cmd_batch_export_csv(db, input),
        "batch.openFolder" => cmd_batch_open_folder(db, input),
        "batch.fromAssets" => cmd_batch_from_assets(db, events, input),

        // ------------------------------------------------------------ references / chat
        "reference.pick" => cmd_reference_pick(db, paths, input),
        "reference.addPath" => cmd_reference_add_path(db, paths, input),
        "reference.addBytes" => cmd_reference_add_bytes(db, paths, input),
        "reference.fromAsset" => cmd_reference_from_asset(db, paths, input),
        "chat.create" => cmd_chat_create(db, events, input),
        "chat.compare" => cmd_chat_compare(db, events, input),
        "chat.comparison" => cmd_chat_comparison(db, input),
        "chat.pickAttachment" => cmd_chat_pick_attachment(db, paths, input),
        "chat.attachPath" => cmd_chat_attach_path(db, paths, input),
        "chat.attachBytes" => cmd_chat_attach_bytes(db, paths, input),
        "chat.conversation" => cmd_chat_conversation(db, input),
        "chat.readText" => cmd_chat_read_text(db, input),

        // ------------------------------------------------------------ extend / chains
        "extend.start" => cmd_extend_start(db, events, input),
        "chain.get" => cmd_chain_get(db, input),
        "chain.list" => cmd_chain_list(db),
        "chain.cancel" => cmd_chain_cancel(db, events, input),
        "chain.continue" => cmd_chain_continue(db, events, input),

        // ------------------------------------------------------------ library
        "library.query" => cmd_library_query(db, input),
        "library.facets" => cmd_library_facets(db),
        "library.reveal" => cmd_library_reveal(db, input),
        "library.open" => cmd_library_open(db, input),
        "library.copyFile" => cmd_library_copy_file(db, input),
        "library.trash" => cmd_library_trash(db, events, input),
        "library.favorite" => cmd_library_favorite(db, events, input),
        "library.rescan" => cmd_library_rescan(db, events),
        "library.get" => cmd_library_get(db, input),
        "library.collections" => cmd_library_collections(db),
        "library.collectionSave" => cmd_library_collection_save(db, events, input),
        "library.collectionDelete" => cmd_library_collection_delete(db, events, input),
        "library.setMeta" => cmd_library_set_meta(db, events, input),
        "library.duplicates" => cmd_library_duplicates(db),
        "library.metadata" => cmd_library_metadata(db, input),
        "library.exportZip" => cmd_library_export_zip(db, input, &state.paths.data_dir),
        "image.edit" => cmd_image_edit(db, events, input),
        "image.batchEdit" => cmd_image_batch_edit(db, events, input),
        "image.upscale" => cmd_image_upscale(db, events, input),
        "image.retouch" => cmd_image_retouch(db, events, input),
        "image.socialPreset" => cmd_image_social_preset(db, events, input),
        "media.socialPresets" => Ok(json!({
            "items": crate::media::social_presets().iter().map(|p| json!({
                "key": p.key, "label": p.label, "width": p.width, "height": p.height
            })).collect::<Vec<_>>()
        })),
        "character.list" => cmd_character_list(db),
        "character.save" => cmd_character_save(db, events, input),
        "character.delete" => cmd_character_delete(db, events, input),
        "promptPreset.list" => cmd_prompt_preset_list(db),
        "promptPreset.save" => cmd_prompt_preset_save(db, events, input),
        "promptPreset.delete" => cmd_prompt_preset_delete(db, events, input),
        "promptPreset.favorite" => cmd_prompt_preset_favorite(db, events, input),
        "library.views" => cmd_library_views(db),
        "library.viewSave" => cmd_library_view_save(db, events, input),
        "library.viewDelete" => cmd_library_view_delete(db, events, input),
        "video.trim" => cmd_video_trim(db, events, input).await,
        "video.frame" => cmd_video_frame(db, events, input).await,
        "video.frames" => cmd_video_frames(db, events, input).await,
        "video.timeline" => cmd_video_timeline(db, events, input, &state.paths.data_dir).await,
        "video.extractAudio" => {
            cmd_video_extract_audio(db, events, input, &state.paths.data_dir).await
        }
        "video.replaceAudio" => {
            cmd_video_replace_audio(db, events, input, &state.paths.data_dir).await
        }
        "video.subtitles" => cmd_video_subtitles(db, events, input, &state.paths.data_dir).await,
        "video.subtitlesApply" => {
            cmd_video_subtitles_apply(db, events, input, &state.paths.data_dir).await
        }
        "video.batchProcess" => {
            cmd_video_batch_process(db, events, input, &state.paths.data_dir).await
        }
        "video.batchExport" => {
            cmd_video_batch_export(db, events, input, &state.paths.data_dir).await
        }
        "timeline.list" => {
            let mut items: Vec<TimelineProject> = db.timeline_projects.clone();
            items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
            Ok(
                json!({"items": items.iter().map(|p| serde_json::to_value(p).unwrap_or(json!({}))).collect::<Vec<_>>()}),
            )
        }
        "timeline.save" => cmd_timeline_save(db, events, input),
        "timeline.delete" => cmd_timeline_delete(db, events, input),
        "timeline.duplicate" => cmd_timeline_duplicate(db, events, input),
        "asset.provenance" => cmd_asset_provenance(db, input),

        // ------------------------------------------------------------ api
        "api.status" => {
            let listening = state
                .api_listening
                .load(std::sync::atomic::Ordering::Relaxed);
            let port = state
                .api_port_bound
                .load(std::sync::atomic::Ordering::Relaxed);
            Ok(api_status_value(db, listening, port, None))
        }
        "api.setEnabled" => {
            let enabled = get_b(input, "enabled");
            db.settings.api_enabled = enabled;
            api_server::sync_api_server(
                app,
                state,
                db.settings.api_enabled,
                db.settings.api_port,
                &db.settings.api_access,
            )
            .await;
            emit_api_event(db, events, state, None);
            let listening = state
                .api_listening
                .load(std::sync::atomic::Ordering::Relaxed);
            let port = state
                .api_port_bound
                .load(std::sync::atomic::Ordering::Relaxed);
            Ok(api_status_value(db, listening, port, None))
        }
        "api.setPort" => {
            let port = get_i(input, "port");
            if !(1024..=65535).contains(&port) {
                return Err(CmdError::validation("Cổng phải từ 1024 đến 65535"));
            }
            db.settings.api_port = port as u16;
            api_server::sync_api_server(
                app,
                state,
                db.settings.api_enabled,
                db.settings.api_port,
                &db.settings.api_access,
            )
            .await;
            emit_api_event(db, events, state, None);
            let listening = state
                .api_listening
                .load(std::sync::atomic::Ordering::Relaxed);
            let bound = state
                .api_port_bound
                .load(std::sync::atomic::Ordering::Relaxed);
            Ok(api_status_value(db, listening, bound, None))
        }
        "api.setAccess" => {
            let access = get_s(input, "access");
            match access.as_str() {
                "local" | "lan" => {
                    db.settings.api_access = access;
                    api_server::sync_api_server(
                        app,
                        state,
                        db.settings.api_enabled,
                        db.settings.api_port,
                        &db.settings.api_access,
                    )
                    .await;
                    emit_api_event(db, events, state, None);
                    let listening = state
                        .api_listening
                        .load(std::sync::atomic::Ordering::Relaxed);
                    let port = state
                        .api_port_bound
                        .load(std::sync::atomic::Ordering::Relaxed);
                    Ok(api_status_value(db, listening, port, None))
                }
                _ => Err(CmdError::new(
                    "Đường hầm Cloudflare chưa được hỗ trợ trong bản Rust này",
                    "unavailable",
                )),
            }
        }
        "api.setNamedTunnel" => Err(CmdError::new(
            "Đường hầm Cloudflare chưa được hỗ trợ trong bản Rust này",
            "unavailable",
        )),
        "api.clearTunnelToken" | "api.retryTunnel" => {
            let listening = state
                .api_listening
                .load(std::sync::atomic::Ordering::Relaxed);
            let port = state
                .api_port_bound
                .load(std::sync::atomic::Ordering::Relaxed);
            Ok(api_status_value(db, listening, port, None))
        }
        "api.setDomain" => {
            if get_b(input, "enabled") {
                return Err(CmdError::new(
                    "Tên miền riêng (Caddy) chưa được hỗ trợ trong bản Rust này",
                    "unavailable",
                ));
            }
            db.settings.api_domain_enabled = false;
            let listening = state
                .api_listening
                .load(std::sync::atomic::Ordering::Relaxed);
            let port = state
                .api_port_bound
                .load(std::sync::atomic::Ordering::Relaxed);
            let status = api_status_value(db, listening, port, None);
            emit(db, events, "api", status.clone());
            Ok(status)
        }
        "api.domainRetry" | "api.domainCheck" | "api.revokeClient" | "api.dismissConsent" => {
            let listening = state
                .api_listening
                .load(std::sync::atomic::Ordering::Relaxed);
            let port = state
                .api_port_bound
                .load(std::sync::atomic::Ordering::Relaxed);
            Ok(api_status_value(db, listening, port, None))
        }
        "api.createKey" => cmd_api_create_key(db, events, state, input),
        "api.revokeKey" => {
            let id = get_s(input, "id");
            if let Some(k) = db.api_keys.iter_mut().find(|k| k.id == id) {
                k.revoked_at = Some(now_ms());
            }
            emit_api_event(db, events, state, None);
            let listening = state
                .api_listening
                .load(std::sync::atomic::Ordering::Relaxed);
            let port = state
                .api_port_bound
                .load(std::sync::atomic::Ordering::Relaxed);
            Ok(api_status_value(db, listening, port, None))
        }
        "api.requestLog" => {
            let limit = input
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(50)
                .clamp(1, 200) as usize;
            let mut logs: Vec<&ApiRequestRec> = db.api_requests.iter().collect();
            logs.sort_by(|a, b| b.seq.cmp(&a.seq));
            let items: Vec<Value> = logs
                .into_iter()
                .take(limit)
                .map(|l| serde_json::to_value(l).unwrap_or(json!({})))
                .collect();
            Ok(json!(items))
        }
        "api.openDocs" => {
            let listening = state
                .api_listening
                .load(std::sync::atomic::Ordering::Relaxed);
            if !listening {
                return Err(CmdError::new("API đang tắt", "unavailable"));
            }
            let _ = open::that(format!(
                "http://127.0.0.1:{}/v1/openapi.json",
                db.settings.api_port
            ));
            Ok(Value::Null)
        }

        // ------------------------------------------------------------ updates (stub)
        "update.status" => Ok(update_status_value(env!("CARGO_PKG_VERSION"))),
        "update.check" => Ok(update_status_value(env!("CARGO_PKG_VERSION"))),
        "update.download"
        | "update.cancel"
        | "update.install"
        | "update.rollback"
        | "update.dismissJustUpdated"
        | "update.openPage" => Ok(update_status_value(env!("CARGO_PKG_VERSION"))),

        // ------------------------------------------------------------ skill
        "skill.info" => {
            let home = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
            let target = home.join(".claude").join("skills").join("wroom");
            Ok(json!({"target": target.to_string_lossy(), "exists": target.exists()}))
        }
        "skill.install" => cmd_skill_install(input),
        "skill.saveZip" => cmd_skill_save_zip(),

        // ------------------------------------------------------------ employees & tasks
        "employee.detail" => staff::cmd_employee_detail(db, paths, input),
        "employee.create" => staff::cmd_employee_create(db, events, paths, input),
        "employee.importZip" => staff::cmd_employee_import_zip(db, events, paths, input),
        "employee.update" => staff::cmd_employee_update(db, events, paths, input),
        "employee.remove" => staff::cmd_employee_remove(db, events, paths, input),
        "employee.detach" => staff::cmd_employee_detach(db, events, paths, input),
        "employee.sync" => staff::cmd_employee_sync(db, events, paths, input),
        "employee.readFile" => staff::cmd_employee_read_file(db, paths, input),
        "employee.writeFile" => staff::cmd_employee_write_file(db, events, paths, input),
        "employee.restore" => staff::cmd_employee_restore(db, events, paths, input),
        "employee.exportZip" => staff::cmd_employee_export_zip(db, paths, input),
        "employee.previewSwap" => staff::cmd_employee_preview_swap(db, paths, input),
        "employee.swap" => staff::cmd_employee_swap(db, events, paths, input),
        "employee.retrySwap" => staff::cmd_employee_retry_swap(db, events, input),
        "employee.undoSwap" => staff::cmd_employee_undo_swap(db, events, input),
        "task.list" => staff::cmd_task_list(db, input),
        "task.detail" => staff::cmd_task_detail(db, input),
        "task.assign" => staff::cmd_task_assign(db, events, paths, input),
        "task.reply" => staff::cmd_task_reply(db, events, paths, input),
        "task.rerun" => staff::cmd_task_rerun(db, events, paths, input),
        "task.cancel" => staff::cmd_task_cancel(db, events, input),
        "task.remove" => staff::cmd_task_remove(db, events, input),

        _ => Err(CmdError::new("Lệnh không hợp lệ", "unknown_command")),
    }
}

async fn cmd_provider_pull_model(
    app: &AppHandle,
    state: &AppState,
    db: &mut Db,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let p = db
        .providers
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or_else(|| CmdError::not_found("Fournisseur introuvable"))?;
    if p.kind != "ollama" {
        return Err(CmdError::validation(
            "Seul un fournisseur Ollama peut télécharger un modèle",
        ));
    }
    let model = {
        let m = get_s(input, "model").trim().to_string();
        if m.is_empty() {
            p.chat_model.trim().to_string()
        } else {
            m
        }
    };
    if model.is_empty() {
        return Err(CmdError::validation("Nom du modèle requis"));
    }
    {
        let pulls = state.pulls.lock().await;
        if let Some(cur) = pulls.get(&id) {
            if !cur.get("done").and_then(|v| v.as_bool()).unwrap_or(true) {
                return Ok(cur.clone());
            }
        }
    }
    let initial = json!({"providerId": id, "model": model, "status": "starting", "completed": 0, "total": 0, "done": false, "error": null});
    {
        let mut pulls = state.pulls.lock().await;
        pulls.insert(id.clone(), initial.clone());
    }
    let app2 = app.clone();
    let id2 = id.clone();
    let model2 = model.clone();
    let base = p.base_url.trim().trim_end_matches('/').to_string();
    let paths = state.paths.clone();
    let db_arc = state.db.clone();
    tauri::async_runtime::spawn(async move {
        let emit_pull = |app: &AppHandle, value: Value| {
            let ev = vec![EventItem {
                kind: "provider.pull".into(),
                payload: value,
                rev: 0,
            }];
            let _ = app.emit("muse:events", &ev);
        };
        let result: Result<(), String> = async {
            let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).build().map_err(|e| e.to_string())?;
            let resp = client
                .post(format!("{}/api/pull", base))
                .json(&json!({"model": model2, "stream": true}))
                .send()
                .await
                .map_err(|e| format!("Ollama injoignable : {}", e))?;
            let status = resp.status();
            if !status.is_success() {
                let t = resp.text().await.unwrap_or_default();
                return Err(format!("Ollama ({}) : {}", status.as_u16(), t.chars().take(200).collect::<String>()));
            }
            let mut resp = resp;
            let mut buf = String::new();
            let mut last_status = String::new();
            let mut last_total: u64 = 0;
            let mut last_completed: u64 = 0;
            loop {
                let chunk = resp.chunk().await.map_err(|e| format!("Téléchargement interrompu : {}", e))?;
                let Some(chunk) = chunk else { break };
                buf.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(pos) = buf.find('\n') {
                    let line: String = buf.drain(..=pos).collect();
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    if let Ok(v) = serde_json::from_str::<Value>(line) {
                        if let Some(err) = v.get("error").and_then(|e| e.as_str()) {
                            return Err(err.to_string());
                        }
                        if let Some(s) = v.get("status").and_then(|s| s.as_str()) {
                            last_status = s.to_string();
                        }
                        if let Some(t) = v.get("total").and_then(|t| t.as_u64()) {
                            last_total = t;
                        }
                        if let Some(c) = v.get("completed").and_then(|c| c.as_u64()) {
                            last_completed = c;
                        }
                        let progress = json!({"providerId": id2, "model": model2, "status": last_status, "completed": last_completed, "total": last_total, "done": false, "error": null});
                        {
                            let state = app2.state::<AppState>();
                            state.pulls.lock().await.insert(id2.clone(), progress.clone());
                        }
                        emit_pull(&app2, progress);
                    }
                }
            }
            let final_progress = json!({"providerId": id2, "model": model2, "status": "success", "completed": last_completed.max(last_total), "total": last_total, "done": true, "error": null});
            let mut events: Vec<EventItem> = Vec::new();
            {
                let mut db = db_arc.lock().await;
                {
                    let rev = db.rev + 1;
                    if let Some(slot) = db.providers.iter_mut().find(|p| p.id == id2) {
                        slot.chat_model = model2.clone();
                        slot.state = "ready".into();
                        slot.last_check_at = Some(now_ms());
                        slot.last_error = None;
                        slot.rev = rev;
                    }
                }
                let pv = providers_view(&db);
                let caps = enabled_capabilities(&db);
                emit(&mut db, &mut events, "providers", json!(pv));
                emit(&mut db, &mut events, "snapshotCaps", caps);
                save_db(&paths, &db);
            }
            {
                let state = app2.state::<AppState>();
                state.pulls.lock().await.insert(id2.clone(), final_progress.clone());
            }
            let mut all = events;
            all.push(EventItem { kind: "provider.pull".into(), payload: final_progress, rev: 0 });
            let _ = app2.emit("muse:events", &all);
            Ok(())
        }
        .await;
        if let Err(e) = result {
            let err_progress = json!({"providerId": id2, "model": model2, "status": "error", "completed": 0, "total": 0, "done": true, "error": e});
            {
                let state = app2.state::<AppState>();
                state
                    .pulls
                    .lock()
                    .await
                    .insert(id2.clone(), err_progress.clone());
            }
            emit_pull(&app2, err_progress);
        }
    });
    Ok(initial)
}

fn cmd_provider_save(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let kind = get_s(input, "kind");
    if !matches!(kind.as_str(), "ollama" | "openrouter" | "openai") {
        return Err(CmdError::validation("Type de fournisseur invalide"));
    }
    let label = get_s(input, "label").trim().to_string();
    if label.is_empty() {
        return Err(CmdError::validation("Nom du fournisseur requis"));
    }
    let base_url = get_s(input, "baseUrl")
        .trim()
        .trim_end_matches('/')
        .to_string();
    if base_url.is_empty() {
        return Err(CmdError::validation("URL de base requise"));
    }
    let enabled = input
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let chat_model = input
        .get("chatModel")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let image_model = input
        .get("imageModel")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let video_model = input
        .get("videoModel")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let force_models = input.get("forceModels").and_then(|v| v.as_bool());
    let new_key = input
        .get("apiKey")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let clear_key = get_b(input, "clearKey");
    let id_opt = get_opt_s(input, "id");
    let rev = db.rev + 1;
    let provider = if let Some(id) = id_opt {
        let p = db
            .providers
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| CmdError::not_found("Fournisseur introuvable"))?;
        let endpoint_changed = p.kind != kind || norm_cmp(&p.base_url) != norm_cmp(&base_url);
        p.kind = kind;
        p.label = label;
        p.base_url = base_url;
        p.chat_model = chat_model;
        p.image_model = image_model;
        p.video_model = video_model;
        if let Some(f) = force_models {
            p.force_models = f;
        }
        if endpoint_changed {
            p.available_models.clear();
            p.models_checked_at = None;
            p.models_error = None;
        }
        p.enabled = enabled;
        if let Some(k) = new_key {
            crate::secrets::set_secret(&p.id, &k).map_err(CmdError::internal)?;
            p.api_key = k;
        }
        if clear_key {
            crate::secrets::delete_secret(&p.id);
            p.api_key.clear();
        }
        p.state = "unknown".into();
        p.last_error = None;
        p.last_check_at = None;
        p.latency_ms = None;
        p.rev = rev;
        p.clone()
    } else {
        let mut id = if kind == "ollama" {
            "ollama".to_string()
        } else {
            new_id("prv_", 10)
        };
        while db.providers.iter().any(|p| p.id == id) {
            id = new_id("prv_", 10);
        }
        let mut p = Provider::new(
            &id,
            &kind,
            &label,
            &base_url,
            &chat_model,
            &image_model,
            &video_model,
        );
        if let Some(k) = new_key {
            crate::secrets::set_secret(&p.id, &k).map_err(CmdError::internal)?;
            p.api_key = k;
        }
        p.enabled = enabled;
        if let Some(f) = force_models {
            p.force_models = f;
        }
        p.rev = rev;
        db.providers.push(p.clone());
        p
    };
    emit(db, events, "providers", json!(providers_view(db)));
    emit(db, events, "snapshotCaps", enabled_capabilities(db));
    Ok(provider_view(&provider))
}

fn cmd_provider_remove(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    db.providers.retain(|p| p.id != id);
    emit(db, events, "providers", json!(providers_view(db)));
    emit(db, events, "snapshotCaps", enabled_capabilities(db));
    Ok(Value::Null)
}

async fn cmd_provider_test(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let p = db
        .providers
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or_else(|| CmdError::not_found("Fournisseur introuvable"))?;
    let check = crate::engine::test_provider(&p).await;
    let rev = db.rev + 1;
    let view = if let Some(slot) = db.providers.iter_mut().find(|x| x.id == id) {
        slot.state = if check.ok {
            "ready".into()
        } else {
            "error".into()
        };
        slot.last_check_at = Some(now_ms());
        slot.last_error = check.error;
        slot.latency_ms = check.latency_ms;
        if let Some(models) = check.models {
            slot.available_models = models;
            slot.models_checked_at = Some(now_ms());
            slot.models_error = None;
        } else {
            slot.models_error = check.models_error;
        }
        slot.rev = rev;
        provider_view(slot)
    } else {
        return Err(CmdError::not_found("Fournisseur introuvable"));
    };
    emit(db, events, "providers", json!(providers_view(db)));
    Ok(view)
}

async fn cmd_provider_detect_models(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let p = db
        .providers
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or_else(|| CmdError::not_found("Fournisseur introuvable"))?;
    let rev = db.rev + 1;
    let result = crate::engine::detect_models(&p).await;
    match result {
        Ok(mut det) => {
            let now = now_ms();
            let models: Vec<String> = det["models"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let view = if let Some(slot) = db.providers.iter_mut().find(|x| x.id == id) {
                slot.available_models = models;
                slot.models_checked_at = Some(now);
                slot.models_error = None;
                slot.rev = rev;
                provider_view(slot)
            } else {
                return Err(CmdError::not_found("Fournisseur introuvable"));
            };
            det["providerId"] = json!(id);
            det["provider"] = view;
            emit(db, events, "providers", json!(providers_view(db)));
            Ok(det)
        }
        Err(e) => {
            if let Some(slot) = db.providers.iter_mut().find(|x| x.id == id) {
                slot.models_error = Some(e.clone());
                slot.models_checked_at = Some(now_ms());
                slot.rev = rev;
            }
            emit(db, events, "providers", json!(providers_view(db)));
            Err(CmdError::internal(e))
        }
    }
}

fn cmd_provider_set_models(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    input: &Value,
) -> Result<Value, CmdError> {
    let id = get_s(input, "id");
    let rev = db.rev + 1;
    let slot = db
        .providers
        .iter_mut()
        .find(|p| p.id == id)
        .ok_or_else(|| CmdError::not_found("Fournisseur introuvable"))?;
    if let Some(chat) = input.get("chatModel").and_then(|v| v.as_str()) {
        slot.chat_model = chat.trim().to_string();
    }
    if let Some(image) = input.get("imageModel").and_then(|v| v.as_str()) {
        slot.image_model = image.trim().to_string();
    }
    if let Some(video) = input.get("videoModel").and_then(|v| v.as_str()) {
        slot.video_model = video.trim().to_string();
    }
    if let Some(force) = input.get("forceModels").and_then(|v| v.as_bool()) {
        slot.force_models = force;
    }
    slot.state = "unknown".into();
    slot.last_error = None;
    slot.last_check_at = None;
    slot.latency_ms = None;
    slot.rev = rev;
    let view = provider_view(slot);
    emit(db, events, "providers", json!(providers_view(db)));
    emit(db, events, "snapshotCaps", enabled_capabilities(db));
    Ok(view)
}

fn norm_cmp(s: &str) -> String {
    s.trim().trim_end_matches('/').to_lowercase()
}

fn b62(len: usize) -> String {
    const B62: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut rng = rand::thread_rng();
    let mut out = String::new();
    while out.len() < len {
        let mut buf = [0u8; 1];
        rng.fill_bytes(&mut buf);
        let b = buf[0];
        if b >= 248 {
            continue;
        }
        out.push(B62[(b % 62) as usize] as char);
    }
    out
}

fn cmd_api_create_key(
    db: &mut Db,
    events: &mut Vec<EventItem>,
    state: &AppState,
    input: &Value,
) -> Result<Value, CmdError> {
    let name = get_s(input, "name").trim().to_string();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(CmdError::validation("Tên khoá cần 1–40 ký tự"));
    }
    let scope = get_s(input, "scope");
    if !matches!(scope.as_str(), "generate" | "read" | "staff") {
        return Err(CmdError::validation("Quyền khoá không hợp lệ"));
    }
    if db
        .api_keys
        .iter()
        .filter(|k| k.revoked_at.is_none())
        .count()
        >= 20
    {
        return Err(CmdError::validation("Tối đa 20 khoá đang hoạt động"));
    }
    let id = b62(8);
    let mut secret_bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut secret_bytes);
    use base64::Engine;
    let secret = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(secret_bytes);
    let token = format!("{}{}_{}", API_KEY_PREFIX, id, secret);
    let mut h = Sha256::new();
    h.update(token.as_bytes());
    let hash = hex::encode(h.finalize());
    let rec = ApiKeyRec {
        id: id.clone(),
        name,
        scope,
        token_sha256: hash,
        created_at: now_ms(),
        last_used_at: None,
        revoked_at: None,
    };
    db.api_keys.push(rec.clone());
    emit_api_event(db, events, state, None);
    Ok(json!({"key": api_key_view(&rec), "token": token}))
}

const SKILL_FILES: [(&str, &str); 6] = [
    (
        "wroom/SKILL.md",
        include_str!("../../../agent-kit/wroom/SKILL.md"),
    ),
    (
        "wroom/references/setup.md",
        include_str!("../../../agent-kit/wroom/references/setup.md"),
    ),
    (
        "wroom/references/tools.md",
        include_str!("../../../agent-kit/wroom/references/tools.md"),
    ),
    (
        "wroom/references/employees.md",
        include_str!("../../../agent-kit/wroom/references/employees.md"),
    ),
    (
        "wroom/references/workflows.md",
        include_str!("../../../agent-kit/wroom/references/workflows.md"),
    ),
    (
        "wroom/references/troubleshooting.md",
        include_str!("../../../agent-kit/wroom/references/troubleshooting.md"),
    ),
];

fn cmd_skill_install(input: &Value) -> Result<Value, CmdError> {
    let home = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
    let target = home.join(".claude").join("skills").join("wroom");
    let replace = get_b(input, "replace");
    let exists = target.exists();
    if exists && !replace {
        return Err(CmdError::new(
            "Thư mục skill đã có — chọn Thay thế hoặc Huỷ",
            "conflict",
        ));
    }
    let parent = target
        .parent()
        .ok_or_else(|| CmdError::internal("Đường dẫn không hợp lệ"))?;
    let _ = fs::create_dir_all(parent);
    let tag = format!("{}-{}", std::process::id(), new_id("", 6));
    let temp = parent.join(format!(".wroom-new-{}", tag));
    let old = parent.join(format!(".wroom-old-{}", tag));
    let _ = fs::remove_dir_all(&temp);
    let mut out_files = Vec::new();
    for (name, text) in SKILL_FILES {
        let rel = name.strip_prefix("wroom/").unwrap_or(name);
        let dest = temp.join(rel);
        if let Some(p) = dest.parent() {
            fs::create_dir_all(p)
                .map_err(|e| CmdError::new(format!("Không ghi được tệp: {e}"), "io"))?;
        }
        fs::write(&dest, text.as_bytes())
            .map_err(|e| CmdError::new(format!("Không ghi được tệp: {e}"), "io"))?;
        out_files.push(
            json!({"path": name, "sha256": sha256_hex(text.as_bytes()), "bytes": text.len()}),
        );
    }
    if exists {
        if fs::rename(&target, &old).is_err() {
            let _ = fs::remove_dir_all(&temp);
            return Err(CmdError::new("Không thay được thư mục skill", "io"));
        }
    }
    if let Err(e) = fs::rename(&temp, &target) {
        if exists {
            let _ = fs::rename(&old, &target);
        }
        let _ = fs::remove_dir_all(&temp);
        return Err(CmdError::new(format!("Không cài được skill: {e}"), "io"));
    }
    let _ = fs::remove_dir_all(&old);
    Ok(json!({"target": target.to_string_lossy(), "files": out_files, "replaced": exists}))
}

fn cmd_skill_save_zip() -> Result<Value, CmdError> {
    let name = format!("wroom-skill-{}.zip", env!("CARGO_PKG_VERSION"));
    let Some(dest) = rfd::FileDialog::new()
        .set_file_name(&name)
        .add_filter("ZIP", &["zip"])
        .save_file()
    else {
        return Ok(Value::Null);
    };
    let file = fs::File::create(&dest).map_err(|e| CmdError::internal(e.to_string()))?;
    let mut zipw = zip::ZipWriter::new(file);
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, text) in SKILL_FILES {
        zipw.start_file(name, opts)
            .map_err(|e| CmdError::internal(e.to_string()))?;
        let _ = zipw.write_all(text.as_bytes());
    }
    let file = zipw
        .finish()
        .map_err(|e| CmdError::internal(e.to_string()))?;
    let bytes = file.metadata().map(|m| m.len() as i64).unwrap_or(0);
    Ok(json!({"path": dest.to_string_lossy(), "bytes": bytes}))
}

#[allow(dead_code)]
fn _keep_path(_p: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_image_edit_resizes_and_converts_selected_images() {
        let base = std::env::temp_dir().join(format!("wroom-batch-{}", now_ms()));
        std::fs::create_dir_all(&base).unwrap();
        let make = |name: &str| {
            let p = base.join(name);
            let img =
                image::RgbaImage::from_fn(120, 80, |x, y| image::Rgba([x as u8, y as u8, 90, 255]));
            img.save(&p).unwrap();
            p
        };
        let p1 = make("a.png");
        let p2 = make("b.png");
        let mut db = Db::default();
        let mut events = Vec::new();
        let mk_asset = |id: &str, path: &std::path::Path| Asset {
            id: id.into(),
            job_id: "j".into(),
            batch_id: None,
            path: path.to_string_lossy().to_string(),
            sha256: String::new(),
            kind: "image".into(),
            mime: "image/png".into(),
            width: 120,
            height: 80,
            duration_ms: None,
            filename: None,
            bytes: 10,
            favorite: false,
            trashed_at: None,
            missing: false,
            account_alias: None,
            prompt: "test".into(),
            site: "local".into(),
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
        };
        db.assets.push(mk_asset("a1", &p1));
        db.assets.push(mk_asset("a2", &p2));
        let out = cmd_image_batch_edit(
            &mut db,
            &mut events,
            &json!({"assetIds": ["a1", "a2"], "width": 60, "format": "webp", "quality": 80}),
        )
        .unwrap();
        let assets = out["assets"].as_array().unwrap();
        assert_eq!(assets.len(), 2);
        assert!(out["failed"].as_array().unwrap().is_empty());
        for a in assets {
            let path = a["path"].as_str().unwrap();
            assert!((image::image_dimensions(path).unwrap()) == (60, 40));
            assert!(path.ends_with(".webp"));
        }
        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn media_pro_commands_upscale_retouch_social_batch_and_characters() {
        let base = std::env::temp_dir().join(format!("wroom-pro-cmd-{}", now_ms()));
        std::fs::create_dir_all(&base).unwrap();
        let src = base.join("photo.png");
        let img = image::RgbaImage::from_fn(200, 150, |x, y| {
            image::Rgba([(x % 255) as u8, (y % 255) as u8, 120, 255])
        });
        img.save(&src).unwrap();
        let mut db = Db::default();
        let mut events = Vec::new();
        db.assets.push(Asset {
            id: "img_pro".into(),
            job_id: "j".into(),
            batch_id: None,
            path: src.to_string_lossy().to_string(),
            sha256: String::new(),
            kind: "image".into(),
            mime: "image/png".into(),
            width: 200,
            height: 150,
            duration_ms: None,
            filename: None,
            bytes: 10,
            favorite: false,
            trashed_at: None,
            missing: false,
            account_alias: None,
            prompt: "portrait original".into(),
            site: "local".into(),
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
        });
        let up = cmd_image_upscale(
            &mut db,
            &mut events,
            &json!({"assetId": "img_pro", "factor": 2, "format": "png"}),
        )
        .unwrap();
        assert_eq!(up["asset"]["width"], 400);
        assert_eq!(up["asset"]["height"], 300);
        let ret = cmd_image_retouch(
            &mut db,
            &mut events,
            &json!({"assetId": "img_pro", "auto": true, "brightness": 12, "format": "jpeg"}),
        )
        .unwrap();
        assert!(ret["asset"]["prompt"]
            .as_str()
            .unwrap()
            .contains("Retouche"));
        let identity = cmd_image_retouch(&mut db, &mut events, &json!({"assetId": "img_pro"}));
        assert!(identity.is_err());
        let social = cmd_image_social_preset(
            &mut db,
            &mut events,
            &json!({"assetId": "img_pro", "preset": "youtube_thumb"}),
        )
        .unwrap();
        assert_eq!(social["asset"]["width"], 1280);
        assert_eq!(social["asset"]["height"], 720);
        assert_eq!(social["preset"]["key"], "youtube_thumb");
        let batch = cmd_image_batch_edit(
            &mut db,
            &mut events,
            &json!({"assetIds": ["img_pro"], "preset": "instagram_post"}),
        )
        .unwrap();
        assert_eq!(batch["assets"][0]["width"], 1080);
        assert_eq!(batch["assets"][0]["height"], 1080);

        let saved = cmd_character_save(&mut db, &mut events, &json!({"name": "Léa", "description": "Détective rousse", "style": "noir cinéma", "negative": "lunettes", "referenceAssetId": "img_pro"})).unwrap();
        let id = saved["character"]["id"].as_str().unwrap().to_string();
        assert_eq!(saved["items"].as_array().unwrap().len(), 1);
        let updated = cmd_character_save(&mut db, &mut events, &json!({"id": id, "name": "Léa", "description": "Détective rousse, imperméable", "style": "noir cinéma"})).unwrap();
        assert_eq!(
            updated["character"]["description"],
            "Détective rousse, imperméable"
        );
        assert!(cmd_character_save(
            &mut db,
            &mut events,
            &json!({"name": "", "description": "x"})
        )
        .is_err());
        assert!(cmd_character_save(
            &mut db,
            &mut events,
            &json!({"name": "X", "description": "x", "referenceAssetId": "absent"})
        )
        .is_err());
        let deleted = cmd_character_delete(&mut db, &mut events, &json!({"id": id})).unwrap();
        assert_eq!(deleted["deleted"], true);
        assert!(deleted["items"].as_array().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn prompt_presets_and_saved_views_commands_work() {
        let mut db = Db::default();
        let mut events = Vec::new();
        let saved = cmd_prompt_preset_save(
            &mut db,
            &mut events,
            &json!({"title": "Renard hiver", "prompt": "Un renard roux dans la neige", "kind": "image", "tags": "animal, hiver"}),
        )
        .unwrap();
        let id = saved["preset"]["id"].as_str().unwrap().to_string();
        assert_eq!(saved["items"].as_array().unwrap().len(), 1);
        assert!(
            cmd_prompt_preset_save(&mut db, &mut events, &json!({"title": "", "prompt": "x"}))
                .is_err()
        );
        assert!(
            cmd_prompt_preset_save(&mut db, &mut events, &json!({"title": "x", "prompt": ""}))
                .is_err()
        );
        let fav =
            cmd_prompt_preset_favorite(&mut db, &mut events, &json!({"id": id, "value": true}))
                .unwrap();
        assert_eq!(fav["preset"]["favorite"], true);
        let updated = cmd_prompt_preset_save(&mut db, &mut events, &json!({"id": id, "title": "Renard hiver 2", "prompt": "Un renard roux", "kind": "video"})).unwrap();
        assert_eq!(updated["preset"]["kind"], "video");
        assert_eq!(updated["preset"]["favorite"], true);
        let listed = cmd_prompt_preset_list(&db).unwrap();
        assert_eq!(listed["items"].as_array().unwrap().len(), 1);
        let deleted = cmd_prompt_preset_delete(&mut db, &mut events, &json!({"id": id})).unwrap();
        assert_eq!(deleted["deleted"], true);
        assert!(deleted["items"].as_array().unwrap().is_empty());

        let view = cmd_library_view_save(&mut db, &mut events, &json!({"name": "Grandes images", "filter": {"kind": "image", "favorite": true, "sort": "largest"}})).unwrap();
        let vid = view["view"]["id"].as_str().unwrap().to_string();
        assert_eq!(view["items"].as_array().unwrap().len(), 1);
        assert!(
            cmd_library_view_save(&mut db, &mut events, &json!({"name": "", "filter": {}}))
                .is_err()
        );
        assert!(cmd_library_view_save(
            &mut db,
            &mut events,
            &json!({"name": "X", "filter": "bad"})
        )
        .is_err());
        let updated_view = cmd_library_view_save(&mut db, &mut events, &json!({"id": vid, "name": "Vidéos longues", "filter": {"kind": "video", "sort": "longest"}})).unwrap();
        assert_eq!(updated_view["view"]["name"], "Vidéos longues");
        assert_eq!(
            cmd_library_views(&db).unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let removed = cmd_library_view_delete(&mut db, &mut events, &json!({"id": vid})).unwrap();
        assert_eq!(removed["deleted"], true);
        assert!(cmd_library_views(&db).unwrap()["items"]
            .as_array()
            .unwrap()
            .is_empty());
    }
}
