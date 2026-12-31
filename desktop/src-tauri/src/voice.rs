//! Local voice: speech-to-text via whisper.cpp and text-to-speech via espeak-ng or piper.
use crate::sandbox::{binary_available, truncate_chars};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::Duration;
use tokio::process::Command;

static SPEAK_PID: AtomicI32 = AtomicI32::new(0);
static SPEAK_GEN: AtomicU64 = AtomicU64::new(0);
static SPEAK_ACTIVE: AtomicBool = AtomicBool::new(false);

fn speak_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn speak_text_slot() -> &'static StdMutex<String> {
    static SLOT: OnceLock<StdMutex<String>> = OnceLock::new();
    SLOT.get_or_init(|| StdMutex::new(String::new()))
}

fn set_speak_text(text: &str) {
    if let Ok(mut slot) = speak_text_slot().lock() {
        *slot = text.to_string();
    }
}

fn current_speak_text() -> String {
    speak_text_slot()
        .lock()
        .map(|slot| slot.clone())
        .unwrap_or_default()
}

fn speak_session_active(gen: u64) -> bool {
    SPEAK_GEN.load(Ordering::SeqCst) == gen && SPEAK_ACTIVE.load(Ordering::SeqCst)
}

struct TempAudio(PathBuf);
impl Drop for TempAudio {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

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
    SPEAK_GEN.fetch_add(1, Ordering::SeqCst);
    SPEAK_ACTIVE.store(false, Ordering::SeqCst);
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
    let barge_in = recorder_binary().is_some()
        && whisper_binary().is_some()
        && model.is_some()
        && (tts_binary().is_some() || (piper_bin.is_some() && piper_model.is_some()));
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
        "bargeInAvailable": barge_in,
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

/// Splits text into natural phrases for streaming TTS. Sentences are kept short enough for
/// low-latency synthesis and quick barge-in cancellation; long clauses are cut at word boundaries.
pub fn split_sentences(text: &str, max_chars: usize) -> Vec<String> {
    fn flush(cur: &mut String, out: &mut Vec<String>) {
        let trimmed = cur.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_string());
        }
        cur.clear();
    }
    let max_chars = max_chars.max(40);
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0usize;
    let chars: Vec<char> = text.chars().collect();
    for (i, ch) in chars.iter().enumerate() {
        if *ch == '\n' || *ch == '\r' {
            flush(&mut cur, &mut out);
            cur_len = 0;
            continue;
        }
        cur.push(*ch);
        cur_len += 1;
        let boundary = matches!(*ch, '.' | '!' | '?' | ';' | '…' | ':')
            && chars
                .get(i + 1)
                .map(|next| next.is_whitespace() || *next == '\n')
                .unwrap_or(true);
        if boundary {
            flush(&mut cur, &mut out);
            cur_len = 0;
            continue;
        }
        if cur_len >= max_chars {
            if let Some(pos) = cur.rfind(char::is_whitespace) {
                let tail = cur[pos..].trim_start().to_string();
                let head = cur[..pos].trim().to_string();
                if !head.is_empty() {
                    out.push(head);
                }
                cur = tail;
                cur_len = cur.chars().count();
            } else {
                flush(&mut cur, &mut out);
                cur_len = 0;
            }
        }
    }
    flush(&mut cur, &mut out);
    if out.is_empty() {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn normalized_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                word.push(lower);
            }
        } else if !word.is_empty() {
            if word.chars().count() >= 2 {
                out.push(std::mem::take(&mut word));
            } else {
                word.clear();
            }
        }
    }
    if word.chars().count() >= 2 {
        out.push(word);
    }
    out
}

/// Detects whether a barge-in transcript is just the TTS echo being picked up by the microphone.
/// If most words are already in the text currently spoken by the assistant, it is echo and must
/// not interrupt the assistant. A genuinely different user utterance triggers barge-in.
pub fn transcript_is_echo(transcript: &str, spoken: &str) -> bool {
    let heard = normalized_words(transcript);
    if heard.is_empty() {
        return true;
    }
    let spoken_words: HashSet<String> = normalized_words(spoken).into_iter().collect();
    if spoken_words.is_empty() {
        return false;
    }
    let hits = heard
        .iter()
        .filter(|word| spoken_words.contains(*word))
        .count();
    (hits as f64 / heard.len() as f64) >= 0.55
}

