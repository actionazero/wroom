// Local + API AI engine: runs queued jobs against the configured providers (Ollama local, OpenRouter, OpenAI-compatible).
use crate::jobs::{emit, new_id};
use crate::models::*;
use crate::store::*;
use base64::Engine as _;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

fn http_timeout(secs: u64) -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(secs))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

pub fn norm_base(u: &str) -> String {
    u.trim().trim_end_matches('/').to_string()
}

fn short(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() > n {
        format!("{}…", c.into_iter().take(n).collect::<String>())
    } else {
        s.to_string()
    }
}

fn err_text(v: &Value) -> String {
    if let Some(m) = v.pointer("/error/message").and_then(|x| x.as_str()) {
        return short(m, 300);
    }
    if let Some(m) = v.get("message").and_then(|x| x.as_str()) {
        return short(m, 300);
    }
    if let Some(m) = v.get("error").and_then(|x| x.as_str()) {
        return short(m, 300);
    }
    short(&v.to_string(), 300)
}

// ---------------------------------------------------------------- providers (test + model detection)

pub struct ProviderCheck {
    pub ok: bool,
    pub latency_ms: Option<i64>,
    pub error: Option<String>,
    pub models: Option<Vec<String>>,
    pub models_error: Option<String>,
}

fn classify_model(kind: &str, id: &str, modalities: Option<&[String]>) -> (bool, bool, bool) {
    let l = id.to_lowercase();
    let embedding = l.contains("embed")
        || l.contains("bge-")
        || l.contains("rerank")
        || l.contains("whisper")
        || l.contains("parakeet")
        || l.ends_with("-tts")
        || l.contains("moderation");
    if embedding {
        return (false, false, false);
    }
    if kind == "ollama" {
        return (true, false, false);
    }
    let mut chat = true;
    let mut image = false;
    let mut video = false;
    let mut saw_modality = false;
    if let Some(mods) = modalities {
        let joined = mods.join(" ").to_lowercase();
        if !joined.is_empty() {
            saw_modality = true;
            let has_text = joined.contains("text");
            let has_image = joined.contains("image");
            let has_video = joined.contains("video");
            image = has_image;
            video = has_video;
            if !has_text && (has_image || has_video) {
                chat = false;
            }
        }
    }
    let pure_image_hints = [
        "flux",
        "dall-e",
        "sdxl",
        "stable-diffusion",
        "seedream",
        "imagen",
        "recraft",
        "ideogram",
        "midjourney",
        "gpt-image",
        "kandinsky",
        "playground-v2",
    ];
    let image_hint = l.contains("image")
        || l.contains("diffusion")
        || pure_image_hints.iter().any(|h| l.contains(h));
    if image_hint {
        image = true;
        if !saw_modality && pure_image_hints.iter().any(|h| l.contains(h)) {
            chat = false;
        }
    }
    let video_hints = [
        "video", "veo-", "sora", "kling", "wan-", "hailuo", "seedance", "runway", "luma", "ray-2",
        "pika",
    ];
    let video_hint = video_hints.iter().any(|h| l.contains(h));
    if video_hint {
        video = true;
        if !saw_modality && !l.contains("gemini") && !l.contains("gpt-4o") {
            chat = false;
        }
    }
    (chat, image, video)
}

/// Parses the JSON returned by Ollama /api/tags or OpenAI-compatible /models into categorized model IDs.
pub fn parse_catalog(kind: &str, v: &Value) -> Value {
    let mut all: Vec<String> = Vec::new();
    let mut chat: Vec<String> = Vec::new();
    let mut image: Vec<String> = Vec::new();
    let mut video: Vec<String> = Vec::new();
    let mut push_model = |id: &str, mods: Option<&[String]>| {
        let id = id.trim();
        if id.is_empty() {
            return;
        }
        all.push(id.to_string());
        let (c, i, vi) = classify_model(kind, id, mods);
        if c {
            chat.push(id.to_string());
        }
        if i {
            image.push(id.to_string());
        }
        if vi {
            video.push(id.to_string());
        }
    };
    if kind == "ollama" {
        if let Some(arr) = v.get("models").and_then(|m| m.as_array()) {
            for item in arr {
                if let Some(name) = item
                    .get("name")
                    .or_else(|| item.get("model"))
                    .and_then(|x| x.as_str())
                {
                    push_model(name, None);
                }
            }
        }
    } else {
        let arr = v
            .get("data")
            .and_then(|d| d.as_array())
            .or_else(|| v.get("models").and_then(|m| m.as_array()))
            .or_else(|| v.as_array());
        if let Some(arr) = arr {
            for item in arr {
                if let Some(id) = item.as_str() {
                    push_model(id, None);
                    continue;
                }
                let Some(id) = item
                    .get("id")
                    .or_else(|| item.get("name"))
                    .or_else(|| item.get("model"))
                    .and_then(|x| x.as_str())
                else {
                    continue;
                };
                let mods: Vec<String> = item
                    .pointer("/architecture/output_modalities")
                    .and_then(|m| m.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_lowercase()))
                            .collect()
                    })
                    .unwrap_or_default();
                // OpenRouter also exposes `architecture.modality` like "text+image->text+image".
                let modality_str = item
                    .pointer("/architecture/modality")
                    .and_then(|m| m.as_str())
                    .map(|s| s.to_lowercase());
                if !mods.is_empty() {
                    push_model(id, Some(&mods));
                } else if let Some(ms) = &modality_str {
                    if let Some((_, out)) = ms.split_once("->") {
                        let out_mods: Vec<String> = out
                            .split('+')
                            .flat_map(|p| p.split(','))
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                        push_model(id, Some(&out_mods));
                    } else {
                        push_model(id, None);
                    }
                } else {
                    push_model(id, None);
                }
            }
        }
    }
    for list in [&mut all, &mut chat, &mut image, &mut video] {
        list.sort_by_key(|s| s.to_lowercase());
        list.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    }
    let count = all.len();
    json!({
        "models": all,
        "chat": chat,
        "image": image,
        "video": video,
        "count": count,
        "detectedAt": now_ms()
    })
}

/// Queries the provider for its available models (/api/tags for Ollama, /models otherwise).
pub async fn detect_models(p: &Provider) -> Result<Value, String> {
    let base = norm_base(&p.base_url);
    if base.is_empty() {
        return Err("URL de base manquante".into());
    }
    if p.kind == "ollama" {
        let resp = http_timeout(10)
            .get(format!("{}/api/tags", base))
            .send()
            .await
            .map_err(|e| {
                format!(
                    "Ollama injoignable ({}) — vérifiez qu'ollama serve tourne.",
                    short(&e.to_string(), 120)
                )
            })?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!(
                "Ollama a répondu {} : {}",
                status,
                short(&text, 160)
            ));
        }
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| format!("Réponse Ollama invalide : {}", short(&e.to_string(), 120)))?;
        return Ok(parse_catalog("ollama", &v));
    }
    if p.api_key.trim().is_empty() {
        return Err("Clé API manquante".into());
    }
    let resp = http_timeout(15)
        .get(format!("{}/models", base))
        .bearer_auth(&p.api_key)
        .send()
        .await
        .map_err(|e| format!("Connexion impossible : {}", short(&e.to_string(), 160)))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let msg = serde_json::from_str::<Value>(&text)
            .map(|v| err_text(&v))
            .unwrap_or_else(|_| short(&text, 160));
        return Err(format!("Erreur {} : {}", status, msg));
    }
    let mut v: Value = serde_json::from_str(&text)
        .map_err(|e| format!("Réponse /models invalide : {}", short(&e.to_string(), 120)))?;
    if p.kind == "openrouter" {
        // Les modèles image et vidéo OpenRouter vivent sur des catalogues séparés
        // (/images/models et /videos/models) : on les fusionne pour les rendre sélectionnables.
        let mut data = v
            .get("data")
            .and_then(|d| d.as_array())
            .cloned()
            .unwrap_or_default();
        for (path, kind) in [("/images/models", "image"), ("/videos/models", "video")] {
            if let Ok(resp) = http_timeout(15)
                .get(format!("{base}{path}"))
                .bearer_auth(&p.api_key)
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(media) = resp.json::<Value>().await {
                        append_media_catalog(&mut data, &media, kind);
                    }
                }
            }
        }
        v = json!({"data": data});
    }
    Ok(parse_catalog(&p.kind, &v))
}

fn append_media_catalog(data: &mut Vec<Value>, payload: &Value, kind: &str) {
    let Some(arr) = payload.get("data").and_then(|d| d.as_array()) else {
        return;
    };
    for item in arr {
        let Some(id) = item
            .get("id")
            .or_else(|| item.get("name"))
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        data.push(json!({"id": id, "architecture": {"output_modalities": [kind]}}));
    }
}

