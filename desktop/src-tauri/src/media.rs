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

/// Parses an LLM JSON storyboard response; falls back to the deterministic planner if invalid.
pub fn parse_llm_storyboard(raw: &str, idea: &str, kind: &str, scenes: usize) -> Value {
    let cleaned = raw
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let parsed: Option<Value> = serde_json::from_str(cleaned).ok().or_else(|| {
        let start = cleaned.find(['{', '['])?;
        let end = cleaned.rfind(['}', ']'])?;
        serde_json::from_str(&cleaned[start..=end]).ok()
    });
    let array = parsed.as_ref().and_then(|v| {
        v.get("scenes")
            .and_then(|s| s.as_array())
            .cloned()
            .or_else(|| v.as_array().cloned())
    });
    let Some(items) = array else {
        let mut fallback = storyboard_plan(idea, scenes, kind);
        fallback["modelUsed"] = json!(false);
        fallback["fallback"] = json!(true);
        return fallback;
    };
    let continuity = "Cohérence stricte : même personnage (visage, coiffure, vêtements), même style visuel, même palette et même éclairage entre toutes les scènes.";
    let mut list = Vec::new();
    for (i, item) in items.iter().take(6).enumerate() {
        let title = item
            .get("title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("Scène {}", i + 1));
        let shot = item
            .get("shot")
            .and_then(|v| v.as_str())
            .unwrap_or("plan cohérent")
            .to_string();
        let prompt = item
            .get("prompt")
            .and_then(|v| v.as_str())
            .map(String::from)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("{title} — {shot}. Sujet : {idea}. {continuity}"));
        let duration = item
            .get("durationS")
            .and_then(|v| v.as_f64())
            .unwrap_or(if kind == "video" { 5.0 } else { 0.0 })
            .clamp(1.0, 30.0);
        let transition = item
            .get("transition")
            .and_then(|v| v.as_str())
            .unwrap_or(if i + 1 == items.len().min(6) {
                "fondu au noir"
            } else {
                "coupe franche"
            })
            .to_string();
        list.push(json!({
            "index": (i + 1) as i64,
            "title": title,
            "shot": shot,
            "prompt": prompt,
            "durationS": if kind == "video" { duration.round() as i64 } else { 0 },
            "transition": transition
        }));
    }
    if list.is_empty() {
        let mut fallback = storyboard_plan(idea, scenes, kind);
        fallback["modelUsed"] = json!(false);
        fallback["fallback"] = json!(true);
        return fallback;
    }
    json!({
        "idea": idea,
        "kind": if kind == "image" { "image" } else { "video" },
        "scenes": list,
        "continuity": continuity,
        "summary": format!("{} scènes générées par le modèle pour : {}", list.len(), crate::sandbox::truncate_chars(idea, 80)),
        "modelUsed": true,
        "fallback": false
    })
}

/// Computes normalized waveform peaks (0..1) from an audio file via ffmpeg raw PCM.
pub async fn audio_waveform(path: &Path, buckets: usize) -> Result<Vec<f32>, String> {
    if !path.is_file() {
        return Err("Fichier audio introuvable.".into());
    }
    let buckets = buckets.clamp(16, 400);
    let mut cmd = tokio::process::Command::new("ffmpeg");
    cmd.args(["-v", "error", "-i"])
        .arg(path)
        .args(["-ac", "1", "-ar", "8000", "-f", "s16le", "pipe:1"]);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = cmd
        .spawn()
        .map_err(|e| format!("ffmpeg indisponible : {e}"))?;
    let out = tokio::time::timeout(Duration::from_secs(45), child.wait_with_output())
        .await
        .map_err(|_| "Analyse audio trop longue.".to_string())?
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "ffmpeg a échoué : {}",
            crate::sandbox::truncate_chars(&String::from_utf8_lossy(&out.stderr), 200)
        ));
    }
    let samples: Vec<i16> = out
        .stdout
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect();
    if samples.is_empty() {
        return Ok(vec![0.0; buckets]);
    }
    let size = (samples.len() as f64 / buckets as f64).ceil().max(1.0) as usize;
    let mut peaks = Vec::with_capacity(buckets);
    let mut max_peak = 0.0f32;
    for b in 0..buckets {
        let slice = &samples[(b * size).min(samples.len())..((b + 1) * size).min(samples.len())];
        let peak = slice
            .iter()
            .map(|s| (*s as f32).abs() / 32768.0)
            .fold(0.0f32, f32::max);
        max_peak = max_peak.max(peak);
        peaks.push(peak);
    }
    let max_peak = max_peak.max(1e-6);
    for p in &mut peaks {
        *p = (*p / max_peak).clamp(0.0, 1.0);
    }
    Ok(peaks)
}

#[derive(Clone, Debug, Default)]
pub struct ImageEdit {
    pub rotate: i32,
    pub flip_h: bool,
    pub flip_v: bool,
    pub crop: Option<(u32, u32, u32, u32)>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub format: Option<String>,
    pub quality: Option<u8>,
}

/// Applies local image transformations (rotate, flip, crop, resize, convert) and writes a new
/// file. Dimensions are bounded to 16384 px to avoid accidental memory blowups.
pub fn transform_image(src: &Path, out: &Path, opts: &ImageEdit) -> Result<(), String> {
    use image::GenericImageView;
    if !src.is_file() {
        return Err("Image introuvable.".into());
    }
    let mut img = image::open(src).map_err(|e| format!("Lecture image impossible : {e}"))?;
    let rot = ((opts.rotate % 360) + 360) % 360;
    match rot {
        90 => img = img.rotate90(),
        180 => img = img.rotate180(),
        270 => img = img.rotate270(),
        _ => {}
    }
    if opts.flip_h {
        img = img.fliph();
    }
    if opts.flip_v {
        img = img.flipv();
    }
    if let Some((x, y, w, h)) = opts.crop {
        let (iw, ih) = img.dimensions();
        if w == 0 || h == 0 || x >= iw || y >= ih || x + w > iw || y + h > ih {
            return Err(format!(
                "Recadrage invalide ({x},{y},{w},{h}) pour une image {iw}x{ih}."
            ));
        }
        img = img.crop_imm(x, y, w, h);
    }
    if opts.width.is_some() || opts.height.is_some() {
        let (iw, ih) = img.dimensions();
        let max_w = opts.width.unwrap_or(iw).clamp(1, 16384) as f64;
        let max_h = opts.height.unwrap_or(ih).clamp(1, 16384) as f64;
        let scale = match (opts.width, opts.height) {
            (Some(_), Some(_)) => (max_w / iw as f64).min(max_h / ih as f64),
            (Some(_), None) => max_w / iw as f64,
            (None, Some(_)) => max_h / ih as f64,
            _ => 1.0,
        };
        let nw = ((iw as f64 * scale).round() as u32).clamp(1, 16384);
        let nh = ((ih as f64 * scale).round() as u32).clamp(1, 16384);
        if nw != iw || nh != ih {
            img = img.resize_exact(nw, nh, image::imageops::FilterType::Lanczos3);
        }
    }
    let fmt = opts
        .format
        .as_deref()
        .map(|s| s.to_ascii_lowercase())
        .or_else(|| {
            out.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
        })
        .unwrap_or_else(|| "png".into());
    write_image_file(&img, out, &fmt, opts.quality)
}

