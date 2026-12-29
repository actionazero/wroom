//! Local voice: speech-to-text via whisper.cpp and text-to-speech via espeak-ng or piper.
use crate::sandbox::{binary_available, truncate_chars};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

pub fn whisper_binary() -> Option<&'static str> {
    for b in ["whisper-cli", "whisper-cpp", "whisper"] {
        if binary_available(b) {
            return Some(b);
        }
    }
    None
}

pub fn tts_binary() -> Option<&'static str> {
    for b in ["espeak-ng", "espeak", "piper"] {
        if binary_available(b) {
            return Some(b);
        }
    }
    None
}

pub fn recorder_binary() -> Option<&'static str> {
    for b in ["pw-record", "parecord", "arecord"] {
        if binary_available(b) {
            return Some(b);
        }
    }
    None
}

pub fn default_model_path(data_dir: &Path) -> PathBuf {
    data_dir
        .join("models")
        .join("whisper")
        .join("ggml-base.bin")
}

pub fn resolve_model(data_dir: &Path, configured: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = configured.filter(|s| !s.trim().is_empty()) {
        let path = PathBuf::from(p.trim());
        if path.is_file() {
            return Some(path);
        }
    }
    let def = default_model_path(data_dir);
    if def.is_file() {
        return Some(def);
    }
    for name in [
        "ggml-base.bin",
        "ggml-small.bin",
        "ggml-tiny.bin",
        "ggml-base.en.bin",
        "ggml-tiny.en.bin",
    ] {
        let p = data_dir.join("models").join("whisper").join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn status(data_dir: &Path, configured_model: Option<&str>) -> Value {
    let model = resolve_model(data_dir, configured_model);
    json!({
        "whisperBinary": whisper_binary(),
        "ttsBinary": tts_binary(),
        "recorderBinary": recorder_binary(),
        "modelPath": model.as_ref().map(|p| p.to_string_lossy().to_string()),
        "defaultModelPath": default_model_path(data_dir).to_string_lossy().to_string(),
        "canTranscribe": whisper_binary().is_some() && model.is_some(),
        "canRecord": recorder_binary().is_some(),
        "canSpeak": tts_binary().is_some(),
    })
}

async fn run_with_timeout(
    mut cmd: Command,
    timeout_s: u64,
) -> Result<std::process::Output, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = cmd
        .spawn()
        .map_err(|e| format!("Lancement impossible : {e}"))?;
    match tokio::time::timeout(Duration::from_secs(timeout_s), child.wait_with_output()).await {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) => Err(format!("Exécution impossible : {e}")),
        Err(_) => Err(format!(
            "Commande interrompue après {timeout_s} s (timeout)."
        )),
    }
}

pub async fn speak(text: &str, lang: &str, piper_model: Option<&str>) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Texte vide.".into());
    }
    let lang = if lang == "en" { "en" } else { "fr" };
    let piper = piper_model
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .filter(|p| Path::new(p).is_file());
    if let Some(model) = piper {
        if binary_available("piper") {
            let wav = std::env::temp_dir()
                .join(format!("wroom-tts-{}.wav", uuid::Uuid::new_v4().simple()));
            let mut cmd = Command::new("piper");
            cmd.args(["--model", model, "--output_file"]).arg(&wav);
            let mut child = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .map_err(|e| e.to_string())?;
            if let Some(mut stdin) = child.stdin.take() {
                use tokio::io::AsyncWriteExt;
                let _ = stdin.write_all(text.as_bytes()).await;
            }
            let out = tokio::time::timeout(Duration::from_secs(60), child.wait_with_output())
                .await
                .map_err(|_| "Synthèse Piper trop longue.".to_string())?
                .map_err(|e| e.to_string())?;
            if !out.status.success() {
                return Err(format!(
                    "Piper a échoué : {}",
                    truncate_chars(&String::from_utf8_lossy(&out.stderr), 300)
                ));
            }
            // Play with pw-play / paplay / aplay if available.
            for player in ["pw-play", "paplay", "aplay"] {
                if binary_available(player) {
                    let mut p = Command::new(player);
                    p.arg(&wav);
                    let _ = run_with_timeout(p, 60).await;
                    let _ = std::fs::remove_file(&wav);
                    return Ok("Lecture audio lancée (Piper).".into());
                }
            }
            return Ok(format!("Audio généré : {}", wav.to_string_lossy()));
        }
    }
    let bin = tts_binary().ok_or_else(|| {
        "Aucun moteur vocal trouvé : installez espeak-ng (pacman -S espeak-ng) ou piper."
            .to_string()
    })?;
    if !binary_available("espeak-ng") && !binary_available("espeak") {
        return Err("Configurez un modèle Piper (Réglages voix) ou installez espeak-ng.".into());
    }
    let mut cmd = Command::new(bin);
    cmd.args(["-v", lang, "-s", "165", text]);
    let out = run_with_timeout(cmd, 60).await?;
    if !out.status.success() {
        return Err(format!(
            "{bin} a échoué : {}",
            truncate_chars(&String::from_utf8_lossy(&out.stderr), 300)
        ));
    }
    Ok("Texte lu à voix haute.".into())
}