/// Vérifie que le fournisseur répond réellement sur l'endpoint de chat (et pas seulement sur
/// `/models`, qui peut lister des modèles alors que l'inférence est en panne).
async fn probe_chat(p: &Provider) -> Result<(), String> {
    if !provider_can_chat(p) {
        return Ok(());
    }
    let messages = json!([{"role": "user", "content": "Réponds exactement: pong"}]);
    if p.kind == "ollama" {
        let url = format!("{}/api/chat", norm_base(&p.base_url));
        let body = json!({
            "model": p.chat_model,
            "messages": messages,
            "stream": false,
            "options": {"num_ctx": 2048, "num_predict": 8}
        });
        let resp = tokio::time::timeout(
            std::time::Duration::from_secs(60),
            http_timeout(60).post(&url).json(&body).send(),
        )
        .await
        .map_err(|_| "délai dépassé (60 s)".to_string())?
        .map_err(|e| short(&e.to_string(), 140))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let msg = serde_json::from_str::<Value>(&text)
                .map(|v| err_text(&v))
                .unwrap_or_else(|_| short(&text, 160));
            return Err(format!("HTTP {} : {}", status.as_u16(), msg));
        }
        return Ok(());
    }
    let url = format!("{}/chat/completions", norm_base(&p.base_url));
    let body = json!({"model": p.chat_model, "messages": messages, "stream": false});
    let mut rb = http_timeout(25).post(&url).json(&body);
    if !p.api_key.is_empty() {
        rb = rb.bearer_auth(&p.api_key);
    }
    let resp = tokio::time::timeout(std::time::Duration::from_secs(25), rb.send())
        .await
        .map_err(|_| "délai dépassé (25 s)".to_string())?
        .map_err(|e| short(&e.to_string(), 140))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let msg = serde_json::from_str::<Value>(&text)
            .map(|v| err_text(&v))
            .unwrap_or_else(|_| short(&text, 160));
        return Err(format!("HTTP {} : {}", status.as_u16(), msg));
    }
    Ok(())
}

fn model_available(kind: &str, names: &[String], wanted: &str) -> bool {
    if kind == "ollama" {
        names.iter().any(|n| {
            n.eq_ignore_ascii_case(wanted)
                || n.eq_ignore_ascii_case(&format!("{}:latest", wanted))
                || n.split(':').next() == Some(wanted)
        })
    } else {
        names
            .iter()
            .any(|n| n == wanted || n.eq_ignore_ascii_case(wanted))
    }
}

pub async fn test_provider(p: &Provider) -> ProviderCheck {
    let started = std::time::Instant::now();
    if norm_base(&p.base_url).is_empty() {
        return ProviderCheck {
            ok: false,
            latency_ms: None,
            error: Some("URL de base manquante".into()),
            models: None,
            models_error: Some("URL de base manquante".into()),
        };
    }
    let det = match detect_models(p).await {
        Ok(d) => d,
        Err(e) => {
            return ProviderCheck {
                ok: false,
                latency_ms: None,
                error: Some(e.clone()),
                models: None,
                models_error: Some(e),
            }
        }
    };
    let latency = Some(started.elapsed().as_millis() as i64);
    let names: Vec<String> = det["models"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let mut missing = Vec::new();
    if !p.force_models {
        for (label, model) in [
            ("chat", p.chat_model.as_str()),
            ("image", p.image_model.as_str()),
            ("video", p.video_model.as_str()),
        ] {
            let wanted = model.trim();
            if wanted.is_empty() {
                continue;
            }
            if !model_available(&p.kind, &names, wanted) {
                missing.push(format!("{label} « {wanted} »"));
            }
        }
    }
    if !missing.is_empty() {
        let hint = if p.kind == "ollama" {
            format!(
                "Modèle(s) absent(s) d'Ollama : {}. Téléchargez-le ou choisissez un modèle détecté (disponibles : {}).",
                missing.join(", "),
                if names.is_empty() { "aucun".into() } else { short(&names.join(", "), 220) }
            )
        } else {
            format!(
                "Modèle(s) introuvable(s) dans la liste détectée : {}. Sélectionnez un modèle détecté ou activez « Forcer les modèles ».",
                missing.join(", ")
            )
        };
        return ProviderCheck {
            ok: false,
            latency_ms: latency,
            error: Some(hint),
            models: Some(names),
            models_error: None,
        };
    }
    if let Err(e) = probe_chat(p).await {
        return ProviderCheck {
            ok: false,
            latency_ms: Some(started.elapsed().as_millis() as i64),
            error: Some(format!("Test de chat échoué : {e}")),
            models: Some(names),
            models_error: None,
        };
    }
    ProviderCheck {
        ok: true,
        latency_ms: Some(started.elapsed().as_millis() as i64),
        error: None,
        models: Some(names),
        models_error: None,
    }
}

// ---------------------------------------------------------------- chat

pub struct ChatReply {
    pub text: String,
    pub provider_label: String,
    pub model: String,
}

fn openai_content_text(v: &Value) -> String {
    let content = v
        .pointer("/choices/0/message/content")
        .cloned()
        .unwrap_or(Value::Null);
    if let Some(s) = content.as_str() {
        s.trim().to_string()
    } else if let Some(arr) = content.as_array() {
        arr.iter()
            .filter_map(|x| x.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string()
    } else {
        String::new()
    }
}

async fn chat_stream_ollama(
    p: &Provider,
    model: &str,
    messages: &[Value],
    on_delta: &(dyn Fn(&str) + Send + Sync),
) -> Result<String, String> {
    use futures_util::StreamExt;
    let url = format!("{}/api/chat", norm_base(&p.base_url));
    let body = json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "options": {"num_ctx": 16_384}
    });
    let resp = tokio::time::timeout(
        std::time::Duration::from_secs(90),
        http_timeout(300).post(&url).json(&body).send(),
    )
    .await
    .map_err(|_| format!("{} : délai d'attente dépassé avant réponse (90 s)", p.label))?
    .map_err(|e| format!("{} : {}", p.label, short(&e.to_string(), 140)))?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        let msg = serde_json::from_str::<Value>(&text)
            .map(|v| err_text(&v))
            .unwrap_or_else(|_| short(&text, 200));
        return Err(format!("{} ({}) : {}", p.label, status.as_u16(), msg));
    }
    let mut content = String::new();
    let mut calls = Vec::new();
    let mut buf = String::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("{} : flux interrompu ({e})", p.label))?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(pos) = buf.find('\n') {
            let line: String = buf.drain(..=pos).collect();
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(line) {
                if let Some(err) = v.get("error") {
                    return Err(format!(
                        "{} : {}",
                        p.label,
                        err_text(&v.get("error").cloned().unwrap_or(Value::Null)).replace('"', "")
                    ));
                }
                if let Some(delta) =
                    crate::agent_llm::ollama_stream_line(&v, &mut content, &mut calls)
                {
                    on_delta(&delta);
                }
            }
        }
    }
    let tail = buf.trim();
    if !tail.is_empty() {
        if let Ok(v) = serde_json::from_str::<Value>(tail) {
            if let Some(delta) = crate::agent_llm::ollama_stream_line(&v, &mut content, &mut calls)
            {
                on_delta(&delta);
            }
        }
    }
    let out = content.trim().to_string();
    if out.is_empty() {
        Err(format!("{} : réponse vide", p.label))
    } else {
        Ok(out)
    }
}

async fn chat_stream_openai(
    p: &Provider,
    model: &str,
    messages: &[Value],
    on_delta: &(dyn Fn(&str) + Send + Sync),
) -> Result<String, String> {
    use futures_util::StreamExt;
    let url = format!("{}/chat/completions", norm_base(&p.base_url));
    let body = json!({"model": model, "messages": messages, "stream": true});
    let mut rb = http_timeout(90).post(&url).json(&body);
    if !p.api_key.is_empty() {
        rb = rb.bearer_auth(&p.api_key);
    }
    let resp = tokio::time::timeout(std::time::Duration::from_secs(25), rb.send())
        .await
        .map_err(|_| format!("{} : délai d'attente dépassé avant réponse (25 s)", p.label))?
        .map_err(|e| format!("{} : {}", p.label, short(&e.to_string(), 140)))?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        let msg = serde_json::from_str::<Value>(&text)
            .map(|v| err_text(&v))
            .unwrap_or_else(|_| short(&text, 200));
        return Err(format!("{} ({}) : {}", p.label, status.as_u16(), msg));
    }
    let mut content = String::new();
    let mut calls = std::collections::BTreeMap::new();
    let mut buf = String::new();
    let mut saw_sse = false;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("{} : flux interrompu ({e})", p.label))?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(pos) = buf.find('\n') {
            let line: String = buf.drain(..=pos).collect();
            let line = line.trim();
            if let Some(data) = line.strip_prefix("data:") {
                let data = data.trim();
                if data.is_empty() || data == "[DONE]" {
                    continue;
                }
                saw_sse = true;
                if let Ok(v) = serde_json::from_str::<Value>(data) {
                    if let Some(err) = v.get("error") {
                        return Err(format!(
                            "{} : {}",
                            p.label,
                            err.get("message")
                                .and_then(|m| m.as_str())
                                .unwrap_or("erreur de flux")
                        ));
                    }
                    if let Some(delta) =
                        crate::agent_llm::openai_stream_chunk(&v, &mut content, &mut calls)
                    {
                        on_delta(&delta);
                    }
                }
            }
        }
    }
    if !saw_sse {
        let full: Value = serde_json::from_str(buf.trim())
            .map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
        let out = openai_content_text(&full);
        if !out.is_empty() {
            on_delta(&out);
        }
        return if out.is_empty() {
            Err(format!("{} : réponse vide", p.label))
        } else {
            Ok(out)
        };
    }
    let out = content.trim().to_string();
    if out.is_empty() {
        Err(format!("{} : réponse vide", p.label))
    } else {
        Ok(out)
    }
}

pub fn chat_order(providers: &[Provider]) -> Vec<&Provider> {
    let mut list: Vec<&Provider> = providers.iter().filter(|p| provider_can_chat(p)).collect();
    list.sort_by_key(|p| match p.kind.as_str() {
        "ollama" => 0,
        "openrouter" => 1,
        "openai" => 2,
        _ => 3,
    });
    list
}