fn recent_rms(path: &Path) -> Option<f64> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() <= 44 + 320 {
        return Some(0.0);
    }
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
    Some(if n > 0 { (sum / n as f64).sqrt() } else { 0.0 })
}

/// Reserves a WAV path in the voice folder; the returned guard removes it even if the task is aborted.
fn voice_wav(data_dir: &Path, prefix: &str) -> Result<(PathBuf, TempAudio), String> {
    std::fs::create_dir_all(data_dir.join("voice")).map_err(|e| e.to_string())?;
    let wav = data_dir
        .join("voice")
        .join(format!("{prefix}-{}.wav", uuid::Uuid::new_v4().simple()));
    let guard = TempAudio(wav.clone());
    Ok((wav, guard))
}

/// Records audio into `wav` until VAD silence, idle timeout or max duration. Returns whether speech was detected.
async fn capture_audio(
    wav: &Path,
    max_ms: u32,
    vad: bool,
    speech_rms: f64,
    silence_ms: u32,
    idle_ms: u32,
) -> Result<bool, String> {
    let recorder = recorder_binary().ok_or_else(|| {
        "Aucun enregistreur audio (pw-record, parecord ou arecord) trouvé.".to_string()
    })?;
    let mut cmd = Command::new(recorder);
    match recorder {
        "pw-record" => {
            cmd.args(["--format", "s16", "--rate", "16000", "--channels", "1"])
                .arg(wav);
        }
        "parecord" => {
            cmd.args(["--format=s16le", "--rate=16000", "--channels=1"])
                .arg(wav);
        }
        _ => {
            cmd.args(["-f", "S16_LE", "-r", "16000", "-c", "1"])
                .arg(wav);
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
    let mut tick = 0u32;
    let max_ticks = (max_ms / 100).max(1);
    let silence_ticks = (silence_ms / 100).max(1);
    let idle_ticks = (idle_ms / 100).max(1);
    while tick < max_ticks {
        tokio::time::sleep(Duration::from_millis(100)).await;
        tick += 1;
        if !vad || tick < 3 {
            continue;
        }
        if let Some(rms) = recent_rms(wav) {
            if rms > speech_rms {
                speech = true;
                last_voice_tick = tick;
            }
            if speech && tick.saturating_sub(last_voice_tick) >= silence_ticks {
                break;
            }
            if !speech && tick >= idle_ticks {
                break;
            }
        }
    }
    // SIGINT finalizes the WAV header (pw-record/parecord/arecord), SIGKILL does not.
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
        || std::fs::metadata(wav)
            .map(|m| m.len() < 200)
            .unwrap_or(true)
    {
        return Err("Enregistrement vide ou impossible (vérifiez le micro et PipeWire).".into());
    }
    Ok(speech)
}

fn barge_in_available(data_dir: &Path, whisper_model: Option<&str>) -> bool {
    recorder_binary().is_some()
        && whisper_binary().is_some()
        && resolve_model(data_dir, whisper_model).is_some()
}

async fn barge_in_monitor(
    data_dir: PathBuf,
    model: Option<String>,
    my_gen: u64,
    result: Arc<StdMutex<Option<String>>>,
) {
    loop {
        if !speak_session_active(my_gen) {
            return;
        }
        let Ok((wav, _guard)) = voice_wav(&data_dir, "barge") else {
            return;
        };
        let speech = match capture_audio(&wav, 2600, true, 380.0, 350, 2600).await {
            Ok(s) => s,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(150)).await;
                continue;
            }
        };
        if !speak_session_active(my_gen) {
            return;
        }
        if !speech {
            continue;
        }
        let spoken = current_speak_text();
        let transcript = transcribe_file(&wav, &data_dir, model.as_deref()).await;
        drop(_guard);
        if !speak_session_active(my_gen) {
            return;
        }
        if let Ok(text) = transcript {
            let text = text.trim().to_string();
            if !text.is_empty()
                && !normalized_words(&text).is_empty()
                && !transcript_is_echo(&text, &spoken)
            {
                if let Ok(mut slot) = result.lock() {
                    if slot.is_none() {
                        *slot = Some(text);
                    }
                }
                stop_speaking();
                return;
            }
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

async fn synth_piper_wav(
    bin: &Path,
    model: &Path,
    text: &str,
    rate: f64,
    wav: &Path,
) -> Result<(), String> {
    let mut cmd = Command::new(bin);
    if bin.to_string_lossy().ends_with("python") {
        cmd.args(["-m", "piper_tts", "-m"])
            .arg(model)
            .arg("--length-scale")
            .arg(format!("{:.3}", 1.0 / rate))
            .arg("-f")
            .arg(wav);
    } else {
        cmd.args(["--model"])
            .arg(model)
            .arg("--length_scale")
            .arg(format!("{:.3}", 1.0 / rate))
            .arg("--output_file")
            .arg(wav);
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
    Ok(())
}

async fn play_streaming(
    text: &str,
    lang: &str,
    piper_model: Option<&str>,
    ddir: &Path,
    rate: f64,
    voice_name: Option<&str>,
    my_gen: u64,
) -> Result<String, String> {
    let sentences = split_sentences(text, 220);
    let piper = piper_model_path(ddir, piper_model);
    let piper_bin = piper_binary_path(ddir);
    if let (Some(model), Some(bin)) = (piper, piper_bin) {
        let player = ["pw-play", "paplay", "aplay"]
            .into_iter()
            .find(|p| binary_available(p));
        let Some(player) = player else {
            // No audio player: keep the historical behaviour (synthesize the full text to a file).
            let wav = std::env::temp_dir()
                .join(format!("wroom-tts-{}.wav", uuid::Uuid::new_v4().simple()));
            synth_piper_wav(&bin, &model, text, rate, &wav).await?;
            return Ok(format!("Audio généré : {}", wav.to_string_lossy()));
        };
        for sentence in &sentences {
            if !speak_session_active(my_gen) {
                return Ok("Lecture interrompue.".into());
            }
            let wav = std::env::temp_dir()
                .join(format!("wroom-tts-{}.wav", uuid::Uuid::new_v4().simple()));
            let _guard = TempAudio(wav.clone());
            synth_piper_wav(&bin, &model, sentence, rate, &wav).await?;
            if !speak_session_active(my_gen) {
                return Ok("Lecture interrompue.".into());
            }
            let mut cmd = Command::new(player);
            cmd.arg(&wav);
            let res = run_player(cmd, 120).await;
            if !speak_session_active(my_gen) {
                return Ok("Lecture interrompue.".into());
            }
            if let Err(e) = res {
                return Err(e);
            }
        }
        return Ok("Lecture audio terminée (Piper).".into());
    }
    let bin = tts_binary().ok_or_else(|| {
        "Aucun moteur vocal trouvé : installez espeak-ng (pacman -S espeak-ng) ou piper."
            .to_string()
    })?;
    if !binary_available("espeak-ng") && !binary_available("espeak") {
        return Err("Configurez un modèle Piper (Réglages voix) ou installez espeak-ng.".into());
    }
    let chosen_voice = voice_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(lang);
    let speed = (165.0 * rate).round().clamp(80.0, 450.0) as i32;
    for sentence in &sentences {
        if !speak_session_active(my_gen) {
            return Ok("Lecture interrompue.".into());
        }
        let mut cmd = Command::new(bin);
        cmd.args(["-v", chosen_voice, "-s", &speed.to_string(), sentence]);
        let out = run_player(cmd, 120).await?;
        if !speak_session_active(my_gen) {
            return Ok("Lecture interrompue.".into());
        }
        if !out.status.success() {
            return Err(format!(
                "{bin} a échoué ou a été interrompu : {}",
                truncate_chars(&String::from_utf8_lossy(&out.stderr), 300)
            ));
        }
    }
    Ok("Texte lu à voix haute.".into())
}

/// Speaks text sentence by sentence and optionally listens for barge-in while speaking.
/// Returns `{message, interrupted, userText, bargeInAvailable, sentences}`.
#[allow(clippy::too_many_arguments)]
pub async fn speak_ex(
    text: &str,
    lang: &str,
    piper_model: Option<&str>,
    data_dir: Option<&Path>,
    rate: f64,
    voice_name: Option<&str>,
    barge_in: bool,
    whisper_model: Option<&str>,
) -> Result<Value, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Texte vide.".into());
    }
    let lang = if lang == "en" { "en" } else { "fr" };
    let rate = rate.clamp(0.5, 2.0);
    let fallback_dir = PathBuf::from(".");
    let ddir = data_dir.unwrap_or(&fallback_dir);
    let _lock = speak_lock().lock().await;
    let my_gen = SPEAK_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    SPEAK_ACTIVE.store(true, Ordering::SeqCst);
    set_speak_text(text);
    let barge_available = barge_in && barge_in_available(ddir, whisper_model);
    let barge_result: Arc<StdMutex<Option<String>>> = Arc::new(StdMutex::new(None));
    let monitor = if barge_available {
        let dir = ddir.to_path_buf();
        let model = whisper_model.map(str::to_string);
        let result = barge_result.clone();
        Some(tokio::spawn(async move {
            barge_in_monitor(dir, model, my_gen, result).await;
        }))
    } else {
        None
    };
    let outcome = play_streaming(text, lang, piper_model, ddir, rate, voice_name, my_gen).await;
    if let Some(handle) = monitor {
        handle.abort();
        let _ = handle.await;
    }
    let interrupted = SPEAK_GEN.load(Ordering::SeqCst) != my_gen;
    if SPEAK_GEN.load(Ordering::SeqCst) == my_gen {
        SPEAK_ACTIVE.store(false, Ordering::SeqCst);
        SPEAK_PID.store(0, Ordering::SeqCst);
    }
    set_speak_text("");
    let user_text = barge_result.lock().ok().and_then(|mut slot| slot.take());
    let message = match outcome {
        Ok(_) if interrupted => "Lecture interrompue.".to_string(),
        Ok(message) => message,
        Err(_) if interrupted => "Lecture interrompue.".to_string(),
        Err(e) => return Err(e),
    };
    Ok(json!({
        "message": message,
        "interrupted": interrupted || user_text.is_some(),
        "userText": user_text,
        "bargeInAvailable": barge_available,
        "sentences": split_sentences(text, 220).len(),
    }))
}

/// Backwards-compatible blocking TTS helper (no barge-in) returning the status message.
#[allow(clippy::too_many_arguments)]
pub async fn speak(
    text: &str,
    lang: &str,
    piper_model: Option<&str>,
    data_dir: Option<&Path>,
    rate: f64,
    voice_name: Option<&str>,
) -> Result<String, String> {
    let v = speak_ex(
        text,
        lang,
        piper_model,
        data_dir,
        rate,
        voice_name,
        false,
        None,
    )
    .await?;
    Ok(v["message"].as_str().unwrap_or("").to_string())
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

/// Transcribes an audio/video file to SubRip (.srt) using whisper.cpp (`-osrt`). Returns the SRT
/// text with timestamps; temporary whisper output files are always cleaned up.
pub async fn transcribe_to_srt(
    file: &Path,
    data_dir: &Path,
    configured_model: Option<&str>,
    language: &str,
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
    let lang: String = language
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(8)
        .collect();
    let lang = if lang.is_empty() {
        "auto".to_string()
    } else {
        lang
    };
    let tmp_dir =
        std::env::temp_dir().join(format!("wroom-whisper-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&tmp_dir).map_err(|e| format!("Dossier temporaire : {e}"))?;
    let prefix = tmp_dir.join("subs");
    let mut cmd = Command::new(bin);
    cmd.args(["-m"])
        .arg(&model)
        .arg("-f")
        .arg(file)
        .arg("-l")
        .arg(&lang)
        .args(["-osrt", "-of"])
        .arg(&prefix)
        .args(["-np"]);
    let out = run_with_timeout(cmd, 300).await;
    let srt_path = prefix.with_extension("srt");
    let res = match out {
        Err(e) => Err(e),
        Ok(o) if !o.status.success() => {
            let detail = tail_chars(&String::from_utf8_lossy(&o.stderr), 700);
            Err(format!(
                "{bin} a échoué : {}",
                if detail.trim().is_empty() {
                    "aucun détail fourni".to_string()
                } else {
                    detail
                }
            ))
        }
        Ok(_) => match std::fs::read_to_string(&srt_path) {
            Ok(txt) if txt.trim().is_empty() => Err("Aucune parole détectée.".into()),
            Ok(txt) => Ok(txt.trim().to_string() + "\n"),
            Err(_) => Err("Aucune parole détectée.".into()),
        },
    };
    let _ = std::fs::remove_dir_all(&tmp_dir);
    res
}

/// Synthesizes text to a WAV file with Piper (if configured) or espeak-ng. Used for local
/// voice-overs mixed into video timelines.
pub async fn synthesize_wav_file(
    text: &str,
    data_dir: &Path,
    lang: &str,
    rate: f64,
    voice_name: Option<&str>,
    piper_model: Option<&str>,
    out: &Path,
) -> Result<Value, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Texte vide.".into());
    }
    if text.chars().count() > 6000 {
        return Err("Texte trop long pour une voix off (6000 caractères max).".into());
    }
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let rate = rate.clamp(0.5, 2.0);
    let lang = if lang == "en" { "en" } else { "fr" };
    let piper = piper_model_path(data_dir, piper_model);
    let piper_bin = piper_binary_path(data_dir);
    let engine;
    if let (Some(model), Some(bin)) = (piper, piper_bin) {
        synth_piper_wav(&bin, &model, text, rate, out).await?;
        engine = "piper";
    } else if let Some(bin) = tts_binary() {
        if !binary_available("espeak-ng") && !binary_available("espeak") {
            return Err(
                "Configurez un modèle Piper (Réglages voix) ou installez espeak-ng.".into(),
            );
        }
        let chosen_voice = voice_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(lang);
        let speed = (165.0 * rate).round().clamp(80.0, 450.0) as i32;
        let mut cmd = Command::new(bin);
        cmd.args([
            "-v",
            chosen_voice,
            "-s",
            &speed.to_string(),
            "-w",
            &out.to_string_lossy(),
            text,
        ]);
        let res = run_with_timeout(cmd, 120).await?;
        if !res.status.success() {
            return Err(format!(
                "{bin} a échoué : {}",
                truncate_chars(&String::from_utf8_lossy(&res.stderr), 400)
            ));
        }
        if !out.is_file() {
            return Err("Synthèse vocale : fichier WAV absent.".into());
        }
        engine = "espeak";
    } else {
        return Err(
            "Aucun moteur vocal trouvé : installez espeak-ng ou configurez Piper (Réglages voix)."
                .into(),
        );
    }
    let duration_ms = crate::media::probe_duration_ms(out);
    Ok(json!({
        "path": out.to_string_lossy(),
        "engine": engine,
        "durationMs": duration_ms,
        "bytes": std::fs::metadata(out).map(|m| m.len()).unwrap_or(0)
    }))
}

pub async fn record_and_transcribe(
    seconds: u32,
    data_dir: &Path,
    configured_model: Option<&str>,
    vad: bool,
) -> Result<String, String> {
    let secs = seconds.clamp(1, 60);
    let (wav, _guard) = voice_wav(data_dir, "rec")?;
    let speech = capture_audio(&wav, secs * 1000, vad, 380.0, 1000, 7000).await?;
    if vad && !speech {
        return Ok(String::new());
    }
    let res = transcribe_file(&wav, data_dir, configured_model).await;
    drop(_guard);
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

    #[test]
    fn split_sentences_streams_short_phrases() {
        let chunks = split_sentences("Bonjour ! Comment ça va ? Très bien, merci.", 220);
        assert_eq!(
            chunks,
            vec!["Bonjour !", "Comment ça va ?", "Très bien, merci."]
        );
        let long = "mot ".repeat(120);
        let parts = split_sentences(&long, 100);
        assert!(parts.len() > 1);
        assert!(parts.iter().all(|p| p.chars().count() <= 100), "{parts:?}");
        assert_eq!(split_sentences("   ", 100).len(), 0);
    }

    #[test]
    fn echo_and_user_barge_in_are_distinguished() {
        let spoken =
            "Bonjour, je suis Wroom, votre assistant local. Voici le résultat de votre recherche.";
        assert!(transcript_is_echo(
            "Bonjour je suis Wroom votre assistant local",
            spoken
        ));
        assert!(!transcript_is_echo(
            "Stop, arrête la lecture maintenant",
            spoken
        ));
        assert!(!transcript_is_echo("Non merci", spoken));
        assert!(transcript_is_echo("", spoken));
    }

    #[test]
    fn recent_rms_reads_sampled_audio_tail() {
        let path = std::env::temp_dir().join(format!(
            "wroom-voice-rms-{}.wav",
            uuid::Uuid::new_v4().simple()
        ));
        let mut bytes = vec![0u8; 44];
        for _ in 0..1600 {
            bytes.extend_from_slice(&1000i16.to_le_bytes());
        }
        std::fs::write(&path, &bytes).unwrap();
        let rms = recent_rms(&path).unwrap();
        assert!((rms - 1000.0).abs() < 1.0, "{rms}");
        let _ = std::fs::remove_file(&path);
        assert_eq!(recent_rms(Path::new("/nonexistent/wroom.wav")), None);
    }
}
