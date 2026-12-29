//! Local voice: speech-to-text via whisper.cpp and text-to-speech via espeak-ng or piper.
use crate::sandbox::{binary_available, truncate_chars};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::process::Command;

static SPEAK_PID: AtomicI32 = AtomicI32::new(0);

struct ActiveRecording {
    child: tokio::process::Child,
    wav: PathBuf,
    data_dir: PathBuf,
    model: Option<String>,
}

fn active_recording() -> &'static tokio::sync::Mutex<Option<ActiveRecording>> {
    static REC: OnceLock<tokio::sync::Mutex<Option<ActiveRecording>>> = OnceLock::new();
    REC.get_or_init(|| tokio::sync::Mutex::new(None))
}

async fn stop_recorder(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        unsafe {
            libc::kill(pid as i32, libc::SIGINT);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = child.start_kill();
    }
    let stopped = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
    if stopped.is_err() {
        let _ = child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
    }
}

async fn spawn_recorder(data_dir: &Path) -> Result<(tokio::process::Child, PathBuf), String> {
    let recorder = recorder_binary().ok_or_else(|| {
        "Aucun enregistreur audio (pw-record, parecord ou arecord) trouvé.".to_string()
    })?;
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
    let child = cmd
        .spawn()
        .map_err(|e| format!("Démarrage de l'enregistrement impossible : {e}"))?;
    Ok((child, wav))
}

/// Starts a manual dictation recording that runs until `record_stop` or `record_cancel`.
pub async fn record_start(data_dir: &Path, model: Option<&str>) -> Result<Value, String> {
    let mut guard = active_recording().lock().await;
    if guard.is_some() {
        return Err("Un enregistrement est déjà en cours.".into());
    }
    let (child, wav) = spawn_recorder(data_dir).await?;
    *guard = Some(ActiveRecording {
        child,
        wav,
        data_dir: data_dir.to_path_buf(),
        model: model.map(|s| s.to_string()),
    });
    Ok(json!({"recording": true}))
}

/// Stops the manual dictation and transcribes the recorded audio.
pub async fn record_stop() -> Result<String, String> {
    let active = active_recording().lock().await.take();
    let Some(mut rec) = active else {
        return Err("Aucun enregistrement en cours.".into());
    };
    stop_recorder(&mut rec.child).await;
    if !rec.wav.exists()
        || std::fs::metadata(&rec.wav)
            .map(|m| m.len() < 200)
            .unwrap_or(true)
    {
        let _ = std::fs::remove_file(&rec.wav);
        return Err("Enregistrement vide ou impossible (vérifiez le micro et PipeWire).".into());
    }
    let res = transcribe_file(&rec.wav, &rec.data_dir, rec.model.as_deref()).await;
    let _ = std::fs::remove_file(&rec.wav);
    res
}

/// Cancels an ongoing dictation without transcribing (component unmounted, app exit…).
pub async fn record_cancel() -> Result<(), String> {
    let active = active_recording().lock().await.take();
    if let Some(mut rec) = active {
        stop_recorder(&mut rec.child).await;
        let _ = std::fs::remove_file(&rec.wav);
    }
    Ok(())
}

/// Synchronous cleanup called on application exit.
pub fn stop_now() {
    if let Ok(mut guard) = active_recording().try_lock() {
        if let Some(mut rec) = guard.take() {
            #[cfg(unix)]
            if let Some(pid) = rec.child.id() {
                unsafe {
                    libc::kill(pid as i32, libc::SIGTERM);
                }
            }
            let _ = rec.child.start_kill();
            let _ = std::fs::remove_file(&rec.wav);
        }
    }
}

/// Stops the current TTS playback immediately (barge-in / interrupt).
pub fn stop_speaking() {
    let pid = SPEAK_PID.swap(0, Ordering::SeqCst);
    if pid > 0 {
        #[cfg(unix)]
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
    }
}

async fn run_player(mut cmd: Command, timeout_s: u64) -> Result<std::process::Output, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = cmd
        .spawn()
        .map_err(|e| format!("Lancement audio impossible : {e}"))?;
    let pid = child.id().unwrap_or(0) as i32;
    SPEAK_PID.store(pid, Ordering::SeqCst);
    let res = tokio::time::timeout(Duration::from_secs(timeout_s), child.wait_with_output()).await;
    if SPEAK_PID.load(Ordering::SeqCst) == pid {
        SPEAK_PID.store(0, Ordering::SeqCst);
    }
    match res {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) => Err(format!("Lecture audio impossible : {e}")),
        Err(_) => {
            stop_speaking();
            Err("Lecture audio interrompue (délai dépassé).".into())
        }
    }
}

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