/// Construit la liste ordonnée des candidats chat avec le modèle à utiliser.
/// - choix explicite (`provider_id` non vide) : uniquement ce fournisseur, avec le modèle demandé
///   (ou son modèle par défaut) — aucune substitution silencieuse ;
/// - sinon : chaîne local-first historique (`chat_order`), chacun avec son modèle par défaut.
fn chat_plan<'a>(
    providers: &'a [Provider],
    provider_id: Option<&str>,
    model: Option<&str>,
) -> Vec<(&'a Provider, String)> {
    let explicit = provider_id.map(str::trim).filter(|s| !s.is_empty());
    if let Some(pid) = explicit {
        return providers
            .iter()
            .find(|p| p.id == pid && provider_can_chat(p))
            .map(|p| {
                let m = model
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(p.chat_model.as_str())
                    .to_string();
                vec![(p, m)]
            })
            .unwrap_or_default();
    }
    chat_order(providers)
        .into_iter()
        .map(|p| (p, p.chat_model.clone()))
        .collect()
}

pub async fn chat_completion_with(
    providers: &[Provider],
    messages: &[Value],
    provider_id: Option<&str>,
    model: Option<&str>,
    on_delta: Option<&(dyn Fn(&str) + Send + Sync)>,
) -> Result<ChatReply, String> {
    let explicit = provider_id.map(str::trim).filter(|s| !s.is_empty());
    let plan = chat_plan(providers, provider_id, model);
    if plan.is_empty() {
        return Err(if explicit.is_some() {
            "Le fournisseur de chat choisi est introuvable ou désactivé — vérifiez Fournisseurs."
                .into()
        } else {
            "Aucun fournisseur de chat configuré — ouvrez Fournisseurs pour en ajouter un.".into()
        });
    }
    let noop = |_: &str| {};
    let cb: &(dyn Fn(&str) + Send + Sync) = on_delta.unwrap_or(&noop);
    let mut errors = Vec::new();
    for (p, model) in plan {
        let r = if p.kind == "ollama" {
            chat_stream_ollama(p, &model, messages, cb).await
        } else {
            chat_stream_openai(p, &model, messages, cb).await
        };
        match r {
            Ok(text) => {
                return Ok(ChatReply {
                    text,
                    provider_label: p.label.clone(),
                    model,
                })
            }
            Err(e) => errors.push(e),
        }
    }
    Err(format!(
        "Aucun fournisseur n'a pu répondre : {}",
        errors.join(" · ")
    ))
}

pub async fn chat_completion(providers: &[Provider], messages: &[Value]) -> Result<String, String> {
    chat_completion_with(providers, messages, None, None, None)
        .await
        .map(|r| r.text)
}

// ---------------------------------------------------------------- image

fn decode_data_url(url: &str) -> Option<(Vec<u8>, String)> {
    if let Some(rest) = url.strip_prefix("data:") {
        let (meta, data) = rest.split_once(',')?;
        let mime = meta.split(';').next().unwrap_or("image/jpeg").to_string();
        let bytes = if meta.contains(";base64") {
            base64::engine::general_purpose::STANDARD
                .decode(data.trim())
                .ok()?
        } else {
            data.as_bytes().to_vec()
        };
        return Some((bytes, mime));
    }
    None
}

enum ImagesApiImage {
    Bytes(Vec<u8>),
    Url(String),
}

fn parse_images_api_response(v: &Value) -> Result<ImagesApiImage, String> {
    let first = v
        .pointer("/data/0")
        .filter(|x| x.is_object())
        .ok_or("aucune image reçue")?;
    if let Some(b64) = first
        .get("b64_json")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some((bytes, _)) = decode_data_url(b64) {
            return Ok(ImagesApiImage::Bytes(bytes));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|_| "image base64 invalide")?;
        if bytes.is_empty() {
            return Err("image vide".into());
        }
        return Ok(ImagesApiImage::Bytes(bytes));
    }
    if let Some(url) = first
        .get("url")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(ImagesApiImage::Url(url.to_string()));
    }
    Err("aucune image reçue".into())
}

fn image_data_url(mime: &str, bytes: &[u8]) -> String {
    format!(
        "data:{};base64,{}",
        mime,
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

async fn download_image_url(url: &str) -> Result<Vec<u8>, String> {
    if let Some((bytes, _mime)) = decode_data_url(url) {
        return Ok(bytes);
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        let r = http_timeout(120).get(url).send().await.map_err(|e| {
            format!(
                "Téléchargement de l'image impossible : {}",
                short(&e.to_string(), 140)
            )
        })?;
        if !r.status().is_success() {
            return Err(format!(
                "Téléchargement de l'image impossible ({})",
                r.status().as_u16()
            ));
        }
        let b = r.bytes().await.map_err(|e| {
            format!(
                "Téléchargement de l'image impossible : {}",
                short(&e.to_string(), 140)
            )
        })?;
        return Ok(b.to_vec());
    }
    Err("Format d'image inconnu".into())
}

/// Appelle l'API Images unifiée d'OpenRouter (`POST /images`) : indispensable pour les modèles
/// image-only (ex. `meta/muse-image-2`) refusés sur `/chat/completions`.
async fn generate_image_openrouter_images(
    p: &Provider,
    prompt: &str,
    refs: &[(String, Vec<u8>)],
) -> Result<Vec<u8>, String> {
    let url = format!("{}/images", norm_base(&p.base_url));
    let mut body = json!({"model": p.image_model, "prompt": prompt});
    if !refs.is_empty() {
        let references: Vec<Value> = refs
            .iter()
            .map(|(mime, bytes)| {
                json!({"type": "image_url", "image_url": {"url": image_data_url(mime, bytes)}})
            })
            .collect();
        body["input_references"] = json!(references);
    }
    let resp = http_timeout(300)
        .post(&url)
        .bearer_auth(&p.api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("{} : {}", p.label, short(&e.to_string(), 160)))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let msg = serde_json::from_str::<Value>(&text)
            .map(|v| err_text(&v))
            .unwrap_or_else(|_| short(&text, 200));
        return Err(format!("{} ({}) : {}", p.label, status.as_u16(), msg));
    }
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
    match parse_images_api_response(&v).map_err(|e| format!("{} : {}", p.label, e))? {
        ImagesApiImage::Bytes(bytes) => Ok(bytes),
        ImagesApiImage::Url(url) => download_image_url(&url).await,
    }
}

async fn generate_image_chat(
    p: &Provider,
    prompt: &str,
    refs: &[(String, Vec<u8>)],
) -> Result<Vec<u8>, String> {
    let url = format!("{}/chat/completions", norm_base(&p.base_url));
    let content = if refs.is_empty() {
        json!(prompt)
    } else {
        let mut parts = vec![json!({"type": "text", "text": prompt})];
        for (mime, bytes) in refs {
            parts.push(
                json!({"type": "image_url", "image_url": {"url": image_data_url(mime, bytes)}}),
            );
        }
        Value::Array(parts)
    };
    let body = json!({
        "model": p.image_model,
        "messages": [{"role": "user", "content": content}],
        "modalities": ["image", "text"]
    });
    let resp = http_timeout(300)
        .post(&url)
        .bearer_auth(&p.api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("{} : {}", p.label, short(&e.to_string(), 160)))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let msg = serde_json::from_str::<Value>(&text)
            .map(|v| err_text(&v))
            .unwrap_or_else(|_| short(&text, 200));
        return Err(format!("{} ({}) : {}", p.label, status.as_u16(), msg));
    }
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
    let msg = v
        .pointer("/choices/0/message")
        .cloned()
        .unwrap_or(Value::Null);
    // Images may come as message.images[].image_url.url (OpenRouter) or inline content parts.
    let mut urls: Vec<String> = Vec::new();
    if let Some(arr) = msg.get("images").and_then(|x| x.as_array()) {
        for it in arr {
            if let Some(u) = it.pointer("/image_url/url").and_then(|x| x.as_str()) {
                urls.push(u.to_string());
            } else if let Some(u) = it.get("url").and_then(|x| x.as_str()) {
                urls.push(u.to_string());
            }
        }
    }
    if urls.is_empty() {
        if let Some(arr) = msg.get("content").and_then(|x| x.as_array()) {
            for it in arr {
                if let Some(u) = it.pointer("/image_url/url").and_then(|x| x.as_str()) {
                    urls.push(u.to_string());
                }
            }
        }
    }
    let Some(first) = urls.first() else {
        return Err(format!(
            "{} : aucune image reçue ({}).",
            p.label,
            short(
                &msg.get("content").and_then(|c| c.as_str()).unwrap_or(""),
                160
            )
        ));
    };
    download_image_url(first).await
}

/// Génère une image : API Images unifiée pour OpenRouter (avec repli `/chat/completions` pour
/// les modèles qui n'exposent que cette voie), chat/completions classique sinon.
pub async fn generate_image(
    p: &Provider,
    prompt: &str,
    refs: &[(String, Vec<u8>)],
) -> Result<Vec<u8>, String> {
    if p.kind == "openrouter" {
        return match generate_image_openrouter_images(p, prompt, refs).await {
            Ok(bytes) => Ok(bytes),
            Err(images_err) => match generate_image_chat(p, prompt, refs).await {
                Ok(bytes) => Ok(bytes),
                Err(chat_err) => Err(format!(
                    "{} | {}",
                    short(&images_err, 220),
                    short(&chat_err, 220)
                )),
            },
        };
    }
    generate_image_chat(p, prompt, refs).await
}

// ---------------------------------------------------------------- video

pub struct VideoRequest<'a> {
    pub prompt: &'a str,
    pub duration_s: i32,
    pub resolution: &'a str,
    pub aspect: &'a str,
    pub refs: &'a [(String, Vec<u8>)],
    pub task: Option<&'a str>,
    pub previous_job_id: Option<&'a str>,
}