pub async fn transcribe_file(
    file: &Path,
    data_dir: &Path,
    configured_model: Option<&str>,
) -> Result<String, String> {
    let bin = whisper_binary().ok_or_else(|| "whisper-cli introuvable : installez whisper-cpp (pacman -S whisper-cpp) et un modèle ggml.".to_string())?;
    let model = resolve_model(data_dir, configured_model).ok_or_else(|| {
        format!(
            "Modèle Whisper introuvable. Téléchargez par exemple ggml-base.bin dans {} ou renseignez son chemin dans Réglages voix.",
            default_model_path(data_dir).to_string_lossy()
        )
    })?;
    if !file.is_file() {
        return Err(format!("Fichier audio introuvable : {}", file.display()));
    }
    let mut cmd = Command::new(bin);
    cmd.args(["-m"])
        .arg(&model)
        .arg("-f")
        .arg(file)
        .args(["-nt", "-l", "auto"]);
    let out = run_with_timeout(cmd, 180).await?;
    if !out.status.success() {
        return Err(format!(
            "{bin} a échoué : {}",
            truncate_chars(&String::from_utf8_lossy(&out.stderr), 500)
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let cleaned: Vec<&str> = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    if cleaned.is_empty() {
        return Err("Aucune parole détectée.".into());
    }
    Ok(cleaned.join(" "))
}

pub async fn record_and_transcribe(
    seconds: u32,
    data_dir: &Path,
    configured_model: Option<&str>,
) -> Result<String, String> {
    let recorder = recorder_binary().ok_or_else(|| {
        "Aucun enregistreur audio (pw-record, parecord ou arecord) trouvé.".to_string()
    })?;
    let secs = seconds.clamp(1, 60);
    std::fs::create_dir_all(data_dir.join("voice")).map_err(|e| e.to_string())?;
    let wav = data_dir
        .join("voice")
        .join(format!("rec-{}.wav", uuid::Uuid::new_v4().simple()));
    let mut cmd = Command::new(recorder);
    match recorder {
        "pw-record" => {
            cmd.args(["--format", "s16", "--rate", "16000", "--channels", "1"])
                .arg(&wav);
        }
        "parecord" => {
            cmd.args(["--format=s16le", "--rate=16000", "--channels=1"])
                .arg(&wav);
        }
        _ => {
            cmd.args(["-f", "S16_LE", "-r", "16000", "-c", "1"])
                .arg(&wav);
        }
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Démarrage de l'enregistrement impossible : {e}"))?;
    tokio::time::sleep(Duration::from_secs(secs as u64)).await;
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
    if !wav.exists()
        || std::fs::metadata(&wav)
            .map(|m| m.len() < 200)
            .unwrap_or(true)
    {
        return Err("Enregistrement vide ou impossible (vérifiez le micro et PipeWire).".into());
    }
    let res = transcribe_file(&wav, data_dir, configured_model).await;
    let _ = std::fs::remove_file(&wav);
    res
}