/// Keeps the end of a long CLI log (where the actual error is) for user-facing error messages.
fn tail_chars(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.trim().chars().collect();
    if chars.len() <= max_chars {
        return chars.into_iter().collect();
    }
    let tail: String = chars[chars.len() - max_chars..].iter().collect();
    format!("…{tail}")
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

pub fn piper_venv_python(data_dir: &Path) -> Option<PathBuf> {
    let p = data_dir
        .join("models")
        .join("piper")
        .join("venv")
        .join("bin")
        .join("python");
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

pub fn piper_binary_path(data_dir: &Path) -> Option<PathBuf> {
    if let Some(py) = piper_venv_python(data_dir) {
        return Some(py);
    }
    if binary_available("piper") {
        return Some(PathBuf::from("piper"));
    }
    None
}

pub fn piper_model_path(data_dir: &Path, configured: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = configured.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let path = PathBuf::from(p);
        if path.is_file() {
            return Some(path);
        }
    }
    for rel in ["models/piper/voice.onnx", "models/piper/fr_FR.onnx"] {
        let p = data_dir.join(rel);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn status(data_dir: &Path, configured_model: Option<&str>) -> Value {
    let model = resolve_model(data_dir, configured_model);
    let piper_bin = piper_binary_path(data_dir);
    let piper_model = piper_model_path(data_dir, None);
    json!({
        "whisperBinary": whisper_binary(),
        "ttsBinary": tts_binary(),
        "recorderBinary": recorder_binary(),
        "piperBinary": piper_bin.as_ref().map(|p| p.to_string_lossy().to_string()),
        "piperModel": piper_model.as_ref().map(|p| p.to_string_lossy().to_string()),
        "canSpeakPiper": piper_bin.is_some() && piper_model.is_some(),
        "modelPath": model.as_ref().map(|p| p.to_string_lossy().to_string()),
        "defaultModelPath": default_model_path(data_dir).to_string_lossy().to_string(),
        "canTranscribe": whisper_binary().is_some() && model.is_some(),
        "canRecord": recorder_binary().is_some(),
        "canSpeak": tts_binary().is_some() || (piper_bin.is_some() && piper_model.is_some()),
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

pub async fn speak(
    text: &str,
    lang: &str,
    piper_model: Option<&str>,
    data_dir: Option<&Path>,
    rate: f64,
    voice_name: Option<&str>,
) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Texte vide.".into());
    }
    let lang = if lang == "en" { "en" } else { "fr" };
    let rate = rate.clamp(0.5, 2.0);
    let fallback_dir = PathBuf::from(".");
    let ddir = data_dir.unwrap_or(&fallback_dir);
    let piper = piper_model_path(ddir, piper_model);
    if let (Some(model), Some(bin)) = (piper, piper_binary_path(ddir)) {
        {
            let wav = std::env::temp_dir()
                .join(format!("wroom-tts-{}.wav", uuid::Uuid::new_v4().simple()));
            let mut cmd = Command::new(&bin);
            if bin.to_string_lossy().ends_with("python") {
                cmd.args(["-m", "piper_tts", "-m"])
                    .arg(&model)
                    .arg("--length-scale")
                    .arg(format!("{:.3}", 1.0 / rate))
                    .arg("-f")
                    .arg(&wav);
            } else {
                cmd.args(["--model"])
                    .arg(&model)
                    .arg("--length_scale")
                    .arg(format!("{:.3}", 1.0 / rate))
                    .arg("--output_file")
                    .arg(&wav);
            }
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
            // Play with pw-play / paplay / aplay if available (interruptible via voice.stopSpeak).
            for player in ["pw-play", "paplay", "aplay"] {
                if binary_available(player) {
                    let mut p = Command::new(player);
                    p.arg(&wav);
                    let _ = run_player(p, 120).await;
                    let _ = std::fs::remove_file(&wav);
                    return Ok("Lecture audio terminée (Piper).".into());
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
    let chosen_voice = voice_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(lang);
    let speed = (165.0 * rate).round().clamp(80.0, 450.0) as i32;
    cmd.args(["-v", chosen_voice, "-s", &speed.to_string(), text]);
    let out = run_player(cmd, 120).await?;
    if !out.status.success() {
        return Err(format!(
            "{bin} a échoué ou a été interrompu : {}",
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
        .args(["-nt", "-l", "auto", "-np"]);
    let out = run_with_timeout(cmd, 180).await?;
    if !out.status.success() {
        let detail = tail_chars(&String::from_utf8_lossy(&out.stderr), 700);
        return Err(format!(
            "{bin} a échoué : {}",
            if detail.trim().is_empty() {
                "aucun détail fourni".to_string()
            } else {
                detail
            }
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
    vad: bool,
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
    let mut speech = false;
    let mut last_voice_tick = 0u32;
    let max_ticks = secs * 10;
    let mut tick = 0u32;
    while tick < max_ticks {
        tokio::time::sleep(Duration::from_millis(100)).await;
        tick += 1;
        if !vad {
            continue;
        }
        if tick < 3 {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&wav) {
            if bytes.len() > 44 + 320 {
                let start = (bytes.len() - 3200).max(44) & !1usize;
                let mut sum = 0.0f64;
                let mut n = 0usize;
                let mut i = start;
                while i + 1 < bytes.len() {
                    let sample = i16::from_le_bytes([bytes[i], bytes[i + 1]]) as f64;
                    sum += sample * sample;
                    n += 1;
                    i += 2;
                }
                let rms = if n > 0 { (sum / n as f64).sqrt() } else { 0.0 };
                if rms > 380.0 {
                    speech = true;
                    last_voice_tick = tick;
                }
                // End of utterance: ~1 s of silence after speech.
                if speech && tick.saturating_sub(last_voice_tick) >= 10 {
                    break;
                }
                // Idle continuous listening: release the microphone after ~7 s without speech.
                if !speech && tick >= 70 {
                    break;
                }
            }
        }
    }
    // Finalize the WAV header and flush buffered audio: SIGINT lets pw-record/parecord/arecord
    // close the file cleanly, whereas SIGKILL leaves an unfinalized header that whisper-cli rejects.
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        unsafe {
            libc::kill(pid as i32, libc::SIGINT);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = child.start_kill();
    }
    let stopped = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
    if stopped.is_err() {
        let _ = child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
    }
    if !wav.exists()
        || std::fs::metadata(&wav)
            .map(|m| m.len() < 200)
            .unwrap_or(true)
    {
        return Err("Enregistrement vide ou impossible (vérifiez le micro et PipeWire).".into());
    }
    if vad && !speech {
        let _ = std::fs::remove_file(&wav);
        return Ok(String::new());
    }
    let res = transcribe_file(&wav, data_dir, configured_model).await;
    let _ = std::fs::remove_file(&wav);
    match res {
        Err(e) if vad && e.to_lowercase().contains("aucune parole") => Ok(String::new()),
        other => other,
    }
}

/// Installs Piper (Python venv + piper-tts wheel) and the French medium voice into the data dir.
pub async fn download_piper(data_dir: &Path) -> Result<Value, String> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;
    let dir = data_dir.join("models").join("piper");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Dossier Piper : {e}"))?;
    let venv = dir.join("venv");
    let venv_py = venv.join("bin").join("python");
    let pip = venv.join("bin").join("pip");
    if !venv_py.is_file() {
        if !binary_available("python3") {
            return Err("python3 est requis pour installer Piper.".into());
        }
        let out = tokio::process::Command::new("python3")
            .arg("-m")
            .arg("venv")
            .arg(&venv)
            .output()
            .await
            .map_err(|e| format!("Création venv Piper : {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "Création venv Piper échouée : {}",
                crate::sandbox::truncate_chars(&String::from_utf8_lossy(&out.stderr), 300)
            ));
        }
        let out = tokio::process::Command::new(&pip)
            .args(["install", "--no-cache-dir", "-q", "piper-tts==1.9.3"])
            .output()
            .await
            .map_err(|e| format!("Installation piper-tts : {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "Installation piper-tts échouée : {}",
                crate::sandbox::truncate_chars(&String::from_utf8_lossy(&out.stderr), 300)
            ));
        }
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .user_agent("Wroom/0.8")
        .build()
        .map_err(|e| e.to_string())?;
    let model = dir.join("voice.onnx");
    let meta = dir.join("voice.onnx.json");
    if !model.is_file()
        || std::fs::metadata(&model)
            .map(|m| m.len() < 1_000_000)
            .unwrap_or(true)
    {
        let base = "https://huggingface.co/rhasspy/piper-voices/resolve/main/fr/fr_FR/siwis/medium/fr_FR-siwis-medium.onnx";
        for (url, dest) in [
            (base.to_string(), model.clone()),
            (format!("{base}.json"), meta.clone()),
        ] {
            let resp = client
                .get(&url)
                .send()
                .await
                .map_err(|e| format!("Téléchargement voix Piper : {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("Voix Piper HTTP {}", resp.status().as_u16()));
            }
            let tmp = dest.with_extension("part");
            let mut file = tokio::fs::File::create(&tmp)
                .await
                .map_err(|e| e.to_string())?;
            let mut stream = resp.bytes_stream();
            let mut total = 0u64;
            while let Some(chunk) = stream.next().await {
                let bytes = chunk.map_err(|e| format!("Voix Piper interrompue : {e}"))?;
                file.write_all(&bytes).await.map_err(|e| e.to_string())?;
                total += bytes.len() as u64;
            }
            let _ = file.flush().await;
            drop(file);
            if dest == model && total < 1_000_000 {
                let _ = std::fs::remove_file(&tmp);
                return Err("Fichier de voix Piper invalide.".into());
            }
            std::fs::rename(&tmp, &dest).map_err(|e| format!("Installation voix Piper : {e}"))?;
        }
    }
    Ok(
        json!({"binary": venv_py.to_string_lossy(), "model": model.to_string_lossy(), "meta": meta.to_string_lossy()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tail_chars_keeps_the_error_at_the_end() {
        let log = format!(
            "{}error: failed to read audio file 'rec.wav'",
            "verbose log line\n".repeat(60)
        );
        let short = tail_chars(&log, 80);
        assert!(short.starts_with('…'));
        assert!(short.ends_with("failed to read audio file 'rec.wav'"));
        assert_eq!(tail_chars("court", 80), "court");
    }
}