/// Submits a video generation (or extension) job and polls until the MP4 bytes are downloaded.
/// Returns (video bytes, OpenRouter video job id).
pub async fn generate_video(
    p: &Provider,
    req: &VideoRequest<'_>,
) -> Result<(Vec<u8>, String), String> {
    let base = norm_base(&p.base_url);
    let mut body = json!({
        "model": p.video_model,
        "prompt": req.prompt,
        "duration": req.duration_s
    });
    if let Some(task) = req.task {
        body["task"] = json!(task);
    }
    if let Some(prev) = req.previous_job_id {
        body["previous_job_id"] = json!(prev);
    }
    let mut ref_data_url: Option<String> = None;
    if req.task.is_none() {
        body["resolution"] = json!(req.resolution);
        body["aspect_ratio"] = json!(req.aspect);
        if let Some((mime, bytes)) = req.refs.first() {
            let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
            let url = format!("data:{};base64,{}", mime, b64);
            ref_data_url = Some(url.clone());
            body["frame_images"] = json!([{
                "type": "image_url",
                "image_url": {"url": url},
                "frame_type": "first_frame"
            }]);
        }
    }
    let mut submit = http_timeout(60)
        .post(format!("{}/videos", base))
        .bearer_auth(&p.api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("{} : {}", p.label, short(&e.to_string(), 160)))?;
    let mut st = submit.status();
    let mut text = submit.text().await.unwrap_or_default();
    if !(st.is_success()) && req.task.is_none() && ref_data_url.is_some() {
        // Some models (e.g. meta/muse-video-2) do not accept frame_images: retry as a reference-to-video request.
        if let Some(url) = ref_data_url.clone() {
            let mut body2 = body.clone();
            if let Some(o) = body2.as_object_mut() {
                o.remove("frame_images");
                o.insert(
                    "input_references".into(),
                    json!([{"type": "image_url", "image_url": {"url": url}}]),
                );
            }
            if let Ok(r2) = http_timeout(60)
                .post(format!("{}/videos", base))
                .bearer_auth(&p.api_key)
                .json(&body2)
                .send()
                .await
            {
                if r2.status().is_success() {
                    submit = r2;
                    st = submit.status();
                    text = submit.text().await.unwrap_or_default();
                }
            }
        }
    }
    if !(st.is_success()) {
        let msg = serde_json::from_str::<Value>(&text)
            .map(|v| err_text(&v))
            .unwrap_or_else(|_| short(&text, 200));
        return Err(format!("{} ({}) : {}", p.label, st.as_u16(), msg));
    }
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
    let job_id = v
        .get("id")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if job_id.is_empty() {
        return Err(format!(
            "{} : identifiant de génération vidéo manquant",
            p.label
        ));
    }
    let mut poll_url = v
        .get("polling_url")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{}/videos/{}", base, job_id));
    if poll_url.starts_with('/') {
        poll_url = format!("https://openrouter.ai{}", poll_url);
    }
    for _ in 0..180 {
        tokio::time::sleep(Duration::from_secs(4)).await;
        let resp = http_timeout(30)
            .get(&poll_url)
            .bearer_auth(&p.api_key)
            .send()
            .await
            .map_err(|e| {
                format!(
                    "{} : suivi vidéo impossible ({})",
                    p.label,
                    short(&e.to_string(), 120)
                )
            })?;
        let s: Value = resp.json().await.unwrap_or(json!({}));
        let status = s.get("status").and_then(|x| x.as_str()).unwrap_or("");
        if status == "completed" {
            let content_url = format!("{}/videos/{}/content", base, job_id);
            let r = http_timeout(180)
                .get(&content_url)
                .bearer_auth(&p.api_key)
                .send()
                .await
                .map_err(|e| {
                    format!(
                        "Téléchargement de la vidéo impossible : {}",
                        short(&e.to_string(), 140)
                    )
                })?;
            if !r.status().is_success() {
                if let Some(u) = s
                    .get("unsigned_urls")
                    .and_then(|u| u.as_array())
                    .and_then(|a| a.first())
                    .and_then(|x| x.as_str())
                {
                    let r2 = http_timeout(180)
                        .get(u)
                        .bearer_auth(&p.api_key)
                        .send()
                        .await
                        .map_err(|e| {
                            format!(
                                "Téléchargement de la vidéo impossible : {}",
                                short(&e.to_string(), 140)
                            )
                        })?;
                    if !r2.status().is_success() {
                        return Err(format!(
                            "Téléchargement de la vidéo impossible ({})",
                            r2.status().as_u16()
                        ));
                    }
                    let b = r2.bytes().await.map_err(|e| e.to_string())?;
                    return Ok((b.to_vec(), job_id));
                }
                return Err(format!(
                    "Téléchargement de la vidéo impossible ({})",
                    r.status().as_u16()
                ));
            }
            let b = r.bytes().await.map_err(|e| {
                format!(
                    "Téléchargement de la vidéo impossible : {}",
                    short(&e.to_string(), 140)
                )
            })?;
            return Ok((b.to_vec(), job_id));
        }
        if status == "failed" || status == "cancelled" || status == "expired" {
            return Err(format!(
                "{} : génération vidéo échouée — {}",
                p.label,
                err_text(&s)
            ));
        }
    }
    Err(format!("{} : la génération vidéo a expiré", p.label))
}

// ---------------------------------------------------------------- task helpers

fn task_of_job(db: &mut Db, job_id: &str) -> Option<usize> {
    for (i, t) in db.tasks.iter().enumerate() {
        if t.job_id.as_deref() == Some(job_id) {
            return Some(i);
        }
        if let Some(turns) = db.task_turns.get(&t.code) {
            if turns.iter().any(|tr| tr.job_id.as_deref() == Some(job_id)) {
                return Some(i);
            }
        }
    }
    None
}

fn add_task_event(db: &mut Db, task_seq: i64, kind: &str, data: Value) {
    db.next_task_event_id += 1;
    let ev = TaskEventRec {
        id: db.next_task_event_id,
        task_seq,
        at: now_ms(),
        kind: kind.to_string(),
        data,
    };
    db.task_events.push(ev);
}

fn mark_task_started(db: &mut Db, job: &Job, events: &mut Vec<EventItem>) {
    let Some(idx) = task_of_job(db, &job.id) else {
        return;
    };
    let now = now_ms();
    let code = db.tasks[idx].code.clone();
    let seq = db.tasks[idx].seq;
    db.tasks[idx].state = "running".into();
    if db.tasks[idx].started_at.is_none() {
        db.tasks[idx].started_at = Some(now);
    }
    db.tasks[idx].updated_at = now;
    db.tasks[idx].job_id = Some(job.id.clone());
    let rev = db.rev + 1;
    db.tasks[idx].rev = rev;
    if let Some(turns) = db.task_turns.get_mut(&code) {
        for tr in turns.iter_mut() {
            if tr.job_id.as_deref() == Some(job.id.as_str()) {
                tr.state = "running".into();
                if tr.started_at.is_none() {
                    tr.started_at = Some(now);
                }
            }
        }
    }
    let task = db.tasks[idx].clone();
    add_task_event(db, seq, "started", json!({}));
    emit(
        db,
        events,
        "task",
        serde_json::to_value(&task).unwrap_or(json!({})),
    );
}

fn finish_task(db: &mut Db, job: &Job, ok: bool, error: Option<&str>, events: &mut Vec<EventItem>) {
    let Some(idx) = task_of_job(db, &job.id) else {
        return;
    };
    let now = now_ms();
    let code = db.tasks[idx].code.clone();
    let seq = db.tasks[idx].seq;
    db.tasks[idx].state = if ok { "done".into() } else { "failed".into() };
    db.tasks[idx].ended_at = Some(now);
    db.tasks[idx].updated_at = now;
    db.tasks[idx].error = error.map(|e| e.to_string());
    db.tasks[idx].note = None;
    let rev = db.rev + 1;
    db.tasks[idx].rev = rev;
    if let Some(turns) = db.task_turns.get_mut(&code) {
        for tr in turns.iter_mut() {
            if tr.job_id.as_deref() == Some(job.id.as_str()) {
                tr.state = if ok { "done".into() } else { "failed".into() };
                tr.ended_at = Some(now);
                tr.error = error.map(|e| e.to_string());
            }
        }
    }
    let task = db.tasks[idx].clone();
    if ok {
        add_task_event(db, seq, "answered", json!({"files": 0}));
    } else {
        add_task_event(db, seq, "failed", json!({"reason": error.unwrap_or("")}));
    }
    emit(
        db,
        events,
        "task",
        serde_json::to_value(&task).unwrap_or(json!({})),
    );
}

pub fn desktop_notify(enabled: bool, lang: &str, kind: &str, detail: &str) {
    if !enabled {
        return;
    }
    let (title, body) = if lang == "fr" {
        (
            if kind == "error" {
                "Wroom — échec d'une tâche".to_string()
            } else {
                "Wroom — tâche terminée".to_string()
            },
            short(detail, 120),
        )
    } else {
        (
            if kind == "error" {
                "Wroom — job failed".to_string()
            } else {
                "Wroom — job finished".to_string()
            },
            short(detail, 120),
        )
    };
    std::thread::spawn(move || {
        let _ = notify_rust::Notification::new()
            .summary(&title)
            .body(&body)
            .timeout(notify_rust::Timeout::Milliseconds(6000))
            .show();
    });
}