fn write_image_file(
    img: &image::DynamicImage,
    out: &Path,
    fmt: &str,
    quality: Option<u8>,
) -> Result<(), String> {
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match fmt.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => {
            let file = std::fs::File::create(out).map_err(|e| format!("Écriture image : {e}"))?;
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(
                std::io::BufWriter::new(file),
                quality.unwrap_or(90).clamp(10, 100),
            );
            let rgb = img.to_rgb8();
            enc.encode(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|e| format!("Encodage JPEG : {e}"))?;
        }
        "webp" => {
            let file = std::fs::File::create(out).map_err(|e| format!("Écriture image : {e}"))?;
            let rgba = img.to_rgba8();
            let enc = image::codecs::webp::WebPEncoder::new_lossless(std::io::BufWriter::new(file));
            enc.encode(
                rgba.as_raw(),
                rgba.width(),
                rgba.height(),
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|e| format!("Encodage WebP : {e}"))?;
        }
        _ => {
            let file = std::fs::File::create(out).map_err(|e| format!("Écriture image : {e}"))?;
            let mut writer = std::io::BufWriter::new(file);
            img.write_to(&mut writer, image::ImageFormat::Png)
                .map_err(|e| format!("Encodage PNG : {e}"))?;
        }
    }
    Ok(())
}

fn sharpen_rgba(src: &image::RgbaImage, amount: f32) -> image::RgbaImage {
    let (w, h) = src.dimensions();
    let mut out = src.clone();
    if w < 3 || h < 3 || amount <= 0.0 {
        return out;
    }
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let p = src.get_pixel(x, y);
            let left = src.get_pixel(x - 1, y);
            let right = src.get_pixel(x + 1, y);
            let up = src.get_pixel(x, y - 1);
            let down = src.get_pixel(x, y + 1);
            let mut np = *p;
            for c in 0..3 {
                let avg = (left[c] as f32 + right[c] as f32 + up[c] as f32 + down[c] as f32) / 4.0;
                let v = p[c] as f32 + amount * (p[c] as f32 - avg);
                np[c] = v.round().clamp(0.0, 255.0) as u8;
            }
            out.put_pixel(x, y, np);
        }
    }
    out
}

/// Local high-quality upscale (Lanczos3) with optional unsharp mask.
#[derive(Clone, Debug)]
pub struct UpscaleOptions {
    pub factor: f32,
    pub max_dimension: Option<u32>,
    pub sharpen: bool,
    pub format: Option<String>,
    pub quality: Option<u8>,
}

