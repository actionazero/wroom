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

/// Composes a multi-segment timeline with ffmpeg: trims each clip, joins with transition(s) and
/// optionally muxes an audio track from the workspace. `cut` concatenates without transition.
pub async fn compose_timeline(
    clips: &[(std::path::PathBuf, f64, f64)],
    transition: &str,
    transition_s: f64,
    audio: Option<&Path>,
    output: &Path,
) -> Result<(), String> {
    if clips.is_empty() {
        return Err("Aucun segment dans la timeline.".into());
    }
    if clips.len() > 12 {
        return Err("Timeline limitée à 12 segments.".into());
    }
    for (path, start, end) in clips {
        if !path.is_file() {
            return Err(format!("Segment introuvable : {}", path.display()));
        }
        if !(end > start) {
            return Err("Chaque segment doit avoir une fin après son début.".into());
        }
    }
    if let Some(parent) = output.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let t = transition_s.clamp(0.1, 2.0);
    let transition = match transition {
        "cut" | "fade" | "dissolve" | "wipeleft" | "wiperight" | "slideleft" | "slideright"
        | "slideup" | "slidedown" => transition,
        _ => "fade",
    };
    let mut args: Vec<String> = Vec::new();
    let mut durations = Vec::new();
    for (path, start, end) in clips {
        let s = start.max(0.0);
        let dur = (end - s).max(0.1);
        durations.push(dur);
        args.extend([
            "-ss".into(),
            format!("{s:.3}"),
            "-t".into(),
            format!("{dur:.3}"),
            "-i".into(),
            path.to_string_lossy().to_string(),
        ]);
    }
    let audio_idx = if let Some(a) = audio {
        if !a.is_file() {
            return Err("Piste audio introuvable dans le workspace.".into());
        }
        let idx = clips.len();
        args.extend(["-i".into(), a.to_string_lossy().to_string()]);
        Some(idx)
    } else {
        None
    };
    let mut filter = String::new();
    for i in 0..clips.len() {
        filter.push_str(&format!(
            "[{i}:v]scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=24,setpts=PTS-STARTPTS[v{i}];"
        ));
    }
    if clips.len() == 1 || transition == "cut" {
        if clips.len() == 1 {
            filter.push_str("[v0]null[vout]");
        } else {
            let ins: String = (0..clips.len()).map(|i| format!("[v{i}]")).collect();
            filter.push_str(&format!("{ins}concat=n={}:v=1:a=0[vout]", clips.len()));
        }
    } else {
        let mut cur = "v0".to_string();
        let mut acc = durations[0];
        for i in 1..clips.len() {
            let out = format!("vx{i}");
            let off = (acc - t).max(0.0);
            filter.push_str(&format!(
                "[{cur}][v{i}]xfade=transition={transition}:duration={t:.3}:offset={off:.3}[{out}];"
            ));
            acc = off + durations[i];
            cur = out;
        }
        filter.push_str(&format!("[{cur}]null[vout]"));
    }
    args.extend([
        "-filter_complex".into(),
        filter,
        "-map".into(),
        "[vout]".into(),
    ]);
    if let Some(idx) = audio_idx {
        args.extend([
            "-map".into(),
            format!("{idx}:a"),
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            "160k".into(),
            "-shortest".into(),
        ]);
    } else {
        args.push("-an".into());
    }
    args.extend([
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        "23".into(),
        output.to_string_lossy().to_string(),
    ]);
    run_ff(&args, 360).await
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
    #[tokio::test]
    async fn compose_timeline_with_transition_and_audio_when_ffmpeg_available() {
        if !crate::sandbox::binary_available("ffmpeg") {
            return;
        }
        let base = std::env::temp_dir().join(format!(
            "wroom-timeline-{}-{}",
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
                "color=c=red:s=160x90:d=1",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&src)
            .status()
            .await;
        if !matches!(gen, Ok(s) if s.success()) || !src.is_file() {
            let _ = std::fs::remove_dir_all(&base);
            return;
        }
        let audio = base.join("tone.wav");
        let agen = tokio::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:a",
                "pcm_s16le",
            ])
            .arg(&audio)
            .status()
            .await;
        let audio_ok = matches!(agen, Ok(s) if s.success()) && audio.is_file();
        let out = base.join("timeline.mp4");
        let clips = vec![(src.clone(), 0.0, 0.5), (src.clone(), 0.0, 0.5)];
        compose_timeline(
            &clips,
            "fade",
            0.2,
            if audio_ok {
                Some(audio.as_path())
            } else {
                None
            },
            &out,
        )
        .await
        .unwrap();
        assert!(out.is_file());
        assert!(std::fs::metadata(&out)
            .map(|m| m.len() > 1000)
            .unwrap_or(false));
        let _ = std::fs::remove_dir_all(&base);
    }
}