fn emit_counts(db: &mut Db, events: &mut Vec<EventItem>) {
    let unfinished = db
        .jobs
        .iter()
        .filter(|j| !is_job_terminal(&j.state) && j.state != "needs_review")
        .count() as i64;
    let review = db.jobs.iter().filter(|j| j.state == "needs_review").count() as i64;
    let failed_unseen = db
        .jobs
        .iter()
        .filter(|j| j.state == "failed" && !j.seen)
        .count() as i64;
    emit(
        db,
        events,
        "counts",
        json!({"unfinished": unfinished, "review": review, "failedUnseen": failed_unseen}),
    );
}

// ---------------------------------------------------------------- worker

/// Choisit le prochain travail en file : priorité puis ordre d'arrivée, et une seule tâche active
/// à la fois par conversation (les tours suivants attendent la fin du précédent ; les autres
/// conversations avancent en parallèle dans la limite de la concurrence globale).
pub fn pick_next_queued_index(jobs: &[Job], running: usize, max_conc: usize) -> Option<usize> {
    if running >= max_conc {
        return None;
    }
    let mut best: Option<(i64, i64, usize)> = None;
    for (i, j) in jobs.iter().enumerate() {
        if j.state != "queued" {
            continue;
        }
        if let Some(cid) = j.conversation_id.as_deref() {
            let blocked = jobs.iter().any(|o| {
                o.id != j.id
                    && o.kind == "chat"
                    && o.conversation_id.as_deref() == Some(cid)
                    && o.seq < j.seq
                    && !is_job_terminal(&o.state)
            });
            if blocked {
                continue;
            }
        }
        if best
            .map(|(bp, bs, _)| (j.priority > bp) || (j.priority == bp && j.seq < bs))
            .unwrap_or(true)
        {
            best = Some((j.priority, j.seq, i));
        }
    }
    best.map(|(_, _, i)| i)
}

pub fn spawn_worker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(700)).await;
            let state = app.state::<AppState>();
            let mut picked: Option<(Job, Vec<Provider>)> = None;
            let mut out_events: Vec<EventItem> = Vec::new();
            {
                let mut db = state.db.lock().await;
                let running = db.jobs.iter().filter(|j| is_job_running(&j.state)).count();
                let max_conc = db.settings.global_concurrency.clamp(1, 8) as usize;
                if let Some(i) = pick_next_queued_index(&db.jobs, running, max_conc) {
                    let now = now_ms();
                    db.jobs[i].state = "generating".into();
                    db.jobs[i].started_at = Some(now);
                    db.jobs[i].updated_at = now;
                    db.jobs[i].attempt_no += 1;
                    let rev = db.bump();
                    db.jobs[i].rev = rev;
                    let job = db.jobs[i].clone();
                    let providers = db.providers.clone();
                    emit(
                        &mut db,
                        &mut out_events,
                        "job",
                        serde_json::to_value(&job).unwrap_or(json!({})),
                    );
                    mark_task_started(&mut db, &job, &mut out_events);
                    save_db(&state.paths, &db);
                    picked = Some((job, providers));
                }
            }
            if !out_events.is_empty() {
                let _ = app.emit("muse:events", &out_events);
            }
            if let Some((job, providers)) = picked {
                let app2 = app.clone();
                let paths = state.paths.clone();
                tokio::spawn(async move {
                    process_job(app2, paths, job, providers).await;
                });
            }
        }
    });
}

async fn gather_refs(app: &AppHandle, job: &Job) -> Vec<(String, Vec<u8>)> {
    if job.reference_ids.is_empty() {
        return Vec::new();
    }
    let state = app.state::<AppState>();
    let mut out = Vec::new();
    for rid in &job.reference_ids {
        let meta = {
            let db = state.db.lock().await;
            db.refs
                .iter()
                .find(|r| &r.id == rid)
                .map(|r| (r.path.clone(), r.mime.clone()))
        };
        if let Some((path, mime)) = meta {
            if let Ok(bytes) = fs::read(&path) {
                out.push((mime, bytes));
            }
        }
    }
    out
}

async fn build_chat_messages(app: &AppHandle, job: &Job) -> Vec<Value> {
    let mut messages: Vec<Value> = Vec::new();
    if let Some(sys) = &job.system_prompt {
        if !sys.trim().is_empty() {
            messages.push(json!({"role": "system", "content": sys}));
        }
    }
    // Conversation history: earlier completed chat jobs in the same conversation.
    if let Some(cid) = &job.conversation_id {
        let history: Vec<(String, Option<String>)> = {
            let state = app.state::<AppState>();
            let db = state.db.lock().await;
            db.jobs
                .iter()
                .filter(|j| {
                    j.kind == "chat"
                        && j.conversation_id.as_deref() == Some(cid.as_str())
                        && j.seq < job.seq
                        && j.state == "completed"
                })
                .map(|j| (j.prompt.clone(), j.result_text.clone()))
                .collect()
        };
        for (q, a) in history {
            messages.push(json!({"role": "user", "content": q}));
            if let Some(ans) = a {
                messages.push(json!({"role": "assistant", "content": ans}));
            }
        }
    }
    messages.push(json!({"role": "user", "content": job.prompt}));
    messages
}

async fn process_video(
    app: &AppHandle,
    paths: &AppPaths,
    job: &Job,
    providers: &[Provider],
) -> Result<ProcessOutcome, String> {
    let Some(p) = providers.iter().find(|p| provider_can_video(p)).cloned() else {
        return Err(
            "Aucun fournisseur vidéo configuré — renseignez un modèle vidéo et une clé API dans Fournisseurs."
                .into(),
        );
    };
    if job.operation == "extend" {
        let (source_path, prev_job, prev_model) = {
            let state = app.state::<AppState>();
            let db = state.db.lock().await;
            let src_id = job.source_asset_id.clone().unwrap_or_default();
            let Some(asset) = db.assets.iter().find(|a| a.id == src_id) else {
                return Err("Vidéo source introuvable.".into());
            };
            let src_job = db.jobs.iter().find(|j| j.id == asset.job_id).cloned();
            (
                asset.path.clone(),
                src_job.as_ref().and_then(|j| j.remote_ref.clone()),
                src_job.as_ref().and_then(|j| j.remote_model.clone()),
            )
        };
        let Some(prev_id) = prev_job else {
            return Err(
                "Cette vidéo ne peut pas être étendue : elle n'a pas été générée via OpenRouter."
                    .into(),
            );
        };
        let model = prev_model.unwrap_or_else(|| p.video_model.clone());
        let mut p2 = p.clone();
        p2.video_model = model.clone();
        let duration = job.video_duration_s.unwrap_or(4).clamp(2, 30) as i32;
        let prompt = if job
            .directive
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
        {
            job.directive.clone().unwrap_or_default()
        } else {
            "Continue naturellement la vidéo : même style, même sujet, mouvement fluide."
                .to_string()
        };
        let (seg_bytes, new_job_id) = generate_video(
            &p2,
            &VideoRequest {
                prompt: &prompt,
                duration_s: duration,
                resolution: "720p",
                aspect: "16:9",
                refs: &[],
                task: Some("extend"),
                previous_job_id: Some(&prev_id),
            },
        )
        .await?;
        let src_ms = probe_duration_ms(Path::new(&source_path));
        let tmp_dir = paths.data_dir.join("tmp");
        let _ = fs::create_dir_all(&tmp_dir);
        let seg_path = tmp_dir.join(format!("seg-{}.mp4", job.id));
        let out_path = tmp_dir.join(format!("ext-{}.mp4", job.id));
        let _ = fs::write(&seg_path, &seg_bytes);
        let seg_ms = probe_duration_ms(&seg_path);
        let need_concat = match (src_ms, seg_ms) {
            (Some(s), Some(g)) => g < s + (duration as i64) * 700 - 500,
            _ => false,
        };
        let final_bytes = if need_concat {
            match concat_videos(Path::new(&source_path), &seg_path, &out_path) {
                Ok(()) => fs::read(&out_path).unwrap_or_else(|_| seg_bytes.clone()),
                Err(e) => {
                    let _ = fs::remove_file(&seg_path);
                    let _ = fs::remove_file(&out_path);
                    return Err(format!("Assemblage de la vidéo étendue impossible : {}", e));
                }
            }
        } else {
            seg_bytes.clone()
        };
        let _ = fs::remove_file(&seg_path);
        let _ = fs::remove_file(&out_path);
        return Ok(ProcessOutcome::Video {
            bytes: final_bytes,
            remote_job_id: new_job_id,
            remote_model: model,
        });
    }
    let refs = if job.mode == "reference" {
        gather_refs(app, job).await
    } else {
        Vec::new()
    };
    let duration = job.video_duration_s.unwrap_or(5).clamp(4, 30) as i32;
    let resolution = job
        .video_resolution
        .clone()
        .unwrap_or_else(|| "720p".into());
    let aspect = job.video_aspect.clone().unwrap_or_else(|| "16:9".into());
    let model = p.video_model.clone();
    let (bytes, job_id) = generate_video(
        &p,
        &VideoRequest {
            prompt: &job.prompt,
            duration_s: duration,
            resolution: &resolution,
            aspect: &aspect,
            refs: &refs,
            task: None,
            previous_job_id: None,
        },
    )
    .await?;
    Ok(ProcessOutcome::Video {
        bytes,
        remote_job_id: job_id,
        remote_model: model,
    })
}

