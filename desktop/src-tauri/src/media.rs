//! Advanced media helpers: multi-scene storyboard planning, video trim/keyframe extraction and probing.
use serde_json::{json, Value};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

/// Pure deterministic storyboard planner: turns an idea into 2–6 coherent scenes with shot directions.
pub fn storyboard_plan(idea: &str, scenes: usize, kind: &str) -> Value {
    let idea = idea.trim();
    let scenes = scenes.clamp(2, 6);
    let shots = [
        (
            "Plan large d'ouverture",
            "plan large, establishing shot, ambiance posée, lumière naturelle",
        ),
        (
            "Plan moyen",
            "plan moyen, personnage principal au centre, mouvement fluide",
        ),
        (
            "Gros plan",
            "gros plan expressif, détails du visage et de la matière, faible profondeur de champ",
        ),
        (
            "Action",
            "plan d'action dynamique, mouvement de caméra latéral, énergie visuelle",
        ),
        (
            "Insert / détail",
            "plan serré sur un détail clé de l'action, texture riche",
        ),
        (
            "Plan de clôture",
            "plan de clôture émotionnel, lumière douce, composition équilibrée",
        ),
    ];
    let continuity = "Cohérence stricte : même personnage (visage, coiffure, vêtements), même style visuel, même palette et même éclairage entre toutes les scènes.";
    let mut list = Vec::new();
    for i in 0..scenes {
        let (title, direction) = shots[((i as f64) * ((shots.len() - 1) as f64)
            / ((scenes - 1).max(1) as f64))
            .round() as usize]
            .clone();
        let prompt = format!(
            "Scène {}/{} — {} : {}. Sujet : {}. {}. {}",
            i + 1,
            scenes,
            title,
            direction,
            idea,
            if kind == "video" {
                "Plan vidéo destiné à un montage multi-scènes, transitions fluides."
            } else {
                "Composition image cohérente avec la série."
            },
            continuity
        );
        list.push(json!({
            "index": i as i64 + 1,
            "title": title,
            "shot": direction,
            "prompt": prompt,
            "durationS": if kind == "video" { 5 } else { 0 },
            "transition": if i == scenes - 1 { "fondu au noir" } else { "coupe franche" }
        }));
    }
    json!({
        "idea": idea,
        "kind": if kind == "image" { "image" } else { "video" },
        "scenes": list,
        "continuity": continuity,
        "summary": format!("{} scènes cohérentes générées à partir de : {}", scenes, crate::sandbox::truncate_chars(idea, 80))
    })
}

async fn run_ff(args: &[String], timeout_s: u64) -> Result<(), String> {
    let mut cmd = tokio::process::Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error"]).args(args);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = cmd
        .spawn()
        .map_err(|e| format!("ffmpeg indisponible : {e}"))?;
    let out = tokio::time::timeout(Duration::from_secs(timeout_s), child.wait_with_output())
        .await
        .map_err(|_| "ffmpeg a dépassé le délai.".to_string())?
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "ffmpeg a échoué : {}",
            crate::sandbox::truncate_chars(&String::from_utf8_lossy(&out.stderr), 300)
        ))
    }
}

pub async fn trim_video(
    input: &Path,
    output: &Path,
    start_s: f64,
    end_s: f64,
) -> Result<(), String> {
    if !input.is_file() {
        return Err("Vidéo source introuvable.".into());
    }
    let start = start_s.max(0.0);
    let end = end_s.max(0.0);
    if !(end > start) {
        return Err("La fin doit être après le début.".into());
    }
    if end - start > 600.0 {
        return Err("Découpe limitée à 600 secondes.".into());
    }
    if let Some(parent) = output.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let args = vec![
        "-ss".into(),
        format!("{start:.3}"),
        "-to".into(),
        format!("{end:.3}"),
        "-i".into(),
        input.to_string_lossy().to_string(),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        "23".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "160k".into(),
        output.to_string_lossy().to_string(),
    ];
    run_ff(&args, 300).await
}

pub async fn extract_frame(input: &Path, output: &Path, at_s: f64) -> Result<(), String> {
    if !input.is_file() {
        return Err("Vidéo source introuvable.".into());
    }
    let at = at_s.max(0.0);
    if let Some(parent) = output.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let args = vec![
        "-ss".into(),
        format!("{at:.3}"),
        "-i".into(),
        input.to_string_lossy().to_string(),
        "-frames:v".into(),
        "1".into(),
        "-q:v".into(),
        "2".into(),
        output.to_string_lossy().to_string(),
    ];
    run_ff(&args, 60).await?;
    if output.is_file() {
        Ok(())
    } else {
        Err("Aucune image extraite (timestamp hors durée ?).".into())
    }
}

pub fn probe_duration_ms(path: &Path) -> Option<i64> {
    let out = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=nw=1:nk=1",
        ])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .ok()?;
    if raw.is_finite() && raw >= 0.0 {
        Some((raw * 1000.0).round() as i64)
    } else {
        None
    }
}

pub fn make_video_thumb(path: &Path, dest: &Path) -> bool {
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ok = std::process::Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-ss", "0.5", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=640:-1"])
        .arg(dest)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    ok && dest.is_file()
}

pub fn file_sha256(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    std::fs::read(path)
        .map(|bytes| hex::encode(Sha256::digest(&bytes)))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storyboard_plan_is_coherent_and_bounded() {
        let plan = storyboard_plan("Un astronaute explore une planète de glace", 4, "video");
        let scenes = plan["scenes"].as_array().unwrap();
        assert_eq!(scenes.len(), 4);
        assert_eq!(scenes[0]["index"], 1);
        assert_eq!(scenes[3]["index"], 4);
        for s in scenes {
            let prompt = s["prompt"].as_str().unwrap();
            assert!(prompt.contains("astronaute"));
            assert!(prompt.contains("Cohérence stricte"));
        }
        assert!(plan["continuity"].as_str().unwrap().contains("même style"));
        let clamped = storyboard_plan("x", 99, "image");
        assert_eq!(clamped["scenes"].as_array().unwrap().len(), 6);
    }
    #[tokio::test]
    async fn trim_and_extract_frame_with_ffmpeg_when_available() {
        if !crate::sandbox::binary_available("ffmpeg") {
            return;
        }
        let base = std::env::temp_dir().join(format!(
            "wroom-media-test-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        let src = base.join("src.mp4");
        let gen = tokio::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=160x90:d=1",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&src)
            .status()
            .await;
        let Ok(st) = gen else {
            let _ = std::fs::remove_dir_all(&base);
            return;
        };
        if !st.success() || !src.is_file() {
            let _ = std::fs::remove_dir_all(&base);
            return;
        }
        let trimmed = base.join("trim.mp4");
        trim_video(&src, &trimmed, 0.0, 0.5).await.unwrap();
        assert!(trimmed.is_file());
        let frame = base.join("frame.jpg");
        extract_frame(&src, &frame, 0.2).await.unwrap();
        assert!(frame.is_file());
        assert!(std::fs::metadata(&frame)
            .map(|m| m.len() > 0)
            .unwrap_or(false));
        let _ = std::fs::remove_dir_all(&base);
    }
}