pub fn upscale_image(src: &Path, out: &Path, opts: &UpscaleOptions) -> Result<(), String> {
    use image::GenericImageView;
    if !src.is_file() {
        return Err("Image introuvable.".into());
    }
    let img = image::open(src).map_err(|e| format!("Lecture image impossible : {e}"))?;
    let (iw, ih) = img.dimensions();
    let factor = opts.factor.clamp(1.0, 8.0) as f64;
    let max_dim = opts.max_dimension.unwrap_or(16384).clamp(64, 16384) as f64;
    let mut scale = factor;
    let longest = iw.max(ih) as f64;
    if longest * scale > max_dim {
        scale = max_dim / longest;
    }
    let nw = ((iw as f64 * scale).round() as u32).clamp(1, 16384);
    let nh = ((ih as f64 * scale).round() as u32).clamp(1, 16384);
    let mut img = if nw != iw || nh != ih {
        img.resize_exact(nw, nh, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    if opts.sharpen {
        let rgba = img.to_rgba8();
        let sharp = sharpen_rgba(&rgba, 0.45);
        img = image::DynamicImage::ImageRgba8(sharp);
    }
    let fmt = opts
        .format
        .as_deref()
        .map(|s| s.to_ascii_lowercase())
        .or_else(|| {
            out.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
        })
        .unwrap_or_else(|| "png".into());
    write_image_file(&img, out, &fmt, opts.quality)
}

/// Local photo retouch: optional auto-levels then brightness/contrast/saturation/warmth/sharpen.
#[derive(Clone, Debug, Default)]
pub struct RetouchOptions {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub warmth: f32,
    pub sharpen: f32,
    pub auto: bool,
    pub format: Option<String>,
    pub quality: Option<u8>,
}

impl RetouchOptions {
    pub fn is_identity(&self) -> bool {
        !self.auto
            && self.brightness.abs() < 0.01
            && self.contrast.abs() < 0.01
            && self.saturation.abs() < 0.01
            && self.warmth.abs() < 0.01
            && self.sharpen < 0.01
    }
}

pub fn retouch_image(src: &Path, out: &Path, opts: &RetouchOptions) -> Result<(), String> {
    if !src.is_file() {
        return Err("Image introuvable.".into());
    }
    let img = image::open(src).map_err(|e| format!("Lecture image impossible : {e}"))?;
    let mut rgba = img.to_rgba8();
    let mut lo = [255u8; 3];
    let mut hi = [0u8; 3];
    if opts.auto {
        for p in rgba.pixels() {
            if p[3] == 0 {
                continue;
            }
            for c in 0..3 {
                lo[c] = lo[c].min(p[c]);
                hi[c] = hi[c].max(p[c]);
            }
        }
    }
    let brightness = opts.brightness.clamp(-100.0, 100.0) / 100.0 * 64.0;
    let contrast = opts.contrast.clamp(-100.0, 100.0) / 100.0;
    let saturation = opts.saturation.clamp(-100.0, 100.0) / 100.0;
    let warmth = opts.warmth.clamp(-100.0, 100.0) / 100.0 * 24.0;
    let contrast_factor = (1.0 + contrast).clamp(0.0, 2.0);
    for p in rgba.pixels_mut() {
        if p[3] == 0 {
            continue;
        }
        let mut rgb = [p[0] as f32, p[1] as f32, p[2] as f32];
        if opts.auto {
            for c in 0..3 {
                if hi[c] > lo[c].saturating_add(4) {
                    let range = (hi[c] - lo[c]) as f32;
                    let v = ((rgb[c] - lo[c] as f32) / range * 255.0).clamp(0.0, 255.0);
                    rgb[c] = v;
                }
            }
        }
        for v in &mut rgb {
            *v += brightness;
        }
        rgb[0] += warmth;
        rgb[2] -= warmth;
        if saturation.abs() > 0.001 {
            let luma = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
            let factor = 1.0 + saturation;
            for v in &mut rgb {
                *v = luma + (*v - luma) * factor;
            }
        }
        if contrast.abs() > 0.001 {
            for v in &mut rgb {
                *v = (*v - 128.0) * contrast_factor + 128.0;
            }
        }
        p[0] = rgb[0].round().clamp(0.0, 255.0) as u8;
        p[1] = rgb[1].round().clamp(0.0, 255.0) as u8;
        p[2] = rgb[2].round().clamp(0.0, 255.0) as u8;
    }
    let rgba = if opts.sharpen > 0.1 {
        let amount = (opts.sharpen.clamp(0.0, 100.0) / 100.0 * 1.2).clamp(0.0, 1.5);
        sharpen_rgba(&rgba, amount)
    } else {
        rgba
    };
    let fmt = opts
        .format
        .as_deref()
        .map(|s| s.to_ascii_lowercase())
        .or_else(|| {
            out.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
        })
        .unwrap_or_else(|| "png".into());
    write_image_file(
        &image::DynamicImage::ImageRgba8(rgba),
        out,
        &fmt,
        opts.quality,
    )
}

#[derive(Clone, Copy, Debug)]
pub struct SocialPreset {
    pub key: &'static str,
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
}

pub fn social_presets() -> Vec<SocialPreset> {
    vec![
        SocialPreset {
            key: "instagram_post",
            label: "Instagram Post 1:1",
            width: 1080,
            height: 1080,
        },
        SocialPreset {
            key: "instagram_story",
            label: "Instagram Story / Reels 9:16",
            width: 1080,
            height: 1920,
        },
        SocialPreset {
            key: "tiktok",
            label: "TikTok 9:16",
            width: 1080,
            height: 1920,
        },
        SocialPreset {
            key: "youtube_thumb",
            label: "YouTube Miniature 16:9",
            width: 1280,
            height: 720,
        },
        SocialPreset {
            key: "youtube_video",
            label: "YouTube Vidéo 16:9",
            width: 1920,
            height: 1080,
        },
        SocialPreset {
            key: "x_post",
            label: "X / Twitter 16:9",
            width: 1600,
            height: 900,
        },
        SocialPreset {
            key: "facebook_post",
            label: "Facebook Post 1.91:1",
            width: 1200,
            height: 630,
        },
        SocialPreset {
            key: "linkedin_post",
            label: "LinkedIn Post 1.91:1",
            width: 1200,
            height: 627,
        },
        SocialPreset {
            key: "pinterest_pin",
            label: "Pinterest 2:3",
            width: 1000,
            height: 1500,
        },
    ]
}

pub fn social_preset(key: &str) -> Option<SocialPreset> {
    social_presets().into_iter().find(|p| p.key == key)
}

/// Center-crops to the preset aspect ratio then resizes exactly to the platform dimensions.
pub fn apply_social_preset(
    src: &Path,
    out: &Path,
    key: &str,
    format: Option<&str>,
    quality: Option<u8>,
) -> Result<SocialPreset, String> {
    use image::GenericImageView;
    let preset =
        social_preset(key).ok_or_else(|| format!("Format réseau social inconnu : {key}"))?;
    if !src.is_file() {
        return Err("Image introuvable.".into());
    }
    let img = image::open(src).map_err(|e| format!("Lecture image impossible : {e}"))?;
    let (iw, ih) = img.dimensions();
    if iw == 0 || ih == 0 {
        return Err("Image vide.".into());
    }
    let target = preset.width as f64 / preset.height as f64;
    let source = iw as f64 / ih as f64;
    let (cw, ch) = if source > target {
        (((ih as f64 * target).round() as u32).max(1), ih)
    } else {
        (iw, ((iw as f64 / target).round() as u32).max(1))
    };
    let x = (iw - cw) / 2;
    let y = (ih - ch) / 2;
    let cropped = img.crop_imm(x, y, cw, ch);
    let resized = cropped.resize_exact(
        preset.width,
        preset.height,
        image::imageops::FilterType::Lanczos3,
    );
    let fmt = format
        .map(|s| s.to_ascii_lowercase())
        .or_else(|| {
            out.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
        })
        .unwrap_or_else(|| "jpeg".into());
    write_image_file(&resized, out, &fmt, quality.or(Some(92)))?;
    Ok(preset)
}

/// Composes a multi-segment timeline with ffmpeg: trims each clip, joins with transition(s) and
/// optionally muxes an audio track from the workspace. `cut` concatenates without transition.
#[derive(Clone, Debug)]
pub struct AudioTrack {
    pub path: std::path::PathBuf,
    pub volume: f64,
    pub fade_in_s: f64,
    pub fade_out_s: f64,
    /// When true, this track is compressed (ducked) under non-ducked voice tracks.
    pub duck: bool,
}

#[derive(Clone, Debug)]
pub struct VideoClip {
    pub path: std::path::PathBuf,
    pub start_s: f64,
    pub end_s: f64,
    pub speed: f64,
    pub reverse: bool,
    pub zoom_from: f64,
    pub zoom_to: f64,
    pub pan_x: f64,
    pub pan_y: f64,
}

impl VideoClip {
    pub fn plain(path: std::path::PathBuf, start_s: f64, end_s: f64) -> Self {
        VideoClip {
            path,
            start_s,
            end_s,
            speed: 1.0,
            reverse: false,
            zoom_from: 1.0,
            zoom_to: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }

    pub fn effective_duration(&self) -> f64 {
        ((self.end_s - self.start_s) / self.speed.clamp(0.25, 4.0)).max(0.1)
    }

    pub fn has_motion(&self) -> bool {
        (self.zoom_from - 1.0).abs() > 1e-3
            || (self.zoom_to - 1.0).abs() > 1e-3
            || self.pan_x.abs() > 1e-3
            || self.pan_y.abs() > 1e-3
    }
}

#[derive(Clone, Debug)]
pub struct TextOverlay {
    pub text: String,
    pub position: String,
    pub font_size: u32,
    pub start_s: f64,
    pub end_s: f64,
}

#[derive(Clone, Debug)]
pub struct OverlayImage {
    pub path: std::path::PathBuf,
    pub height: u32,
    pub position: String,
}

#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub crf: u32,
    /// "mp4" or "webm".
    pub format: String,
    pub audio_bitrate_kbps: u32,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions {
            width: 1280,
            height: 720,
            fps: 24,
            crf: 23,
            format: "mp4".into(),
            audio_bitrate_kbps: 160,
        }
    }
}

fn overlay_xy(position: &str, margin: i32) -> (String, String) {
    match position {
        "top-left" => (format!("{margin}"), format!("{margin}")),
        "top-right" => (format!("W-w-{margin}"), format!("{margin}")),
        "bottom-left" => (format!("{margin}"), format!("H-h-{margin}")),
        "center" => ("(W-w)/2".into(), "(H-h)/2".into()),
        "top" => ("(W-w)/2".into(), format!("{margin}")),
        "bottom" => ("(W-w)/2".into(), format!("H-h-{margin}")),
        _ => (format!("W-w-{margin}"), format!("H-h-{margin}")),
    }
}

fn drawtext_xy(position: &str, margin: i32) -> (String, String) {
    match position {
        "top-left" => (format!("{margin}"), format!("{margin}")),
        "top-right" => (format!("w-tw-{margin}"), format!("{margin}")),
        "bottom-left" => (format!("{margin}"), format!("h-th-{margin}")),
        "center" => ("(w-text_w)/2".into(), "(h-text_h)/2".into()),
        "top" => ("(w-text_w)/2".into(), format!("{margin}")),
        "bottom" => ("(w-text_w)/2".into(), format!("h-th-{margin}")),
        _ => (format!("w-tw-{margin}"), format!("h-th-{margin}")),
    }
}

fn escape_filter_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'")
}