/// Mémorise automatiquement les préférences personnelles exprimées simplement en discussion
/// (« j'aime… », « je préfère… », « je suis allergique… », « mon budget… »).
fn remember_chat_preference(store: &crate::agent_db::AgentStore, prompt: &str) {
    if prompt.contains('?') || prompt.chars().count() > 320 {
        return;
    }
    let folded = crate::agent_tools::fold_text(prompt);
    let triggers = [
        "j aime",
        "j adore",
        "je prefere",
        "je suis allergique",
        "je ne mange pas",
        "je ne bois pas",
        "je suis vegetarien",
        "je suis vegetarienne",
        "je suis vegan",
        "mon budget",
        "j habite",
        "je vis a",
        "je travaille a",
    ];
    if !triggers.iter().any(|t| folded.contains(t)) {
        return;
    }
    let line = crate::sandbox::truncate_chars(
        &prompt.split_whitespace().collect::<Vec<_>>().join(" "),
        200,
    );
    let current = store.kv_get("userPreferences").unwrap_or_default();
    if current.to_lowercase().contains(&line.to_lowercase()) {
        return;
    }
    let mut items: Vec<String> = current
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim().trim_start_matches("- ").to_string())
        .collect();
    items.push(line.trim().to_string());
    while items.len() > 1 && items.iter().map(|x| x.chars().count() + 3).sum::<usize>() > 2000 {
        items.remove(0);
    }
    let next = items
        .iter()
        .map(|x| format!("- {x}"))
        .collect::<Vec<_>>()
        .join("\n");
    let _ = store.kv_set("userPreferences", &next);
}

async fn process_job(app: AppHandle, paths: AppPaths, job: Job, providers: Vec<Provider>) {
    let result: Result<ProcessOutcome, String> = match job.kind.as_str() {
        "chat" => {
            let mut messages = build_chat_messages(&app, &job).await;
            if job.system_prompt.is_some() {
                // Employee task: tool-enabled agent loop (tools, approvals, audit).
                match crate::agent::run_employee_loop(&app, &job, &providers, &messages).await {
                    Ok(text) => Ok(ProcessOutcome::Chat {
                        text,
                        remote_model: None,
                    }),
                    Err(e) => Err(e),
                }
            } else {
                let store = app.state::<AppState>().agent.clone();
                remember_chat_preference(&store, &job.prompt);
                let prefs = store.kv_get("userPreferences").unwrap_or_default();
                let interests = store.kv_get("userInterests").unwrap_or_default();
                if !prefs.trim().is_empty() || !interests.trim().is_empty() {
                    let mut ctx = String::new();
                    if !prefs.trim().is_empty() {
                        ctx.push_str(&format!("Préférences et mémoire personnelle de l'utilisateur (à respecter) :\n{prefs}\n"));
                    }
                    if !interests.trim().is_empty() {
                        ctx.push_str(&format!(
                            "Intérêts et contexte personnel de l'utilisateur :\n{interests}\n"
                        ));
                    }
                    messages.insert(0, json!({"role": "system", "content": ctx}));
                }
                // Demandes locales (« j'ai faim », « un café près de moi ») : injecte de vrais lieux
                // OpenStreetMap autour de la position pour que Discuter/Auto réponde comme un agent.
                let local_context =
                    crate::agent_tools::local_discovery_context(&store, &job.prompt).await;
                let is_local = local_context.is_some();
                if let Some(context) = local_context {
                    messages.insert(0, json!({"role": "system", "content": context}));
                }
                let app_emit = app.clone();
                let job_id = job.id.clone();
                let on_delta = move |delta: &str| {
                    crate::agent::emit_agent(
                        &app_emit,
                        "job.delta",
                        json!({"jobId": job_id, "delta": delta}),
                    );
                };
                let use_tools = !is_local && crate::agent::chat_needs_tools(&job.prompt);
                if use_tools {
                    match crate::agent::run_chat_agent_loop(
                        &app, &job, &providers, &messages, &on_delta,
                    )
                    .await
                    {
                        Ok((text, model)) => Ok(ProcessOutcome::Chat {
                            text,
                            remote_model: Some(model),
                        }),
                        Err(e1) => {
                            // Repli sans outils (modèle sans tool calling, erreur passagère…).
                            match chat_completion_with(
                                &providers,
                                &messages,
                                job.provider_id.as_deref(),
                                job.model.as_deref(),
                                Some(&on_delta),
                            )
                            .await
                            {
                                Ok(reply) => Ok(ProcessOutcome::Chat {
                                    text: reply.text,
                                    remote_model: Some(reply.model),
                                }),
                                Err(e2) => Err(format!("{e1} | sans outils : {e2}")),
                            }
                        }
                    }
                } else {
                    match chat_completion_with(
                        &providers,
                        &messages,
                        job.provider_id.as_deref(),
                        job.model.as_deref(),
                        Some(&on_delta),
                    )
                    .await
                    {
                        Ok(reply) => Ok(ProcessOutcome::Chat {
                            text: reply.text,
                            remote_model: Some(reply.model),
                        }),
                        Err(e) => Err(e),
                    }
                }
            }
        }
        "image" => {
            if job.operation == "extend" {
                Err("L'extension d'image n'est pas prise en charge.".into())
            } else {
                match providers.iter().find(|p| provider_can_image(p)) {
                    None => Err("Aucun fournisseur d'images configuré — ajoutez une clé OpenRouter dans Fournisseurs.".into()),
                    Some(p) => {
                        let refs = gather_refs(&app, &job).await;
                        match generate_image(p, &job.prompt, &refs).await {
                            Ok(bytes) => Ok(ProcessOutcome::Image(bytes)),
                            Err(e) => Err(e),
                        }
                    }
                }
            }
        }
        "video" => process_video(&app, &paths, &job, &providers).await,
        _ => Err("Type de tâche inconnu".into()),
    };

    let state = app.state::<AppState>();
    let mut events: Vec<EventItem> = Vec::new();
    {
        let mut db = state.db.lock().await;
        let now = now_ms();
        let Some(idx) = db.jobs.iter().position(|j| j.id == job.id) else {
            return;
        };
        if db.jobs[idx].state == "cancelled" {
            return;
        }
        match result {
            Ok(ProcessOutcome::Chat { text, remote_model }) => {
                db.jobs[idx].state = "completed".into();
                db.jobs[idx].result_text = Some(text);
                db.jobs[idx].result_text_truncated = false;
                if remote_model.is_some() {
                    db.jobs[idx].remote_model = remote_model;
                }
                db.jobs[idx].completed_at = Some(now);
                db.jobs[idx].updated_at = now;
                let rev = db.rev + 1;
                db.jobs[idx].rev = rev;
                let jc = db.jobs[idx].clone();
                emit(
                    &mut db,
                    &mut events,
                    "job",
                    serde_json::to_value(&jc).unwrap_or(json!({})),
                );
                finish_task(&mut db, &jc, true, None, &mut events);
                emit_counts(&mut db, &mut events);
                let detail = jc.result_text.clone().unwrap_or_else(|| jc.prompt.clone());
                desktop_notify(
                    db.settings.notifications,
                    &db.settings.language,
                    "done",
                    &detail,
                );
            }
            Ok(ProcessOutcome::Image(bytes)) => {
                match save_media(&mut db, &paths, &job, &bytes, "image") {
                    Ok(asset) => {
                        db.jobs[idx].state = "completed".into();
                        db.jobs[idx].completed_at = Some(now);
                        db.jobs[idx].updated_at = now;
                        let rev = db.rev + 1;
                        db.jobs[idx].rev = rev;
                        let jc = db.jobs[idx].clone();
                        let av = crate::jobs::asset_view(&db, &asset);
                        emit(
                            &mut db,
                            &mut events,
                            "job",
                            serde_json::to_value(&jc).unwrap_or(json!({})),
                        );
                        emit(&mut db, &mut events, "asset", av);
                        emit_counts(&mut db, &mut events);
                        desktop_notify(
                            db.settings.notifications,
                            &db.settings.language,
                            "done",
                            &jc.prompt,
                        );
                    }
                    Err(e) => fail_job(&mut db, idx, &e, &mut events),
                }
            }
            Ok(ProcessOutcome::Video {
                bytes,
                remote_job_id,
                remote_model,
            }) => match save_media(&mut db, &paths, &job, &bytes, "video") {
                Ok(asset) => {
                    db.jobs[idx].state = "completed".into();
                    db.jobs[idx].completed_at = Some(now);
                    db.jobs[idx].updated_at = now;
                    db.jobs[idx].remote_ref = Some(remote_job_id);
                    db.jobs[idx].remote_model = Some(remote_model);
                    let rev = db.rev + 1;
                    db.jobs[idx].rev = rev;
                    let jc = db.jobs[idx].clone();
                    let av = crate::jobs::asset_view(&db, &asset);
                    emit(
                        &mut db,
                        &mut events,
                        "job",
                        serde_json::to_value(&jc).unwrap_or(json!({})),
                    );
                    emit(&mut db, &mut events, "asset", av);
                    emit_counts(&mut db, &mut events);
                    if jc.operation == "extend" && jc.chain_id.is_some() {
                        advance_chain(&mut db, &paths, &jc, &asset, &mut events);
                    }
                    desktop_notify(
                        db.settings.notifications,
                        &db.settings.language,
                        "done",
                        &jc.prompt,
                    );
                }
                Err(e) => fail_job(&mut db, idx, &e, &mut events),
            },
            Err(e) => fail_job(&mut db, idx, &e, &mut events),
        }
        save_db(&paths, &db);
    }
    if !events.is_empty() {
        let _ = app.emit("muse:events", &events);
    }
}

enum ProcessOutcome {
    Chat {
        text: String,
        remote_model: Option<String>,
    },
    Image(Vec<u8>),
    Video {
        bytes: Vec<u8>,
        remote_job_id: String,
        remote_model: String,
    },
}

/// Concatenates the source clip and the extension segment with ffmpeg (H.264/AAC 720p).
fn concat_videos(source: &Path, segment: &Path, out: &Path) -> Result<(), String> {
    let run = |with_audio: bool| -> Result<(), String> {
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-y", "-loglevel", "error", "-i"])
            .arg(source)
            .arg("-i")
            .arg(segment);
        let filter = if with_audio {
            "[0:v]scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=24[v0];             [1:v]scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=24[v1];             [0:a]aresample=48000[a0];[1:a]aresample=48000[a1];[v0][a0][v1][a1]concat=n=2:v=1:a=1[v][a]"
        } else {
            "[0:v]scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=24[v0];             [1:v]scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=24[v1];             [v0][v1]concat=n=2:v=1:a=0[v]"
        };
        cmd.args(["-filter_complex", filter, "-map", "[v]"]);
        if with_audio {
            cmd.args(["-map", "[a]"]);
        }
        cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "23"]);
        if with_audio {
            cmd.args(["-c:a", "aac", "-b:a", "160k"]);
        }
        cmd.arg(out);
        let status = cmd.status().map_err(|e| e.to_string())?;
        if status.success() && out.exists() {
            Ok(())
        } else {
            Err(format!("ffmpeg a échoué ({})", status))
        }
    };
    run(true).or_else(|_| run(false))
}

fn chain_prompt(chain: &ExtendChain) -> String {
    if chain.mode == "directive" {
        if let Some(d) = chain.directive.as_deref() {
            if !d.trim().is_empty() {
                return d.to_string();
            }
        }
    }
    "Continue naturellement la vidéo : même style, même sujet, mouvement fluide.".to_string()
}

pub fn chain_segment_seconds(plan: &ChainPlan, current_duration_ms: Option<i64>) -> i64 {
    if plan.kind == "target" {
        let target_ms = plan.value * 1000;
        let cur = current_duration_ms.unwrap_or(0);
        let remaining = (target_ms - cur).max(0);
        let s = (remaining + 999) / 1000;
        s.clamp(4, 10)
    } else {
        4
    }
}

fn advance_chain(
    db: &mut Db,
    paths: &AppPaths,
    job: &Job,
    asset: &Asset,
    events: &mut Vec<EventItem>,
) {
    let Some(cid) = &job.chain_id else { return };
    let Some(ci) = db.chains.iter().position(|c| &c.id == cid) else {
        return;
    };
    let now = now_ms();
    let mut chain = db.chains[ci].clone();
    let step = job.step_index.unwrap_or(chain.steps_done + 1);
    chain.steps_done = chain.steps_done.max(step);
    chain.last_asset_id = Some(asset.id.clone());
    chain.last_duration_ms = asset.duration_ms.or(chain.last_duration_ms);
    chain.updated_at = now;
    let done = match chain.plan.kind.as_str() {
        "target" => {
            (asset.duration_ms.unwrap_or(0) as f64 / 1000.0) >= chain.plan.value as f64
                || chain.steps_done >= chain.max_steps
        }
        _ => chain.steps_done >= chain.plan.value || chain.steps_done >= chain.max_steps,
    };
    if done {
        chain.status = "completed".into();
        chain.reason = None;
        chain.current_job_id = None;
        let rev = db.bump();
        chain.rev = rev;
        db.chains[ci] = chain.clone();
        emit(
            db,
            events,
            "chain",
            serde_json::to_value(&chain).unwrap_or(json!({})),
        );
        return;
    }
    let next_step = chain.steps_done + 1;
    let seg_s = chain_segment_seconds(&chain.plan, asset.duration_ms);
    let prompt = chain_prompt(&chain);
    db.next_job_seq += 1;
    let seq_no = db.next_job_seq;
    let mut j = Job::new(
        seq_no,
        "video",
        "reference",
        &prompt,
        "auto",
        vec![],
        Some(format!("chain:{}:{}", chain.id, next_step)),
        None,
        None,
    );
    j.operation = "extend".into();
    j.chain_id = Some(chain.id.clone());
    j.step_index = Some(next_step);
    j.source_asset_id = Some(asset.id.clone());
    j.extend_mode = Some(chain.mode.clone());
    j.directive = chain.directive.clone();
    j.video_duration_s = Some(seg_s);
    let rev = db.bump();
    j.rev = rev;
    chain.status = "running".into();
    chain.reason = None;
    chain.current_job_id = Some(j.id.clone());
    chain.updated_at = now;
    let revc = db.bump();
    chain.rev = revc;
    db.jobs.push(j.clone());
    db.chains[ci] = chain.clone();
    emit(
        db,
        events,
        "job",
        serde_json::to_value(&j).unwrap_or(json!({})),
    );
    emit(
        db,
        events,
        "chain",
        serde_json::to_value(&chain).unwrap_or(json!({})),
    );
    let _ = paths;
}

fn fail_job(db: &mut Db, idx: usize, message: &str, events: &mut Vec<EventItem>) {
    let now = now_ms();
    db.jobs[idx].state = "failed".into();
    db.jobs[idx].error_class = Some("PROVIDER_ERROR".into());
    db.jobs[idx].error_message = Some(message.to_string());
    db.jobs[idx].completed_at = Some(now);
    db.jobs[idx].updated_at = now;
    let rev = db.rev + 1;
    db.jobs[idx].rev = rev;
    let jc = db.jobs[idx].clone();
    emit(
        db,
        events,
        "job",
        serde_json::to_value(&jc).unwrap_or(json!({})),
    );
    finish_task(db, &jc, false, Some(message), events);
    if let Some(cid) = &jc.chain_id {
        if let Some(ci) = db.chains.iter().position(|c| &c.id == cid) {
            db.chains[ci].status = "stopped".into();
            db.chains[ci].reason = Some(message.to_string());
            db.chains[ci].updated_at = now;
            let rev = db.rev + 1;
            db.chains[ci].rev = rev;
            let ch = serde_json::to_value(&db.chains[ci]).unwrap_or(json!({}));
            emit(db, events, "chain", ch);
        }
    }
    emit_counts(db, events);
    desktop_notify(
        db.settings.notifications,
        &db.settings.language,
        "error",
        message,
    );
}

fn probe_dimensions(path: &Path) -> (i64, i64) {
    let out = match Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
    {
        Ok(o) => o,
        Err(_) => return (0, 0),
    };
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let mut parts = s.split(|c| c == ',' || c == 'x');
    let w = parts
        .next()
        .and_then(|x| x.trim().parse::<i64>().ok())
        .unwrap_or(0);
    let h = parts
        .next()
        .and_then(|x| x.trim().parse::<i64>().ok())
        .unwrap_or(0);
    (w, h)
}

fn probe_duration_ms(path: &Path) -> Option<i64> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .ok()?;
    Some((s * 1000.0) as i64)
}

fn make_video_thumb(path: &Path, thumbs_dir: &Path, asset_id: &str) -> Option<String> {
    let _ = fs::create_dir_all(thumbs_dir);
    let dest = thumbs_dir.join(format!("{}.jpg", asset_id));
    for ss in ["0.5", "0"] {
        let ok = Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-ss", ss, "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-vf", "scale=640:-1"])
            .arg(&dest)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok && dest.exists() {
            return Some(dest.to_string_lossy().to_string());
        }
    }
    None
}