pub async fn compose_timeline(
    clips: &[(std::path::PathBuf, f64, f64)],
    transition: &str,
    transition_s: f64,
    audios: &[std::path::PathBuf],
    output: &Path,
) -> Result<(), String> {
    let tracks: Vec<AudioTrack> = audios
        .iter()
        .map(|p| AudioTrack {
            path: p.clone(),
            volume: 1.0,
            fade_in_s: 0.0,
            fade_out_s: 0.0,
            duck: false,
        })
        .collect();
    compose_timeline_tracks(clips, transition, transition_s, &tracks, output).await
}

pub async fn compose_timeline_tracks(
    clips: &[(std::path::PathBuf, f64, f64)],
    transition: &str,
    transition_s: f64,
    audios: &[AudioTrack],
    output: &Path,
) -> Result<(), String> {
    let advanced: Vec<VideoClip> = clips
        .iter()
        .map(|(p, s, e)| VideoClip::plain(p.clone(), *s, *e))
        .collect();
    compose_timeline_advanced(
        &advanced,
        transition,
        transition_s,
        audios,
        &[],
        None,
        output,
        &ExportOptions::default(),
    )
    .await
}

/// Full non-destructive timeline renderer: per-clip speed, reverse, Ken Burns zoom/pan, text
/// overlays, logo watermark, audio tracks with optional ducking under voice tracks, and export
/// presets (resolution, fps, codec/format, quality).
#[allow(clippy::too_many_arguments)]
pub async fn compose_timeline_advanced(
    clips: &[VideoClip],
    transition: &str,
    transition_s: f64,
    audios: &[AudioTrack],
    overlays: &[TextOverlay],
    logo: Option<&OverlayImage>,
    output: &Path,
    export: &ExportOptions,
) -> Result<(), String> {
    if clips.is_empty() {
        return Err("Aucun segment dans la timeline.".into());
    }
    if clips.len() > 12 {
        return Err("Timeline limitée à 12 segments.".into());
    }
    for c in clips {
        if !c.path.is_file() {
            return Err(format!("Segment introuvable : {}", c.path.display()));
        }
        if !(c.end_s > c.start_s) {
            return Err("Chaque segment doit avoir une fin après son début.".into());
        }
        if !(0.25..=4.0).contains(&c.speed) {
            return Err("Vitesse de segment hors limites (0,25× à 4×).".into());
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
    let w = export.width.clamp(64, 4096);
    let h = export.height.clamp(64, 4096);
    let fps = export.fps.clamp(1, 60);
    let crf = export.crf.clamp(10, 51);
    let format = if export.format.eq_ignore_ascii_case("webm") {
        "webm"
    } else {
        "mp4"
    };
    let mut args: Vec<String> = Vec::new();
    let mut durations = Vec::new();
    for c in clips {
        let s = c.start_s.max(0.0);
        let raw_dur = (c.end_s - s).max(0.1);
        durations.push(c.effective_duration());
        args.extend([
            "-ss".into(),
            format!("{s:.3}"),
            "-t".into(),
            format!("{raw_dur:.3}"),
            "-i".into(),
            c.path.to_string_lossy().to_string(),
        ]);
    }
    let logo_index = if let Some(l) = logo {
        if !l.path.is_file() {
            return Err(format!("Logo introuvable : {}", l.path.display()));
        }
        let idx = clips.len();
        args.extend([
            "-loop".into(),
            "1".into(),
            "-i".into(),
            l.path.to_string_lossy().to_string(),
        ]);
        Some(idx)
    } else {
        None
    };
    if audios.len() > 8 {
        return Err("Maximum 8 pistes audio dans la timeline.".into());
    }
    let audio_base = clips.len() + usize::from(logo_index.is_some());
    let mut audio_indices = Vec::new();
    for (j, a) in audios.iter().enumerate() {
        if !a.path.is_file() {
            return Err(format!(
                "Piste audio {} introuvable dans le workspace.",
                j + 1
            ));
        }
        let idx = audio_base + j;
        args.extend(["-i".into(), a.path.to_string_lossy().to_string()]);
        audio_indices.push(idx);
    }

    let mut filter = String::new();
    for (i, c) in clips.iter().enumerate() {
        let mut chain = format!(
            "[{i}:v]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps},setpts=PTS-STARTPTS"
        );
        if c.reverse {
            chain.push_str(",reverse,setpts=PTS-STARTPTS");
        }
        if (c.speed - 1.0).abs() > 1e-3 {
            chain.push_str(&format!(",setpts=PTS/{:.5}", c.speed));
        }
        if c.has_motion() {
            let zf = c.zoom_from.clamp(1.0, 4.0);
            let zt = c.zoom_to.clamp(1.0, 4.0);
            let panx = c.pan_x.clamp(-1.0, 1.0);
            let pany = c.pan_y.clamp(-1.0, 1.0);
            let frames = (c.effective_duration() * fps as f64).round().max(1.0) as i64;
            chain.push_str(&format!(
                ",zoompan=z='{zf:.4}+({zt:.4}-{zf:.4})*on/{frames}':x='(iw-iw/zoom)*0.5*(1+({panx:.3}))':y='(ih-ih/zoom)*0.5*(1+({pany:.3}))':d=1:s={w}x{h}:fps={fps}"
            ));
        }
        chain.push_str(&format!("[v{i}];"));
        filter.push_str(&chain);
    }
    if clips.len() == 1 || transition == "cut" {
        if clips.len() == 1 {
            filter.push_str("[v0]null[vbase]");
        } else {
            let ins: String = (0..clips.len()).map(|i| format!("[v{i}]")).collect();
            filter.push_str(&format!("{ins}concat=n={}:v=1:a=0[vbase]", clips.len()));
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
        filter.push_str(&format!("[{cur}]null[vbase]"));
    }
    let mut vcur = "vbase".to_string();
    if let (Some(idx), Some(l)) = (logo_index, logo) {
        filter.push(';');
        let lh = l.height.clamp(16, 512);
        let (x, y) = overlay_xy(&l.position, 24);
        filter.push_str(&format!(
            "[{idx}:v]scale=-1:{lh}[logo];[{vcur}][logo]overlay={x}:{y}:shortest=1[vlogo]"
        ));
        vcur = "vlogo".to_string();
    }
    let mut temp_files: Vec<std::path::PathBuf> = Vec::new();
    let tmp_dir =
        std::env::temp_dir().join(format!("wroom-timeline-{}", uuid::Uuid::new_v4().simple()));
    for (i, ov) in overlays.iter().take(8).enumerate() {
        let text = ov.text.trim();
        if text.is_empty() {
            continue;
        }
        let _ = std::fs::create_dir_all(&tmp_dir);
        let file = tmp_dir.join(format!("overlay-{i}.txt"));
        if std::fs::write(&file, text).is_err() {
            continue;
        }
        temp_files.push(file.clone());
        let size = ov.font_size.clamp(10, 160);
        let margin = 32;
        let (x, y) = drawtext_xy(&ov.position, margin);
        let start = ov.start_s.max(0.0);
        let end = if ov.end_s > start {
            ov.end_s
        } else {
            1_000_000.0
        };
        filter.push(';');
        filter.push_str(&format!(
            "[{vcur}]drawtext=textfile='{}':font='DejaVu Sans':fontcolor=white:fontsize={size}:x={x}:y={y}:box=1:boxcolor=black@0.5:boxborderw=10:enable='between(t,{start:.3},{end:.3})'[vtxt{i}]",
            escape_filter_path(&file)
        ));
        vcur = format!("vtxt{i}");
    }
    let has_audio = !audio_indices.is_empty();
    if has_audio {
        filter.push(';');
        let total_duration: f64 = match transition {
            "cut" => durations.iter().sum(),
            _ if durations.len() > 1 => {
                (durations.iter().sum::<f64>() - t * (durations.len() - 1) as f64).max(0.1)
            }
            _ => durations.iter().sum(),
        };
        let mut voice_labels: Vec<String> = Vec::new();
        let mut music_labels: Vec<String> = Vec::new();
        let mut pre_labels: Vec<String> = Vec::new();
        for (j, idx) in audio_indices.iter().enumerate() {
            let track = &audios[j];
            let mut af = format!("[{idx}:a]aresample=async=1,asetpts=PTS-STARTPTS");
            if (track.volume - 1.0).abs() > 1e-3 {
                af.push_str(&format!(",volume={:.3}", track.volume.clamp(0.0, 2.0)));
            }
            if track.fade_in_s > 0.0 {
                af.push_str(&format!(
                    ",afade=t=in:st=0:d={:.3}",
                    track.fade_in_s.min(total_duration)
                ));
            }
            if track.fade_out_s > 0.0 {
                let d = track.fade_out_s.min(total_duration);
                let st = (total_duration - d).max(0.0);
                af.push_str(&format!(",afade=t=out:st={st:.3}:d={d:.3}"));
            }
            let label = format!("apre{j}");
            af.push_str(&format!("[{label}]"));
            filter.push_str(&af);
            filter.push(';');
            pre_labels.push(label.clone());
            if track.duck {
                music_labels.push(label);
            } else {
                voice_labels.push(label);
            }
        }
        let mix_labels = |labels: &[String], out: &str, filter: &mut String| {
            if labels.len() == 1 {
                filter.push_str(&format!("[{}]anull[{out}]", labels[0]));
            } else {
                let ins: String = labels.iter().map(|l| format!("[{l}]")).collect();
                filter.push_str(&format!(
                    "{ins}amix=inputs={}:duration=longest:normalize=0[{out}]",
                    labels.len()
                ));
            }
        };
        if !music_labels.is_empty() && !voice_labels.is_empty() {
            mix_labels(&voice_labels, "voice_mix", &mut filter);
            filter.push(';');
            filter.push_str("[voice_mix]asplit=2[voice_main][voice_sc]");
            filter.push(';');
            mix_labels(&music_labels, "music_mix", &mut filter);
            filter.push(';');
            filter.push_str("[music_mix][voice_sc]sidechaincompress=threshold=0.03:ratio=10:attack=20:release=500[music_duck]");
            filter.push(';');
            filter.push_str(
                "[music_duck][voice_main]amix=inputs=2:duration=longest:normalize=0[aout]",
            );
        } else {
            mix_labels(&pre_labels, "aout", &mut filter);
        }
    }
    args.extend([
        "-filter_complex".into(),
        filter,
        "-map".into(),
        format!("[{vcur}]"),
    ]);
    if has_audio {
        args.extend([
            "-map".into(),
            "[aout]".into(),
            "-c:a".into(),
            if format == "webm" { "libopus" } else { "aac" }.into(),
            "-b:a".into(),
            format!("{}k", export.audio_bitrate_kbps.clamp(32, 512)),
            "-shortest".into(),
        ]);
    } else {
        args.push("-an".into());
    }
    if format == "webm" {
        args.extend([
            "-c:v".into(),
            "libvpx-vp9".into(),
            "-b:v".into(),
            "0".into(),
            "-crf".into(),
            crf.to_string(),
            "-deadline".into(),
            "good".into(),
            "-cpu-used".into(),
            "4".into(),
            "-row-mt".into(),
            "1".into(),
        ]);
    } else {
        args.extend([
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "veryfast".into(),
            "-crf".into(),
            crf.to_string(),
            "-movflags".into(),
            "+faststart".into(),
        ]);
    }
    args.push(output.to_string_lossy().to_string());
    let res = run_ff(&args, 600).await;
    let _ = std::fs::remove_dir_all(&tmp_dir);
    res
}

/// Re-encodes a video with an export preset while keeping its original audio track.
pub async fn export_video(
    input: &Path,
    output: &Path,
    export: &ExportOptions,
) -> Result<(), String> {
    if !input.is_file() {
        return Err("Vidéo source introuvable.".into());
    }
    if let Some(parent) = output.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let w = export.width.clamp(64, 4096);
    let h = export.height.clamp(64, 4096);
    let fps = export.fps.clamp(1, 60);
    let crf = export.crf.clamp(10, 51);
    let format = if export.format.eq_ignore_ascii_case("webm") {
        "webm"
    } else {
        "mp4"
    };
    let vf = format!("scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps}");
    let mut args: Vec<String> = vec![
        "-y".into(),
        "-loglevel".into(),
        "error".into(),
        "-i".into(),
        input.to_string_lossy().to_string(),
        "-vf".into(),
        vf,
    ];
    if format == "webm" {
        args.extend([
            "-c:v".into(),
            "libvpx-vp9".into(),
            "-b:v".into(),
            "0".into(),
            "-crf".into(),
            crf.to_string(),
            "-deadline".into(),
            "good".into(),
            "-cpu-used".into(),
            "4".into(),
            "-row-mt".into(),
            "1".into(),
            "-c:a".into(),
            "libopus".into(),
            "-b:a".into(),
            format!("{}k", export.audio_bitrate_kbps.clamp(32, 512)),
        ]);
    } else {
        args.extend([
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "veryfast".into(),
            "-crf".into(),
            crf.to_string(),
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            format!("{}k", export.audio_bitrate_kbps.clamp(32, 512)),
            "-movflags".into(),
            "+faststart".into(),
        ]);
    }
    args.push(output.to_string_lossy().to_string());
    run_ff(&args, 600).await?;
    if !output.is_file() {
        return Err("Export vidéo : fichier de sortie absent.".into());
    }
    Ok(())
}

/// Extracts the audio track of a video into a local file (m4a/aac, wav or mp3).
pub async fn extract_audio(video: &Path, out: &Path, format: &str) -> Result<(), String> {
    if !video.is_file() {
        return Err("Vidéo introuvable.".into());
    }
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let fmt = format.to_ascii_lowercase();
    let codec_args: Vec<&str> = match fmt.as_str() {
        "wav" => vec!["-vn", "-c:a", "pcm_s16le"],
        "mp3" => vec!["-vn", "-c:a", "libmp3lame", "-q:a", "2"],
        _ => vec!["-vn", "-c:a", "aac", "-b:a", "192k"],
    };
    let mut args: Vec<String> = vec![
        "-y".into(),
        "-loglevel".into(),
        "error".into(),
        "-i".into(),
        video.to_string_lossy().to_string(),
    ];
    args.extend(codec_args.into_iter().map(String::from));
    args.push(out.to_string_lossy().to_string());
    run_ff(&args, 120).await?;
    if !out.is_file() {
        return Err("Extraction audio : fichier de sortie absent.".into());
    }
    Ok(())
}

/// Replaces the audio track of a video with another audio file, optionally applying volume/fades.
pub async fn replace_video_audio(
    video: &Path,
    audio: &Path,
    out: &Path,
    volume: f64,
    fade_in_s: f64,
    fade_out_s: f64,
) -> Result<(), String> {
    if !video.is_file() {
        return Err("Vidéo introuvable.".into());
    }
    if !audio.is_file() {
        return Err("Piste audio introuvable dans le workspace.".into());
    }
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let dur_s = probe_duration_ms(video)
        .map(|ms| ms as f64 / 1000.0)
        .unwrap_or(0.0);
    let mut af = String::new();
    if (volume - 1.0).abs() > 1e-3 {
        af.push_str(&format!("volume={:.3}", volume.clamp(0.0, 2.0)));
    }
    if fade_in_s > 0.0 {
        if !af.is_empty() {
            af.push(',');
        }
        af.push_str(&format!("afade=t=in:st=0:d={:.3}", fade_in_s));
    }
    if fade_out_s > 0.0 && dur_s > 0.0 {
        if !af.is_empty() {
            af.push(',');
        }
        let d = fade_out_s.min(dur_s);
        af.push_str(&format!(
            "afade=t=out:st={:.3}:d={d:.3}",
            (dur_s - d).max(0.0)
        ));
    }
    let mut args: Vec<String> = vec![
        "-y".into(),
        "-loglevel".into(),
        "error".into(),
        "-i".into(),
        video.to_string_lossy().to_string(),
        "-i".into(),
        audio.to_string_lossy().to_string(),
        "-map".into(),
        "0:v:0".into(),
        "-map".into(),
        "1:a:0".into(),
    ];
    if !af.is_empty() {
        args.extend(["-filter:a".into(), af]);
    }
    args.extend([
        "-c:v".into(),
        "copy".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "192k".into(),
        "-shortest".into(),
        out.to_string_lossy().to_string(),
    ]);
    run_ff(&args, 240).await?;
    if !out.is_file() {
        return Err("Remplacement audio : fichier de sortie absent.".into());
    }
    Ok(())
}

/// Generates a resized WebP thumbnail (max edge `max_px`) and caches it at `dest`. Returns the
/// encoded bytes when the thumbnail was produced (or already existed on disk).
pub fn ensure_image_thumb(src: &Path, dest: &Path, max_px: u32) -> Option<Vec<u8>> {
    if let Ok(bytes) = std::fs::read(dest) {
        if !bytes.is_empty() {
            return Some(bytes);
        }
    }
    if !src.is_file() {
        return None;
    }
    let img = image::open(src).ok()?;
    let (w, h) = (img.width(), img.height());
    let max_px = max_px.clamp(64, 2048);
    let thumb = if w > max_px || h > max_px {
        img.thumbnail(max_px, max_px)
    } else {
        img
    };
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut out = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut out);
    if thumb
        .write_to(&mut cursor, image::ImageFormat::WebP)
        .is_err()
    {
        return None;
    }
    let _ = std::fs::write(dest, &out);
    Some(out)
}

/// Burns an SRT subtitle file into a video (libx264 re-encode, original audio kept).
pub async fn burn_subtitles(video: &Path, srt: &Path, out: &Path) -> Result<(), String> {
    burn_subtitles_styled(video, srt, out, 20, "bottom").await
}

/// Burns subtitles with a configurable font size and vertical alignment (bottom/center/top).
pub async fn burn_subtitles_styled(
    video: &Path,
    srt: &Path,
    out: &Path,
    font_size: u32,
    position: &str,
) -> Result<(), String> {
    if !video.is_file() {
        return Err("Vidéo introuvable.".into());
    }
    if !srt.is_file() {
        return Err("Fichier de sous-titres introuvable.".into());
    }
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let escaped = srt
        .to_string_lossy()
        .replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'");
    let alignment = match position {
        "top" => 8,
        "center" | "middle" => 5,
        _ => 2,
    };
    let size = font_size.clamp(10, 96);
    let vf = format!(
        "subtitles='{escaped}':force_style='FontName=DejaVu Sans,FontSize={size},Outline=1,Shadow=0,Alignment={alignment}'"
    );
    let args: Vec<String> = vec![
        "-y".into(),
        "-loglevel".into(),
        "error".into(),
        "-i".into(),
        video.to_string_lossy().to_string(),
        "-vf".into(),
        vf,
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        "22".into(),
        "-c:a".into(),
        "copy".into(),
        out.to_string_lossy().to_string(),
    ];
    run_ff(&args, 360).await?;
    if !out.is_file() {
        return Err("Incrustation des sous-titres : fichier de sortie absent.".into());
    }
    Ok(())
}

/// Writes a sidecar `.srt` file next to the video (returns the path).
pub fn write_srt_sidecar(
    video: &Path,
    srt: &str,
    language: &str,
) -> Result<std::path::PathBuf, String> {
    let lang: String = language
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(12)
        .collect();
    let stem = video
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let path = if lang.is_empty() || lang == "auto" {
        video.with_file_name(format!("{stem}.srt"))
    } else {
        video.with_file_name(format!("{stem}.{lang}.srt"))
    };
    std::fs::write(&path, srt).map_err(|e| format!("Écriture SRT : {e}"))?;
    Ok(path)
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
        let audios = if audio_ok {
            vec![audio.clone()]
        } else {
            Vec::new()
        };
        compose_timeline(&clips, "fade", 0.2, &audios, &out)
            .await
            .unwrap();
        assert!(out.is_file());
        assert!(std::fs::metadata(&out)
            .map(|m| m.len() > 1000)
            .unwrap_or(false));
        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn llm_storyboard_json_is_parsed_with_fallback() {
        let raw = r#"```json
{"scenes":[{"title":"Ouverture","shot":"plan large","prompt":"Un astronaute sur la glace","durationS":6,"transition":"fondu"},{"title":"Final","shot":"gros plan","prompt":"Regard vers l'horizon","durationS":4}]}
```"#;
        let plan = parse_llm_storyboard(raw, "Un astronaute", "video", 3);
        assert_eq!(plan["modelUsed"], true);
        assert_eq!(plan["scenes"].as_array().unwrap().len(), 2);
        assert_eq!(plan["scenes"][0]["title"], "Ouverture");
        assert_eq!(plan["scenes"][0]["durationS"], 6);
        let bad = parse_llm_storyboard("pas du json", "Un astronaute", "video", 3);
        assert_eq!(bad["modelUsed"], false);
        assert_eq!(bad["fallback"], true);
        assert_eq!(bad["scenes"].as_array().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn waveform_peaks_when_ffmpeg_available() {
        if !crate::sandbox::binary_available("ffmpeg") {
            return;
        }
        let base = std::env::temp_dir().join(format!(
            "wroom-wave-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        let wav = base.join("tone.wav");
        let ok = tokio::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=0.5",
                "-c:a",
                "pcm_s16le",
            ])
            .arg(&wav)
            .status()
            .await
            .map(|s| s.success())
            .unwrap_or(false);
        if ok && wav.is_file() {
            let peaks = audio_waveform(&wav, 32).await.unwrap();
            assert_eq!(peaks.len(), 32);
            assert!(peaks.iter().any(|p| *p > 0.5), "peaks={peaks:?}");
            assert!(peaks.iter().all(|p| (0.0..=1.0).contains(p)));
        }
        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn image_edit_crop_rotate_flip_resize_and_convert() {
        let base = std::env::temp_dir().join(format!(
            "wroom-img-edit-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        let src = base.join("src.png");
        let img =
            image::RgbaImage::from_fn(100, 60, |x, y| image::Rgba([x as u8, y as u8, 128, 255]));
        img.save(&src).unwrap();
        let out = base.join("edit.webp");
        transform_image(
            &src,
            &out,
            &ImageEdit {
                rotate: 90,
                flip_h: true,
                crop: Some((0, 0, 30, 40)),
                width: Some(15),
                height: Some(20),
                format: Some("webp".into()),
                quality: None,
                flip_v: false,
            },
        )
        .unwrap();
        let (w, h) = image::image_dimensions(&out).unwrap();
        assert_eq!((w, h), (15, 20));
        let out_jpg = base.join("edit.jpg");
        transform_image(
            &src,
            &out_jpg,
            &ImageEdit {
                width: Some(50),
                height: Some(50),
                format: Some("jpeg".into()),
                quality: Some(80),
                ..Default::default()
            },
        )
        .unwrap();
        let (jw, jh) = image::image_dimensions(&out_jpg).unwrap();
        assert_eq!((jw, jh), (50, 30));
        let bad = transform_image(
            &src,
            &base.join("bad.png"),
            &ImageEdit {
                crop: Some((90, 0, 20, 20)),
                ..Default::default()
            },
        );
        assert!(bad.is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn srt_sidecar_names_auto_and_language_paths() {
        let base = std::env::temp_dir().join(format!("wroom-srt-{}", uuid_like()));
        std::fs::create_dir_all(&base).unwrap();
        let video = base.join("clip.mp4");
        std::fs::write(&video, b"x").unwrap();
        let auto = write_srt_sidecar(
            &video,
            "1\n00:00:00,000 --> 00:00:01,000\nBonjour\n",
            "auto",
        )
        .unwrap();
        assert_eq!(auto.file_name().unwrap(), "clip.srt");
        let fr =
            write_srt_sidecar(&video, "1\n00:00:00,000 --> 00:00:01,000\nBonjour\n", "fr").unwrap();
        assert_eq!(fr.file_name().unwrap(), "clip.fr.srt");
        let _ = std::fs::remove_dir_all(&base);
    }

    fn uuid_like() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    }
    #[test]
    fn image_thumbnail_is_resized_and_cached_as_webp() {
        let base = std::env::temp_dir().join(format!("wroom-thumb-{}", uuid_like()));
        std::fs::create_dir_all(&base).unwrap();
        let src = base.join("big.png");
        let img =
            image::RgbaImage::from_fn(1200, 600, |x, y| image::Rgba([x as u8, y as u8, 120, 255]));
        img.save(&src).unwrap();
        let dest = base.join("thumb.webp");
        let bytes = ensure_image_thumb(&src, &dest, 400).expect("miniature");
        assert!(!bytes.is_empty());
        assert!(dest.is_file());
        let (w, h) = image::image_dimensions(&dest).unwrap();
        assert!(w <= 400 && h <= 400);
        assert_eq!((w, h), (400, 200));
        let cached = ensure_image_thumb(&src, &dest, 400).unwrap();
        assert_eq!(cached, bytes);
        let _ = std::fs::remove_dir_all(&base);
    }
    #[tokio::test]
    async fn advanced_timeline_effects_overlays_and_ducking_render() {
        if !crate::sandbox::binary_available("ffmpeg") {
            return;
        }
        let base = std::env::temp_dir().join(format!(
            "wroom-adv-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        let video = base.join("v.mp4");
        let st = tokio::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=160x90:d=2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&video)
            .status()
            .await;
        if !matches!(st, Ok(s) if s.success()) || !video.is_file() {
            let _ = std::fs::remove_dir_all(&base);
            return;
        }
        let voice = base.join("voice.wav");
        let music = base.join("music.wav");
        for (path, freq) in [(&voice, "440"), (&music, "220")] {
            let ok = tokio::process::Command::new("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("sine=frequency={freq}:duration=1.5"),
                    "-c:a",
                    "pcm_s16le",
                ])
                .arg(path)
                .status()
                .await
                .map(|s| s.success())
                .unwrap_or(false);
            assert!(ok);
        }
        let logo = base.join("logo.png");
        let img = image::RgbaImage::from_fn(40, 40, |_, _| image::Rgba([255, 255, 255, 255]));
        img.save(&logo).unwrap();
        let mut clip = VideoClip::plain(video, 0.0, 2.0);
        clip.speed = 2.0;
        clip.zoom_from = 1.0;
        clip.zoom_to = 1.3;
        clip.pan_x = 0.25;
        let out = base.join("out.mp4");
        let export = ExportOptions {
            width: 360,
            height: 640,
            fps: 24,
            crf: 28,
            format: "mp4".into(),
            audio_bitrate_kbps: 96,
        };
        compose_timeline_advanced(
            &[clip],
            "fade",
            0.5,
            &[
                AudioTrack {
                    path: voice,
                    volume: 1.0,
                    fade_in_s: 0.0,
                    fade_out_s: 0.0,
                    duck: false,
                },
                AudioTrack {
                    path: music,
                    volume: 0.4,
                    fade_in_s: 0.1,
                    fade_out_s: 0.2,
                    duck: true,
                },
            ],
            &[TextOverlay {
                text: "Titre test".into(),
                position: "top".into(),
                font_size: 28,
                start_s: 0.0,
                end_s: 0.0,
            }],
            Some(&OverlayImage {
                path: logo,
                height: 32,
                position: "bottom-right".into(),
            }),
            &out,
            &export,
        )
        .await
        .expect("rendu avancé");
        assert!(out.is_file());
        let dims = image::image_dimensions(&out);
        assert!(dims.is_err()); // video, not image
                                // Reverse + webm export path on a tiny clip.
        let mut rev = VideoClip::plain(base.join("v.mp4"), 0.0, 1.0);
        rev.reverse = true;
        let webm = base.join("out.webm");
        let export_webm = ExportOptions {
            width: 160,
            height: 90,
            fps: 12,
            crf: 40,
            format: "webm".into(),
            audio_bitrate_kbps: 64,
        };
        compose_timeline_advanced(&[rev], "cut", 0.5, &[], &[], None, &webm, &export_webm)
            .await
            .expect("rendu webm inversé");
        assert!(webm.is_file());
        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn upscale_retouch_and_social_presets_transform_images() {
        let base = std::env::temp_dir().join(format!(
            "wroom-mediapro-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        let src = base.join("src.png");
        let img = image::RgbaImage::from_fn(40, 30, |x, y| {
            image::Rgba([(x * 4) as u8, (y * 6) as u8, 100, 255])
        });
        img.save(&src).unwrap();

        let up = base.join("up.png");
        upscale_image(
            &src,
            &up,
            &UpscaleOptions {
                factor: 2.0,
                max_dimension: Some(4096),
                sharpen: true,
                format: Some("png".into()),
                quality: None,
            },
        )
        .unwrap();
        assert_eq!(image::image_dimensions(&up).unwrap(), (80, 60));

        let retouched = base.join("retouch.jpg");
        retouch_image(
            &src,
            &retouched,
            &RetouchOptions {
                brightness: 25.0,
                contrast: 10.0,
                saturation: 15.0,
                warmth: 12.0,
                sharpen: 30.0,
                auto: true,
                format: Some("jpeg".into()),
                quality: Some(88),
            },
        )
        .unwrap();
        assert_eq!(image::image_dimensions(&retouched).unwrap(), (40, 30));
        let orig = image::open(&src).unwrap().to_rgba8();
        let after = image::open(&retouched).unwrap().to_rgba8();
        assert_ne!(orig.get_pixel(10, 10), after.get_pixel(10, 10));

        assert!(RetouchOptions::default().is_identity());
        assert!(social_preset("instagram_post").is_some());
        assert!(social_preset("inconnu").is_none());
        let story = base.join("story.jpg");
        let preset =
            apply_social_preset(&src, &story, "instagram_story", Some("jpeg"), None).unwrap();
        assert_eq!((preset.width, preset.height), (1080, 1920));
        assert_eq!(image::image_dimensions(&story).unwrap(), (1080, 1920));
        let invalid = apply_social_preset(&src, &base.join("bad.jpg"), "nope", None, None);
        assert!(invalid.is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