fn save_media(
    db: &mut Db,
    paths: &AppPaths,
    job: &Job,
    bytes: &[u8],
    kind: &str,
) -> Result<Asset, String> {
    if bytes.is_empty() {
        return Err("Fichier généré vide".into());
    }
    let lib = db.settings.library_dir.clone();
    let now = now_ms();
    let now_dt = chrono::Local::now();
    let dir = Path::new(&lib).join(now_dt.format("%Y/%m").to_string());
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Impossible de créer le dossier de bibliothèque : {}", e))?;
    let (ext, mime) = if kind == "video" {
        ("mp4", "video/mp4")
    } else {
        // sniff image type
        if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
            ("png", "image/png")
        } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            ("webp", "image/webp")
        } else {
            ("jpg", "image/jpeg")
        }
    };
    let id = new_id("ast_", 14);
    let fname = format!(
        "{}-{}-{}.{}",
        kind,
        now_dt.format("%Y%m%d-%H%M%S"),
        &id[4..10],
        ext
    );
    let path = dir.join(&fname);
    fs::write(&path, bytes).map_err(|e| format!("Impossible d'enregistrer le fichier : {}", e))?;
    let sha = sha256_hex(bytes);
    let mut manifest = crate::provenance::manifest_for(
        &path,
        &job.prompt,
        kind,
        job.source_asset_id.as_deref(),
        &sha,
    );
    let _ = crate::provenance::sign_manifest_in_place(&mut manifest);
    let _ = crate::provenance::write_sidecar(&path, &manifest);
    let (width, height) = if kind == "image" {
        image::image_dimensions(&path).unwrap_or((0, 0))
    } else {
        let (w, h) = probe_dimensions(&path);
        (w.max(0) as u32, h.max(0) as u32)
    };
    let duration_ms = if kind == "video" {
        probe_duration_ms(&path)
    } else {
        None
    };
    if kind == "video" {
        make_video_thumb(&path, &paths.thumbs_dir, &id);
    }
    let rev = db.bump();
    let asset = Asset {
        id,
        job_id: job.id.clone(),
        batch_id: job.batch_id.clone(),
        path: path.to_string_lossy().to_string(),
        sha256: sha,
        kind: kind.to_string(),
        mime: mime.to_string(),
        width: width as i64,
        height: height as i64,
        duration_ms,
        filename: None,
        bytes: bytes.len() as i64,
        favorite: false,
        trashed_at: None,
        missing: false,
        account_alias: None,
        prompt: job.prompt.clone(),
        site: "muse".into(),
        parent_asset_id: job.source_asset_id.clone(),
        chain_id: job.chain_id.clone(),
        step_index: job.step_index,
        source_status: None,
        source_owner_id: None,
        source_via: None,
        tags: Vec::new(),
        collection_id: None,
        created_at: now,
        rev,
    };
    db.assets.push(asset.clone());
    Ok(asset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn norm_base_trims_slashes() {
        assert_eq!(
            norm_base(" https://openrouter.ai/api/v1/ "),
            "https://openrouter.ai/api/v1"
        );
        assert_eq!(
            norm_base("http://127.0.0.1:11434"),
            "http://127.0.0.1:11434"
        );
    }

    #[test]
    fn short_truncates_with_ellipsis() {
        assert_eq!(short("bonjour", 10), "bonjour");
        assert_eq!(short("bonjour tout le monde", 5), "bonjo…");
    }

    #[test]
    fn chain_segment_seconds_rules() {
        let steps = ChainPlan {
            kind: "steps".into(),
            value: 3,
        };
        assert_eq!(chain_segment_seconds(&steps, Some(5_000)), 4);
        let target12 = ChainPlan {
            kind: "target".into(),
            value: 12,
        };
        assert_eq!(chain_segment_seconds(&target12, Some(5_000)), 7);
        let targetSame = ChainPlan {
            kind: "target".into(),
            value: 5,
        };
        assert_eq!(chain_segment_seconds(&targetSame, Some(5_000)), 4);
        let targetLong = ChainPlan {
            kind: "target".into(),
            value: 60,
        };
        assert_eq!(chain_segment_seconds(&targetLong, Some(5_000)), 10);
    }

    #[test]
    fn decode_data_url_works() {
        let (bytes, mime) = decode_data_url("data:image/png;base64,aGVsbG8=").unwrap();
        assert_eq!(bytes, b"hello");
        assert_eq!(mime, "image/png");
        assert!(decode_data_url("https://example.com/x.png").is_none());
    }

    #[test]
    fn images_api_response_parses_b64_and_url() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"png-bytes");
        let raw = json!({"data": [{"b64_json": b64}]});
        match parse_images_api_response(&raw).unwrap() {
            ImagesApiImage::Bytes(bytes) => assert_eq!(bytes, b"png-bytes"),
            ImagesApiImage::Url(_) => panic!("bytes attendus"),
        }
        let data_url = json!({"data": [{"b64_json": "data:image/png;base64,aGVsbG8="}]});
        match parse_images_api_response(&data_url).unwrap() {
            ImagesApiImage::Bytes(bytes) => assert_eq!(bytes, b"hello"),
            ImagesApiImage::Url(_) => panic!("bytes attendus"),
        }
        let remote = json!({"data": [{"url": "https://example.com/x.png"}]});
        match parse_images_api_response(&remote).unwrap() {
            ImagesApiImage::Url(url) => assert_eq!(url, "https://example.com/x.png"),
            ImagesApiImage::Bytes(_) => panic!("URL attendue"),
        }
        assert!(parse_images_api_response(&json!({"data": []})).is_err());
        assert!(parse_images_api_response(&json!({"data": [{"b64_json": "%%%"}]})).is_err());
    }

    #[test]
    fn media_catalogs_merge_image_and_video_models() {
        let mut data = vec![json!({
            "id": "google/gemini-3.5-flash-lite",
            "architecture": {"output_modalities": ["text"]}
        })];
        append_media_catalog(
            &mut data,
            &json!({"data": [{"id": "meta/muse-image-2"}]}),
            "image",
        );
        append_media_catalog(
            &mut data,
            &json!({"data": [{"id": "meta/muse-video-2"}]}),
            "video",
        );
        let cat = parse_catalog("openrouter", &json!({"data": data}));
        let list = |key: &str| -> Vec<String> {
            cat[key]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        };
        assert!(list("image").iter().any(|m| m == "meta/muse-image-2"));
        assert!(list("video").iter().any(|m| m == "meta/muse-video-2"));
        assert!(!list("chat").iter().any(|m| m == "meta/muse-image-2"));
        assert!(!list("chat").iter().any(|m| m == "meta/muse-video-2"));
        assert!(list("chat")
            .iter()
            .any(|m| m == "google/gemini-3.5-flash-lite"));
    }
    #[test]
    fn model_catalog_classifies_chat_image_and_video() {
        let payload = json!({"data": [
            {"id": "google/gemini-3.5-flash-lite", "architecture": {"output_modalities": ["text"]}},
            {"id": "google/gemini-3.1-flash-image", "architecture": {"output_modalities": ["image", "text"]}},
            {"id": "black-forest-labs/flux.2-pro"},
            {"id": "meta/muse-video-2", "architecture": {"output_modalities": ["video"]}},
            {"id": "openai/text-embedding-3-large"}
        ]});
        let cat = parse_catalog("openrouter", &payload);
        let chat: Vec<&str> = cat["chat"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x.as_str())
            .collect();
        let image: Vec<&str> = cat["image"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x.as_str())
            .collect();
        let video: Vec<&str> = cat["video"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x.as_str())
            .collect();
        assert!(chat.contains(&"google/gemini-3.5-flash-lite"));
        assert!(chat.contains(&"google/gemini-3.1-flash-image"));
        assert!(!chat.contains(&"black-forest-labs/flux.2-pro"));
        assert!(!chat.contains(&"meta/muse-video-2"));
        assert!(!chat.contains(&"openai/text-embedding-3-large"));
        assert!(image.contains(&"black-forest-labs/flux.2-pro"));
        assert!(image.contains(&"google/gemini-3.1-flash-image"));
        assert!(video.contains(&"meta/muse-video-2"));
        let ollama =
            json!({"models": [{"name": "gemma4:e2b"}, {"name": "nomic-embed-text:latest"}]});
        let oc = parse_catalog("ollama", &ollama);
        assert_eq!(oc["count"], 2);
        assert_eq!(oc["chat"].as_array().unwrap().len(), 1);
        assert!(oc["image"].as_array().unwrap().is_empty());
    }

    #[test]
    fn model_matching_handles_ollama_latest_and_exact_ids() {
        let names = vec!["gemma4:e2b".to_string(), "llama3.2:latest".to_string()];
        assert!(model_available("ollama", &names, "gemma4:e2b"));
        assert!(model_available("ollama", &names, "llama3.2"));
        assert!(!model_available("ollama", &names, "absent"));
        let or = vec!["google/gemini-3.5-flash-lite".to_string()];
        assert!(model_available(
            "openrouter",
            &or,
            "google/gemini-3.5-flash-lite"
        ));
        assert!(!model_available("openrouter", &or, "other/model"));
    }

    #[test]
    fn chat_plan_respects_explicit_provider_and_model() {
        let mut ollama = Provider::new(
            "ollama",
            "ollama",
            "Ollama (local)",
            "http://127.0.0.1:11434",
            "gemma4:e2b",
            "",
            "",
        );
        ollama.enabled = true;
        let mut deepseek = Provider::new(
            "deepseek",
            "openai",
            "DeepSeek",
            "https://api.deepseek.com",
            "deepseek-flash",
            "",
            "",
        );
        deepseek.enabled = true;
        deepseek.api_key = "k".into();
        let mut openrouter = Provider::new(
            "openrouter",
            "openrouter",
            "OpenRouter",
            "https://openrouter.ai/api/v1",
            "google/gemini-3.5-flash-lite",
            "",
            "",
        );
        openrouter.enabled = true;
        openrouter.api_key = "k".into();
        let providers = vec![deepseek, ollama, openrouter];
        let auto = chat_plan(&providers, None, None);
        let ids: Vec<&str> = auto.iter().map(|(p, _)| p.id.as_str()).collect();
        assert_eq!(ids.first().copied(), Some("ollama"));
        assert!(ids.contains(&"openrouter"));
        assert!(ids.contains(&"deepseek"));
        let explicit = chat_plan(&providers, Some("deepseek"), Some("custom-model"));
        assert_eq!(explicit.len(), 1);
        assert_eq!(explicit[0].0.id, "deepseek");
        assert_eq!(explicit[0].1, "custom-model");
        let default_model = chat_plan(&providers, Some("deepseek"), None);
        assert_eq!(default_model[0].1, "deepseek-flash");
        assert!(chat_plan(&providers, Some("absent"), Some("x")).is_empty());
    }

    #[test]
    fn scheduler_serializes_one_conversation_and_runs_others_in_parallel() {
        let mk = |seq: i64, conv: Option<&str>, kind: &str| {
            let mut j = Job::new(seq, kind, "text", "q", "auto", vec![], None, None, None);
            j.conversation_id = conv.map(|c| c.to_string());
            j
        };
        let mut jobs = vec![
            mk(1, Some("mc_a"), "chat"),
            mk(2, Some("mc_a"), "chat"),
            mk(3, Some("mc_b"), "chat"),
        ];
        assert_eq!(pick_next_queued_index(&jobs, 0, 4), Some(0));
        // Un tour de mc_a tourne : le tour suivant de mc_a attend, mc_b peut avancer.
        jobs[0].state = "generating".into();
        assert_eq!(pick_next_queued_index(&jobs, 1, 4), Some(2));
        // Concurrence globale atteinte : plus rien n'est lancé.
        assert_eq!(pick_next_queued_index(&jobs, 4, 4), None);
        // Le premier tour est terminé : le deuxième de mc_a devient éligible.
        jobs[0].state = "completed".into();
        assert_eq!(pick_next_queued_index(&jobs, 0, 4), Some(1));
        // Tant que le premier n'est pas terminé (needs_review compris), le suivant reste bloqué.
        jobs[0].state = "needs_review".into();
        assert_eq!(pick_next_queued_index(&jobs, 1, 4), Some(2));
    }
}
