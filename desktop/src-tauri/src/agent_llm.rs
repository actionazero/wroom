//! Tool-calling chat completions for the agent (Ollama /api/chat and OpenAI-compatible /chat/completions).
use crate::models::Provider;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Default)]
pub struct LlmReply {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
}

fn http(timeout_s: u64) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_s))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

fn norm_base(base: &str) -> String {
    base.trim().trim_end_matches('/').to_string()
}

/// Fenêtre de contexte demandée à Ollama pour les appels agent (prompt système + schémas d'outils
/// + résultats dépassent largement le contexte par défaut de 4096, ce qui produisait un HTTP 400).
const OLLAMA_AGENT_NUM_CTX: u32 = 16_384;

/// Délai maximal avant réception des en-têtes HTTP en streaming. Un fournisseur cloud sain envoie
/// ses en-têtes SSE immédiatement ; au-delà, on abandonne pour basculer rapidement vers un secours
/// au lieu de laisser l'utilisateur attendre plusieurs minutes. Ollama garde une marge plus large
/// (chargement du modèle + évaluation du prompt avant le premier octet).
const CLOUD_STREAM_HEADERS_TIMEOUT_S: u64 = 25;
const OLLAMA_STREAM_HEADERS_TIMEOUT_S: u64 = 90;

fn ollama_body(
    model: &str,
    messages: &[Value],
    tools: &[Value],
    effort: Option<&str>,
    stream: bool,
) -> Value {
    let mut body = json!({
        "model": model,
        "messages": to_ollama_messages(messages),
        "stream": stream,
        "options": {"num_ctx": OLLAMA_AGENT_NUM_CTX}
    });
    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }
    apply_reasoning_effort("ollama", &mut body, effort);
    body
}

#[derive(Clone, Copy, Debug, Default)]
struct ProviderHealth {
    failures: u32,
    cooldown_until: i64,
}

fn provider_health() -> &'static std::sync::Mutex<std::collections::HashMap<String, ProviderHealth>>
{
    static MAP: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, ProviderHealth>>,
    > = std::sync::OnceLock::new();
    MAP.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

#[derive(Clone, Debug, Default)]
struct ProviderMetrics {
    calls: u64,
    failures: u64,
    total_latency_ms: u64,
    last_latency_ms: Option<u64>,
    last_success_at: i64,
    last_failure_at: i64,
    last_error: Option<String>,
}

fn provider_metrics(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, ProviderMetrics>> {
    static METRICS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, ProviderMetrics>>,
    > = std::sync::OnceLock::new();
    METRICS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn note_provider_call(id: &str, ok: bool, latency_ms: u64, error: Option<&str>) {
    let now = crate::models::now_ms();
    if let Ok(mut map) = provider_metrics().lock() {
        let e = map.entry(id.to_string()).or_default();
        e.calls = e.calls.saturating_add(1);
        e.total_latency_ms = e.total_latency_ms.saturating_add(latency_ms);
        e.last_latency_ms = Some(latency_ms);
        if ok {
            e.last_success_at = now;
        } else {
            e.failures = e.failures.saturating_add(1);
            e.last_failure_at = now;
            e.last_error = error.map(|s| s.chars().take(240).collect());
        }
    }
}

const BREAKER_THRESHOLD: u32 = 3;
const BREAKER_COOLDOWN_MS: i64 = 60_000;

fn provider_in_cooldown(id: &str) -> bool {
    let now = crate::models::now_ms();
    provider_health()
        .lock()
        .ok()
        .and_then(|m| {
            m.get(id)
                .map(|h| h.failures >= BREAKER_THRESHOLD && h.cooldown_until > now)
        })
        .unwrap_or(false)
}

fn record_provider_success(id: &str) {
    if let Ok(mut map) = provider_health().lock() {
        map.remove(id);
    }
}

fn record_provider_failure(id: &str) {
    let now = crate::models::now_ms();
    if let Ok(mut map) = provider_health().lock() {
        let entry = map.entry(id.to_string()).or_default();
        entry.failures = entry.failures.saturating_add(1);
        if entry.failures >= BREAKER_THRESHOLD {
            entry.cooldown_until = now + BREAKER_COOLDOWN_MS;
        }
    }
}

pub fn reset_provider_health() {
    if let Ok(mut map) = provider_health().lock() {
        map.clear();
    }
    if let Ok(mut map) = provider_metrics().lock() {
        map.clear();
    }
}

/// Orders chat-capable providers according to the routing policy. `manual` keeps the historical
/// local-first order; `auto`, `cost`, `latency` and `local` blend measured latency, estimated
/// cost, recent failures and provider kind. Cooldown filtering happens later on the candidates.
pub fn routed_order<'a>(providers: &'a [Provider], preference: &str) -> Vec<&'a Provider> {
    let mut list = crate::engine::chat_order(providers);
    let pref = preference.trim().to_ascii_lowercase();
    if pref == "manual" || list.len() < 2 {
        return list;
    }
    let metrics = provider_metrics()
        .lock()
        .map(|m| m.clone())
        .unwrap_or_default();
    let score = |p: &&Provider| -> f64 {
        let m = metrics.get(&p.id);
        let calls = m.map(|x| x.calls).unwrap_or(0);
        let failures = m.map(|x| x.failures).unwrap_or(0);
        let avg_latency = if calls > 0 {
            m.map(|x| x.total_latency_ms as f64 / x.calls as f64)
                .unwrap_or(1200.0)
        } else {
            p.latency_ms
                .unwrap_or_else(|| if p.kind == "ollama" { 700 } else { 1400 }) as f64
        };
        // Blended USD per 1M tokens for the default chat model (0 for local models).
        let cost_per_m = crate::agent::estimate_usage_cost(&p.chat_model, 500_000, 500_000);
        let cost_score = cost_per_m * 100.0;
        let reliability = failures as f64 * 320.0
            + if p.state == "error" { 2500.0 } else { 0.0 }
            + if p.chat_model.trim().is_empty() {
                5000.0
            } else {
                0.0
            };
        match pref.as_str() {
            "cost" => cost_score * 4.0 + avg_latency * 0.12 + reliability,
            "latency" => avg_latency + cost_score * 4.0 + reliability,
            "local" => {
                if p.kind == "ollama" {
                    avg_latency * 0.1 + cost_score + reliability * 0.2
                } else {
                    5000.0 + cost_score + avg_latency + reliability
                }
            }
            _ => {
                avg_latency
                    + cost_score * 3.0
                    + reliability
                    + if p.kind == "ollama" { 0.0 } else { 60.0 }
            }
        }
    };
    list.sort_by(|a, b| {
        score(a)
            .partial_cmp(&score(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    list
}

/// Live routing/circuit-breaker status for Diagnostics and the Runtime settings panel.
pub fn routing_status(providers: &[Provider], preference: &str) -> Value {
    let order = routed_order(providers, preference);
    let metrics = provider_metrics()
        .lock()
        .map(|m| m.clone())
        .unwrap_or_default();
    let health = provider_health()
        .lock()
        .map(|m| m.clone())
        .unwrap_or_default();
    let mut rows: Vec<Value> = Vec::new();
    for p in providers
        .iter()
        .filter(|p| p.enabled && !p.chat_model.trim().is_empty())
    {
        let m = metrics.get(&p.id);
        let h = health.get(&p.id);
        let rank = order
            .iter()
            .position(|x| x.id == p.id)
            .map(|i| i as i64 + 1);
        rows.push(json!({
            "id": p.id,
            "label": p.label,
            "kind": p.kind,
            "model": p.chat_model,
            "state": p.state,
            "rank": rank,
            "inCooldown": provider_in_cooldown(&p.id),
            "failures": m.map(|x| x.failures).unwrap_or(0) + h.map(|x| x.failures as u64).unwrap_or(0),
            "calls": m.map(|x| x.calls).unwrap_or(0),
            "avgLatencyMs": m.filter(|x| x.calls > 0).map(|x| x.total_latency_ms / x.calls),
            "lastLatencyMs": m.and_then(|x| x.last_latency_ms),
            "lastError": m.and_then(|x| x.last_error.clone()),
            "probeLatencyMs": p.latency_ms
        }));
    }
    rows.sort_by_key(|r| r["rank"].as_i64().unwrap_or(999));
    json!({"preference": preference, "providers": rows})
}

fn filter_cooldown<'a>(candidates: Vec<&'a Provider>) -> Vec<&'a Provider> {
    let filtered: Vec<&'a Provider> = candidates
        .iter()
        .copied()
        .filter(|p| !provider_in_cooldown(&p.id))
        .collect();
    if filtered.is_empty() {
        candidates
    } else {
        filtered
    }
}

fn parse_args(raw: &Value) -> Value {
    match raw {
        Value::String(s) => serde_json::from_str::<Value>(s).unwrap_or_else(|_| json!({})),
        Value::Null => json!({}),
        other => other.clone(),
    }
}

pub fn parse_openai_reply(v: &Value) -> LlmReply {
    let msg = v
        .pointer("/choices/0/message")
        .cloned()
        .unwrap_or(Value::Null);
    let content = match msg.get("content") {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|x| x.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    };
    let mut tool_calls = Vec::new();
    if let Some(arr) = msg.get("tool_calls").and_then(|t| t.as_array()) {
        for (i, tc) in arr.iter().enumerate() {
            let name = tc
                .pointer("/function/name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            let id = tc
                .get("id")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    format!(
                        "call_{}_{}",
                        i,
                        uuid::Uuid::new_v4()
                            .simple()
                            .to_string()
                            .chars()
                            .take(6)
                            .collect::<String>()
                    )
                });
            let arguments = parse_args(tc.pointer("/function/arguments").unwrap_or(&Value::Null));
            tool_calls.push(ToolCall {
                id,
                name,
                arguments,
            });
        }
    }
    LlmReply {
        content,
        tool_calls,
    }
}

pub fn parse_ollama_reply(v: &Value) -> LlmReply {
    let msg = v.get("message").cloned().unwrap_or(Value::Null);
    let content = msg
        .get("content")
        .and_then(|c| c.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let mut tool_calls = Vec::new();
    if let Some(arr) = msg.get("tool_calls").and_then(|t| t.as_array()) {
        for (i, tc) in arr.iter().enumerate() {
            let name = tc
                .pointer("/function/name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            let arguments = parse_args(tc.pointer("/function/arguments").unwrap_or(&Value::Null));
            let id = tc
                .get("id")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("call_ollama_{i}"));
            tool_calls.push(ToolCall {
                id,
                name,
                arguments,
            });
        }
    }
    LlmReply {
        content,
        tool_calls,
    }
}

/// Nombre maximal d'images jointes conservées dans le contexte envoyé au modèle
/// (les observations les plus récentes gagnent ; les précédentes restent dans l'historique texte).
const MAX_IMAGES_IN_CONTEXT: usize = 4;

fn image_data_uri(img: &Value) -> Option<String> {
    let data = img
        .get("data")
        .and_then(|d| d.as_str())
        .filter(|d| !d.is_empty())?;
    let mime = img
        .get("mime")
        .and_then(|m| m.as_str())
        .unwrap_or("image/jpeg");
    Some(format!("data:{mime};base64,{data}"))
}

fn image_label(img: &Value) -> String {
    img.get("label")
        .and_then(|l| l.as_str())
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .unwrap_or("capture")
        .to_string()
}

fn queue_images(images: Option<&Vec<Value>>, skip: &mut usize, pending: &mut Vec<Value>) {
    let Some(list) = images else { return };
    for img in list {
        if *skip > 0 {
            *skip -= 1;
            continue;
        }
        if image_data_uri(img).is_some() {
            pending.push(img.clone());
        }
    }
}

fn image_count(messages: &[Value]) -> usize {
    messages
        .iter()
        .map(|m| {
            m.get("images")
                .and_then(|i| i.as_array())
                .map(|a| a.len())
                .unwrap_or(0)
        })
        .sum()
}

/// Vrai si au moins un message porte des images (captures, médias générés) à transmettre au modèle.
pub fn messages_have_images(messages: &[Value]) -> bool {
    image_count(messages) > 0
}

/// Convertit les messages internes au format OpenAI Chat Completions. Les images attachées à un
/// résultat d'outil sont émises dans un message `user` multimodal placé APRÈS tous les messages
/// `tool` contigus, afin de respecter l'ordre exigé par l'API (tool_calls → tool… → user).
fn to_openai_messages(messages: &[Value]) -> Vec<Value> {
    let total = image_count(messages);
    let mut skip = total.saturating_sub(MAX_IMAGES_IN_CONTEXT);
    let mut out = Vec::new();
    let mut pending: Vec<Value> = Vec::new();
    let flush = |out: &mut Vec<Value>, pending: &mut Vec<Value>| {
        if pending.is_empty() {
            return;
        }
        let labels: Vec<String> = pending.iter().map(image_label).collect();
        let mut parts = vec![json!({
            "type": "text",
            "text": format!(
                "Observation visuelle jointe par l'outil ({}) : analyse l'image avant de poursuivre.",
                labels.join(", ")
            )
        })];
        for img in pending.iter() {
            if let Some(url) = image_data_uri(img) {
                parts.push(json!({"type": "image_url", "image_url": {"url": url}}));
            }
        }
        pending.clear();
        out.push(json!({"role": "user", "content": parts}));
    };
    for m in messages {
        let role = m.get("role").and_then(|r| r.as_str()).unwrap_or("user");
        match role {
            "assistant" => {
                flush(&mut out, &mut pending);
                let content = m.get("content").and_then(|c| c.as_str()).unwrap_or("");
                if let Some(calls) = m
                    .get("tool_calls")
                    .and_then(|t| t.as_array())
                    .filter(|a| !a.is_empty())
                {
                    let tc: Vec<Value> = calls
                        .iter()
                        .map(|c| {
                            json!({
                                "id": c.get("id").and_then(|x| x.as_str()).unwrap_or("call"),
                                "type": "function",
                                "function": {
                                    "name": c.get("name").and_then(|x| x.as_str()).unwrap_or(""),
                                    "arguments": c.get("arguments").map(|a| if a.is_string() { a.as_str().unwrap().to_string() } else { a.to_string() }).unwrap_or_else(|| "{}".into())
                                }
                            })
                        })
                        .collect();
                    out.push(json!({"role": "assistant", "content": if content.is_empty() { Value::Null } else { json!(content) }, "tool_calls": tc}));
                } else {
                    out.push(json!({"role": "assistant", "content": content}));
                }
            }
            "tool" => {
                out.push(json!({
                    "role": "tool",
                    "tool_call_id": m.get("tool_call_id").and_then(|x| x.as_str()).unwrap_or(""),
                    "content": m.get("content").and_then(|x| x.as_str()).unwrap_or("")
                }));
                queue_images(
                    m.get("images").and_then(|i| i.as_array()),
                    &mut skip,
                    &mut pending,
                );
            }
            _ => {
                flush(&mut out, &mut pending);
                let content = m.get("content").and_then(|x| x.as_str()).unwrap_or("");
                let mut imgs = Vec::new();
                queue_images(
                    m.get("images").and_then(|i| i.as_array()),
                    &mut skip,
                    &mut imgs,
                );
                if imgs.is_empty() {
                    out.push(json!({"role": role, "content": content}));
                } else {
                    let mut parts = vec![json!({"type": "text", "text": content})];
                    for img in imgs.iter() {
                        if let Some(url) = image_data_uri(img) {
                            parts.push(json!({"type": "image_url", "image_url": {"url": url}}));
                        }
                    }
                    out.push(json!({"role": role, "content": parts}));
                }
            }
        }
    }
    flush(&mut out, &mut pending);
    out
}

/// Convertit les messages internes au format Ollama `/api/chat`. Les images d'un résultat d'outil
/// sont placées dans un message `user` (`images: [base64…]`) après les messages `tool`.
fn to_ollama_messages(messages: &[Value]) -> Vec<Value> {
    let total = image_count(messages);
    let mut skip = total.saturating_sub(MAX_IMAGES_IN_CONTEXT);
    let mut out = Vec::new();
    let mut pending: Vec<Value> = Vec::new();
    let flush = |out: &mut Vec<Value>, pending: &mut Vec<Value>| {
        if pending.is_empty() {
            return;
        }
        let labels: Vec<String> = pending.iter().map(image_label).collect();
        let images: Vec<Value> = pending
            .iter()
            .filter_map(|img| img.get("data").and_then(|d| d.as_str()).map(|d| json!(d)))
            .collect();
        pending.clear();
        if images.is_empty() {
            return;
        }
        out.push(json!({
            "role": "user",
            "content": format!(
                "Observation visuelle jointe par l'outil ({}) : analyse l'image avant de poursuivre.",
                labels.join(", ")
            ),
            "images": images
        }));
    };
    for m in messages {
        let role = m.get("role").and_then(|r| r.as_str()).unwrap_or("user");
        match role {
            "assistant" => {
                flush(&mut out, &mut pending);
                let content = m.get("content").and_then(|c| c.as_str()).unwrap_or("");
                if let Some(calls) = m
                    .get("tool_calls")
                    .and_then(|t| t.as_array())
                    .filter(|a| !a.is_empty())
                {
                    let tc: Vec<Value> = calls
                        .iter()
                        .map(|c| {
                            json!({
                                "function": {
                                    "name": c.get("name").and_then(|x| x.as_str()).unwrap_or(""),
                                    "arguments": c.get("arguments").cloned().unwrap_or_else(|| json!({}))
                                }
                            })
                        })
                        .collect();
                    out.push(json!({"role": "assistant", "content": content, "tool_calls": tc}));
                } else {
                    out.push(json!({"role": "assistant", "content": content}));
                }
            }
            "tool" => {
                let mut msg = json!({"role": "tool", "content": m.get("content").and_then(|x| x.as_str()).unwrap_or("")});
                if let Some(name) = m.get("name").and_then(|x| x.as_str()) {
                    msg["tool_name"] = json!(name);
                }
                out.push(msg);
                queue_images(
                    m.get("images").and_then(|i| i.as_array()),
                    &mut skip,
                    &mut pending,
                );
            }
            _ => {
                flush(&mut out, &mut pending);
                let content = m.get("content").and_then(|x| x.as_str()).unwrap_or("");
                let mut imgs = Vec::new();
                queue_images(
                    m.get("images").and_then(|i| i.as_array()),
                    &mut skip,
                    &mut imgs,
                );
                if imgs.is_empty() {
                    out.push(json!({"role": role, "content": content}));
                } else {
                    let images: Vec<Value> = imgs
                        .iter()
                        .filter_map(|img| {
                            img.get("data").and_then(|d| d.as_str()).map(|d| json!(d))
                        })
                        .collect();
                    out.push(json!({"role": role, "content": content, "images": images}));
                }
            }
        }
    }
    flush(&mut out, &mut pending);
    out
}

/// Retire les images d'une liste de messages et ajoute une note textuelle à leur emplacement
/// (utilisé quand le modèle ne prend pas en charge les images, ou pour les checkpoints).
fn strip_images_from_messages(messages: &[Value], note: &str) -> Vec<Value> {
    messages
        .iter()
        .map(|m| {
            let n = m
                .get("images")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            if n == 0 {
                return m.clone();
            }
            let mut clean = m.clone();
            if let Some(obj) = clean.as_object_mut() {
                obj.remove("images");
                let base = obj
                    .get("content")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let addition = note.replace("{n}", &n.to_string());
                obj.insert("content".into(), json!(format!("{base}\n{addition}")));
            }
            clean
        })
        .collect()
}

/// Repli texte quand un fournisseur refuse les entrées image.
pub fn messages_without_images(messages: &[Value]) -> Vec<Value> {
    strip_images_from_messages(
        messages,
        "[{n} image(s) jointe(s) non transmise(s) : ce modèle ne prend pas en charge les images. Utilise browser_snapshot ou ocr_image pour obtenir une description textuelle.]",
    )
}

/// Version allégée pour les checkpoints de reprise (pas de base64 dans SQLite).
pub fn sanitize_checkpoint_messages(messages: &[Value]) -> Vec<Value> {
    strip_images_from_messages(
        messages,
        "[{n} image(s) jointe(s) — non conservée(s) dans le checkpoint ; relance l'outil si besoin.]",
    )
}

/// Estimation de tokens d'un message : le base64 des images ne compte pas comme du texte,
/// chaque image est estimée à 900 tokens (ordre de grandeur d'une capture redimensionnée).
pub fn estimate_message_tokens(m: &Value) -> i64 {
    let images = m
        .get("images")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0) as i64;
    let mut clean = m.clone();
    if let Some(obj) = clean.as_object_mut() {
        obj.remove("images");
    }
    (clean.to_string().chars().count() as i64 / 4) + 1 + images * 900
}

/// Détecte les erreurs indiquant qu'un fournisseur/modèle refuse les entrées image.
fn looks_like_image_unsupported(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    [
        "does not support image",
        "doesn't support image",
        "not support images",
        "unsupported image",
        "invalid image",
        "image input",
        "image_url",
        "no endpoints found that support image",
        "not a multimodal",
        "does not support vision",
        "vision not supported",
        "multimodal",
        "unknown field `images`",
        "unknown field \"images\"",
        "invalid content type",
        "unsupported content type",
        "expected a string",
    ]
    .iter()
    .any(|needle| e.contains(needle))
}

fn error_text(v: &Value) -> String {
    v.get("error")
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
        .or_else(|| v.get("error").and_then(|e| e.as_str()))
        .or_else(|| v.get("message").and_then(|m| m.as_str()))
        .unwrap_or("erreur")
        .to_string()
}

fn normalized_effort(effort: Option<&str>) -> Option<&'static str> {
    match effort?.trim().to_ascii_lowercase().as_str() {
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        _ => None,
    }
}

/// Injects the requested reasoning effort into a provider chat request body.
pub fn apply_reasoning_effort(kind: &str, body: &mut Value, effort: Option<&str>) {
    let Some(e) = normalized_effort(effort) else {
        return;
    };
    if kind == "ollama" {
        // Ollama supports think: "low" | "medium" | "high" (non-thinking models reject it; use auto then).
        body["think"] = json!(e);
    } else if kind == "openrouter" {
        // OpenRouter unified reasoning object.
        body["reasoning"] = json!({"effort": e});
    } else {
        // OpenAI-compatible reasoning models (o-series, gpt-5, DeepSeek, gateways…).
        body["reasoning_effort"] = json!(e);
    }
}

async fn call_ollama(
    p: &Provider,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    effort: Option<&str>,
) -> Result<LlmReply, String> {
    let url = format!("{}/api/chat", norm_base(&p.base_url));
    let body = ollama_body(model, messages, tools, effort, false);
    let resp = http(240)
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("{} : {}", p.label, e))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        return Err(format!(
            "{} ({}) : {}",
            p.label,
            status.as_u16(),
            crate::sandbox::truncate_chars(&error_text(&v), 180)
        ));
    }
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
    Ok(parse_ollama_reply(&v))
}

async fn call_openai(
    p: &Provider,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    effort: Option<&str>,
) -> Result<LlmReply, String> {
    let url = format!("{}/chat/completions", norm_base(&p.base_url));
    let mut body =
        json!({"model": model, "messages": to_openai_messages(messages), "stream": false});
    if !tools.is_empty() {
        body["tools"] = json!(tools);
        body["tool_choice"] = json!("auto");
    }
    apply_reasoning_effort(&p.kind, &mut body, effort);
    let mut rb = http(240).post(&url).json(&body);
    if !p.api_key.is_empty() {
        rb = rb.bearer_auth(&p.api_key);
    }
    let resp = rb
        .send()
        .await
        .map_err(|e| format!("{} : {}", p.label, e))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        return Err(format!(
            "{} ({}) : {}",
            p.label,
            status.as_u16(),
            crate::sandbox::truncate_chars(&error_text(&v), 180)
        ));
    }
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
    Ok(parse_openai_reply(&v))
}

/// Calls the requested provider/model or falls back through the chat provider order.
/// Returns the reply plus the provider label and model actually used.
pub async fn chat_with_tools(
    providers: &[Provider],
    provider_id: Option<&str>,
    model: Option<&str>,
    reasoning_effort: Option<&str>,
    messages: &[Value],
    tools: &[Value],
) -> Result<(LlmReply, String, String), String> {
    chat_with_tools_routed(
        providers,
        provider_id,
        model,
        reasoning_effort,
        messages,
        tools,
        "manual",
    )
    .await
}

/// Same as `chat_with_tools` but orders fallback candidates with the given routing policy
/// (`auto`, `cost`, `latency`, `local` or `manual`).
pub async fn chat_with_tools_routed(
    providers: &[Provider],
    provider_id: Option<&str>,
    model: Option<&str>,
    reasoning_effort: Option<&str>,
    messages: &[Value],
    tools: &[Value],
    preference: &str,
) -> Result<(LlmReply, String, String), String> {
    let mut candidates: Vec<&Provider> = Vec::new();
    if let Some(pid) = provider_id.filter(|s| !s.is_empty()) {
        if let Some(p) = providers.iter().find(|p| p.id == pid && p.enabled) {
            candidates.push(p);
        }
    }
    for p in routed_order(providers, preference) {
        if !candidates.iter().any(|c| c.id == p.id) {
            candidates.push(p);
        }
    }
    if candidates.is_empty() {
        return Err(
            "Aucun fournisseur de chat configuré — ouvrez Fournisseurs pour en ajouter un.".into(),
        );
    }
    let candidates = filter_cooldown(candidates);
    let mut errors = Vec::new();
    let explicit_provider = provider_id.filter(|s| !s.is_empty());
    let mut first_candidate = true;
    for p in candidates {
        let apply_override = match explicit_provider {
            Some(pid) => p.id == pid,
            None => first_candidate,
        };
        first_candidate = false;
        let use_model = if apply_override {
            model
                .map(|m| m.trim().to_string())
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| p.chat_model.clone())
        } else {
            p.chat_model.clone()
        };
        if use_model.trim().is_empty() {
            continue;
        }
        let started = std::time::Instant::now();
        let mut r = if p.kind == "ollama" {
            call_ollama(p, &use_model, messages, tools, reasoning_effort).await
        } else {
            call_openai(p, &use_model, messages, tools, reasoning_effort).await
        };
        // Repli automatique : un modèle texte refuse les images jointes → on réessaie sans images.
        if let Err(first_err) = &r {
            if messages_have_images(messages) && looks_like_image_unsupported(first_err) {
                let stripped = messages_without_images(messages);
                r = if p.kind == "ollama" {
                    call_ollama(p, &use_model, &stripped, tools, reasoning_effort).await
                } else {
                    call_openai(p, &use_model, &stripped, tools, reasoning_effort).await
                };
            }
        }
        let elapsed = started.elapsed().as_millis() as u64;
        match r {
            Ok(reply) => {
                record_provider_success(&p.id);
                note_provider_call(&p.id, true, elapsed, None);
                return Ok((reply, p.label.clone(), use_model));
            }
            Err(e) => {
                record_provider_failure(&p.id);
                note_provider_call(&p.id, false, elapsed, Some(&e));
                errors.push(e);
            }
        }
    }
    Err(format!(
        "Aucun fournisseur n'a pu répondre : {}",
        errors.join(" · ")
    ))
}

/// Local embeddings via Ollama (`/api/embeddings`), best-effort.
pub async fn embed(providers: &[Provider], model: &str, text: &str) -> Option<Vec<f32>> {
    let p = providers
        .iter()
        .find(|p| p.kind == "ollama" && p.enabled && !p.base_url.trim().is_empty())?;
    let url = format!("{}/api/embeddings", norm_base(&p.base_url));
    let resp = http(30)
        .post(&url)
        .json(&json!({"model": model, "prompt": text}))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
    let arr = v.get("embedding")?.as_array()?;
    Some(
        arr.iter()
            .filter_map(|x| x.as_f64().map(|f| f as f32))
            .collect(),
    )
}

/// Accumulates an OpenAI streaming chunk (`choices[0].delta`) into content and tool-call builders (by index).
pub fn openai_stream_chunk(
    v: &Value,
    content: &mut String,
    calls: &mut BTreeMap<usize, (String, String, String)>,
) -> Option<String> {
    let delta = v.pointer("/choices/0/delta")?;
    let mut out = String::new();
    if let Some(c) = delta.get("content") {
        let piece = match c {
            Value::String(s) => s.clone(),
            Value::Array(arr) => arr
                .iter()
                .filter_map(|x| x.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join(""),
            _ => String::new(),
        };
        if !piece.is_empty() {
            content.push_str(&piece);
            out.push_str(&piece);
        }
    }
    if let Some(arr) = delta.get("tool_calls").and_then(|t| t.as_array()) {
        for (pos, tc) in arr.iter().enumerate() {
            let idx = tc
                .get("index")
                .and_then(|i| i.as_u64())
                .map(|i| i as usize)
                .unwrap_or(pos);
            let entry = calls.entry(idx).or_default();
            if let Some(id) = tc
                .get("id")
                .and_then(|i| i.as_str())
                .filter(|s| !s.is_empty())
            {
                entry.0 = id.to_string();
            }
            if let Some(name) = tc
                .pointer("/function/name")
                .and_then(|n| n.as_str())
                .filter(|s| !s.is_empty())
            {
                if entry.1.is_empty() {
                    entry.1 = name.to_string();
                } else {
                    entry.1.push_str(name);
                }
            }
            if let Some(args) = tc.pointer("/function/arguments").and_then(|a| a.as_str()) {
                entry.2.push_str(args);
            }
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

pub fn openai_stream_reply(
    content: String,
    calls: BTreeMap<usize, (String, String, String)>,
) -> LlmReply {
    let tool_calls = calls
        .into_values()
        .filter(|(_, name, _)| !name.is_empty())
        .enumerate()
        .map(|(i, (id, name, args))| ToolCall {
            id: if id.is_empty() {
                format!("call_stream_{i}")
            } else {
                id
            },
            name,
            arguments: serde_json::from_str::<Value>(&args).unwrap_or_else(|_| json!({})),
        })
        .collect();
    LlmReply {
        content: content.trim().to_string(),
        tool_calls,
    }
}

/// Accumulates one Ollama NDJSON streaming line into content and tool calls.
pub fn ollama_stream_line(
    v: &Value,
    content: &mut String,
    calls: &mut Vec<ToolCall>,
) -> Option<String> {
    let msg = v.get("message")?;
    let mut out = String::new();
    if let Some(c) = msg.get("content").and_then(|c| c.as_str()) {
        if !c.is_empty() {
            content.push_str(c);
            out.push_str(c);
        }
    }
    if let Some(arr) = msg.get("tool_calls").and_then(|t| t.as_array()) {
        for (i, tc) in arr.iter().enumerate() {
            let name = tc
                .pointer("/function/name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            let arguments = parse_args(tc.pointer("/function/arguments").unwrap_or(&Value::Null));
            let id = tc
                .get("id")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("call_ollama_{i}"));
            calls.push(ToolCall {
                id,
                name,
                arguments,
            });
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

async fn call_ollama_stream(
    p: &Provider,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    effort: Option<&str>,
    on_delta: &(dyn Fn(&str) + Send + Sync),
) -> Result<LlmReply, String> {
    use futures_util::StreamExt;
    let url = format!("{}/api/chat", norm_base(&p.base_url));
    let body = ollama_body(model, messages, tools, effort, true);
    let resp = tokio::time::timeout(
        Duration::from_secs(OLLAMA_STREAM_HEADERS_TIMEOUT_S),
        http(240).post(&url).json(&body).send(),
    )
    .await
    .map_err(|_| {
        format!(
            "{} : délai d'attente dépassé avant réponse ({} s)",
            p.label, OLLAMA_STREAM_HEADERS_TIMEOUT_S
        )
    })?
    .map_err(|e| format!("{} : {}", p.label, e))?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        return Err(format!(
            "{} ({}) : {}",
            p.label,
            status.as_u16(),
            crate::sandbox::truncate_chars(&error_text(&v), 180)
        ));
    }
    let mut content = String::new();
    let mut calls: Vec<ToolCall> = Vec::new();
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
                        error_text(&v.get("error").cloned().unwrap_or(Value::Null))
                    )
                    .replace("\"", "")
                    .replace("{}", &err.to_string()));
                }
                if let Some(delta) = ollama_stream_line(&v, &mut content, &mut calls) {
                    on_delta(&delta);
                }
            }
        }
    }
    let tail = buf.trim();
    if !tail.is_empty() {
        if let Ok(v) = serde_json::from_str::<Value>(tail) {
            if let Some(delta) = ollama_stream_line(&v, &mut content, &mut calls) {
                on_delta(&delta);
            }
            let reply = LlmReply {
                content: content.trim().to_string(),
                tool_calls: calls,
            };
            return Ok(reply);
        }
    }
    if content.is_empty() && calls.is_empty() {
        return Err(format!("{} : réponse vide", p.label));
    }
    Ok(LlmReply {
        content: content.trim().to_string(),
        tool_calls: calls,
    })
}

async fn call_openai_stream(
    p: &Provider,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    effort: Option<&str>,
    on_delta: &(dyn Fn(&str) + Send + Sync),
) -> Result<LlmReply, String> {
    use futures_util::StreamExt;
    let url = format!("{}/chat/completions", norm_base(&p.base_url));
    let mut body =
        json!({"model": model, "messages": to_openai_messages(messages), "stream": true});
    if !tools.is_empty() {
        body["tools"] = json!(tools);
        body["tool_choice"] = json!("auto");
    }
    apply_reasoning_effort(&p.kind, &mut body, effort);
    let mut rb = http(240).post(&url).json(&body);
    if !p.api_key.is_empty() {
        rb = rb.bearer_auth(&p.api_key);
    }
    let resp = tokio::time::timeout(
        Duration::from_secs(CLOUD_STREAM_HEADERS_TIMEOUT_S),
        rb.send(),
    )
    .await
    .map_err(|_| {
        format!(
            "{} : délai d'attente dépassé avant réponse ({} s)",
            p.label, CLOUD_STREAM_HEADERS_TIMEOUT_S
        )
    })?
    .map_err(|e| format!("{} : {}", p.label, e))?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        return Err(format!(
            "{} ({}) : {}",
            p.label,
            status.as_u16(),
            crate::sandbox::truncate_chars(&error_text(&v), 180)
        ));
    }
    let mut content = String::new();
    let mut calls: BTreeMap<usize, (String, String, String)> = BTreeMap::new();
    let mut buf = String::new();
    let mut stream = resp.bytes_stream();
    let mut saw_sse = false;
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("{} : flux interrompu ({e})", p.label))?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(pos) = buf.find('\n') {
            let line: String = buf.drain(..=pos).collect();
            let line = line.trim();
            if let Some(data) = line.strip_prefix("data:") {
                let data = data.trim();
                if data == "[DONE]" || data.is_empty() {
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
                    if let Some(delta) = openai_stream_chunk(&v, &mut content, &mut calls) {
                        on_delta(&delta);
                    }
                }
            }
        }
    }
    if !saw_sse {
        let full: Value = serde_json::from_str(buf.trim())
            .map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
        return Ok(parse_openai_reply(&full));
    }
    let reply = openai_stream_reply(content, calls);
    if reply.content.is_empty() && reply.tool_calls.is_empty() {
        return Err(format!("{} : réponse vide", p.label));
    }
    Ok(reply)
}

/// Streaming variant of `chat_with_tools`: invokes `on_delta` for each text fragment.
pub async fn chat_with_tools_stream(
    providers: &[Provider],
    provider_id: Option<&str>,
    model: Option<&str>,
    reasoning_effort: Option<&str>,
    messages: &[Value],
    tools: &[Value],
    on_delta: &(dyn Fn(&str) + Send + Sync),
) -> Result<(LlmReply, String, String), String> {
    chat_with_tools_stream_routed(
        providers,
        provider_id,
        model,
        reasoning_effort,
        messages,
        tools,
        on_delta,
        "manual",
    )
    .await
    .map(|(reply, label, used_model, _provider_id)| (reply, label, used_model))
}

/// Streaming variant ordered by the routing policy (`auto`, `cost`, `latency`, `local`, `manual`).
#[allow(clippy::too_many_arguments)]
pub async fn chat_with_tools_stream_routed(
    providers: &[Provider],
    provider_id: Option<&str>,
    model: Option<&str>,
    reasoning_effort: Option<&str>,
    messages: &[Value],
    tools: &[Value],
    on_delta: &(dyn Fn(&str) + Send + Sync),
    preference: &str,
) -> Result<(LlmReply, String, String, String), String> {
    let mut candidates: Vec<&Provider> = Vec::new();
    if let Some(pid) = provider_id.filter(|s| !s.is_empty()) {
        if let Some(p) = providers.iter().find(|p| p.id == pid && p.enabled) {
            candidates.push(p);
        }
    }
    for p in routed_order(providers, preference) {
        if !candidates.iter().any(|c| c.id == p.id) {
            candidates.push(p);
        }
    }
    if candidates.is_empty() {
        return Err(
            "Aucun fournisseur de chat configuré — ouvrez Fournisseurs pour en ajouter un.".into(),
        );
    }
    let candidates = filter_cooldown(candidates);
    let mut errors = Vec::new();
    let explicit_provider = provider_id.filter(|s| !s.is_empty());
    let mut first_candidate = true;
    for p in candidates {
        let apply_override = match explicit_provider {
            Some(pid) => p.id == pid,
            None => first_candidate,
        };
        first_candidate = false;
        let use_model = if apply_override {
            model
                .map(|m| m.trim().to_string())
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| p.chat_model.clone())
        } else {
            p.chat_model.clone()
        };
        if use_model.trim().is_empty() {
            continue;
        }
        let started = std::time::Instant::now();
        let mut r = if p.kind == "ollama" {
            call_ollama_stream(p, &use_model, messages, tools, reasoning_effort, on_delta).await
        } else {
            call_openai_stream(p, &use_model, messages, tools, reasoning_effort, on_delta).await
        };
        if let Err(first_err) = &r {
            if messages_have_images(messages) && looks_like_image_unsupported(first_err) {
                let stripped = messages_without_images(messages);
                r = if p.kind == "ollama" {
                    call_ollama_stream(p, &use_model, &stripped, tools, reasoning_effort, on_delta)
                        .await
                } else {
                    call_openai_stream(p, &use_model, &stripped, tools, reasoning_effort, on_delta)
                        .await
                };
            }
        }
        let elapsed = started.elapsed().as_millis() as u64;
        match r {
            Ok(reply) => {
                record_provider_success(&p.id);
                note_provider_call(&p.id, true, elapsed, None);
                return Ok((reply, p.label.clone(), use_model, p.id.clone()));
            }
            Err(e) => {
                record_provider_failure(&p.id);
                note_provider_call(&p.id, false, elapsed, Some(&e));
                errors.push(e);
            }
        }
    }
    Err(format!(
        "Aucun fournisseur n'a pu répondre : {}",
        errors.join(" · ")
    ))
}

pub fn tool_to_openai(spec: &Value) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": spec.get("name").cloned().unwrap_or(json!("")),
            "description": spec.get("description").cloned().unwrap_or(json!("")),
            "parameters": spec.get("inputSchema").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}}))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openai_tool_calls() {
        let v = json!({"choices": [{"message": {"content": null, "tool_calls": [
            {"id": "call_1", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"a.txt\"}"}}
        ]}}]});
        let r = parse_openai_reply(&v);
        assert_eq!(r.tool_calls.len(), 1);
        assert_eq!(r.tool_calls[0].name, "read_file");
        assert_eq!(r.tool_calls[0].arguments["path"], "a.txt");
        assert!(r.content.is_empty());
    }

    #[test]
    fn parses_ollama_tool_calls_and_content() {
        let v = json!({"message": {"role": "assistant", "content": "ok", "tool_calls": [
            {"function": {"name": "list_files", "arguments": {"path": "."}}}
        ]}});
        let r = parse_ollama_reply(&v);
        assert_eq!(r.content, "ok");
        assert_eq!(r.tool_calls[0].name, "list_files");
        assert_eq!(r.tool_calls[0].arguments["path"], ".");
        assert!(r.tool_calls[0].id.starts_with("call_ollama"));
    }

    #[test]
    fn parses_openai_stream_chunks() {
        let mut content = String::new();
        let mut calls = BTreeMap::new();
        let d1 = openai_stream_chunk(
            &json!({"choices":[{"delta":{"content":"Bon"}}]}),
            &mut content,
            &mut calls,
        );
        let d2 = openai_stream_chunk(
            &json!({"choices":[{"delta":{"content":"jour"}}]}),
            &mut content,
            &mut calls,
        );
        assert_eq!(d1.as_deref(), Some("Bon"));
        assert_eq!(d2.as_deref(), Some("jour"));
        let _ = openai_stream_chunk(
            &json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"read_file","arguments":"{\"pa"}}]}}]}),
            &mut content,
            &mut calls,
        );
        let _ = openai_stream_chunk(
            &json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\"a.txt\"}"}}]}}]}),
            &mut content,
            &mut calls,
        );
        let reply = openai_stream_reply(content, calls);
        assert_eq!(reply.content, "Bonjour");
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_calls[0].name, "read_file");
        assert_eq!(reply.tool_calls[0].arguments["path"], "a.txt");
    }

    #[test]
    fn parses_ollama_stream_lines() {
        let mut content = String::new();
        let mut calls = Vec::new();
        assert_eq!(
            ollama_stream_line(
                &json!({"message":{"content":"Salut"}}),
                &mut content,
                &mut calls
            )
            .as_deref(),
            Some("Salut")
        );
        assert_eq!(
            ollama_stream_line(
                &json!({"message":{"content":" !"}}),
                &mut content,
                &mut calls
            )
            .as_deref(),
            Some(" !")
        );
        assert_eq!(content, "Salut !");
        let _ = ollama_stream_line(
            &json!({"message":{"content":"","tool_calls":[{"function":{"name":"list_files","arguments":{"path":""}}}]}}),
            &mut content,
            &mut calls,
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "list_files");
    }

    #[test]
    fn converts_messages_for_both_providers() {
        let msgs = vec![
            json!({"role": "user", "content": "salut"}),
            json!({"role": "assistant", "content": "", "tool_calls": [{"id": "c1", "name": "t", "arguments": {"x": 1}}]}),
            json!({"role": "tool", "tool_call_id": "c1", "name": "t", "content": "r"}),
        ];
        let oa = to_openai_messages(&msgs);
        assert_eq!(oa[1]["tool_calls"][0]["function"]["arguments"], "{\"x\":1}");
        assert_eq!(oa[2]["tool_call_id"], "c1");
        let ol = to_ollama_messages(&msgs);
        assert_eq!(ol[1]["tool_calls"][0]["function"]["arguments"]["x"], 1);
        assert_eq!(ol[2]["tool_name"], "t");
        let spec = tool_to_openai(
            &json!({"name": "x", "description": "d", "inputSchema": {"type": "object"}}),
        );
        assert_eq!(spec["function"]["name"], "x");
    }
    #[test]
    fn reasoning_effort_is_injected_per_provider_kind() {
        let mut body = json!({"model": "m"});
        apply_reasoning_effort("ollama", &mut body, Some("high"));
        assert_eq!(body["think"], "high");
        let mut body = json!({"model": "m"});
        apply_reasoning_effort("openrouter", &mut body, Some("medium"));
        assert_eq!(body["reasoning"]["effort"], "medium");
        let mut body = json!({"model": "m"});
        apply_reasoning_effort("openai", &mut body, Some("low"));
        assert_eq!(body["reasoning_effort"], "low");
        let mut body = json!({"model": "m"});
        apply_reasoning_effort("openai", &mut body, Some("auto"));
        assert!(body.get("reasoning_effort").is_none());
        apply_reasoning_effort("openai", &mut body, None);
        assert!(body.get("reasoning_effort").is_none());
    }
    #[tokio::test]
    async fn streaming_falls_back_to_second_provider_after_failure() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        async fn spawn_http(
            status: &'static str,
            body: &'static str,
        ) -> (u16, tokio::task::JoinHandle<()>) {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let handle = tokio::spawn(async move {
                loop {
                    let Ok((mut s, _)) = listener.accept().await else {
                        break;
                    };
                    let mut buf = [0u8; 8192];
                    let _ = s.read(&mut buf).await;
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = s.write_all(resp.as_bytes()).await;
                    let _ = s.shutdown().await;
                }
            });
            (port, handle)
        }
        let (fail_port, fail_handle) =
            spawn_http("500 Internal Server Error", r#"{"error":"boom"}"#).await;
        let (ok_port, ok_handle) = spawn_http(
            "200 OK",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Secours OK\"}}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
        )
        .await;
        let mut failing = Provider::new(
            "p_fail",
            "openai",
            "Failing",
            &format!("http://127.0.0.1:{fail_port}/v1"),
            "m1",
            "",
            "",
        );
        failing.enabled = true;
        let mut backup = Provider::new(
            "p_ok",
            "openai",
            "Backup",
            &format!("http://127.0.0.1:{ok_port}/v1"),
            "m2",
            "",
            "",
        );
        backup.enabled = true;
        backup.api_key = "test".into();
        failing.api_key = "test".into();
        let providers = vec![failing, backup];
        let messages = vec![json!({"role":"user","content":"bonjour"})];
        let reply = chat_with_tools_stream_routed(
            &providers,
            Some("p_fail"),
            Some("m1"),
            None,
            &messages,
            &[],
            &|_| {},
            "manual",
        )
        .await
        .unwrap();
        assert!(
            reply.0.content.contains("Secours OK"),
            "content={:?}",
            reply.0.content
        );
        assert_eq!(reply.1, "Backup");
        assert_eq!(reply.2, "m2");
        assert_eq!(reply.3, "p_ok");
        fail_handle.abort();
        ok_handle.abort();
    }
    #[test]
    fn ollama_agent_body_requests_large_context_and_keeps_tools() {
        let tools = vec![json!({"type": "function", "function": {"name": "x"}})];
        let body = ollama_body(
            "gemma4:e2b",
            &[json!({"role": "user", "content": "salut"})],
            &tools,
            Some("high"),
            true,
        );
        assert_eq!(body["options"]["num_ctx"], OLLAMA_AGENT_NUM_CTX);
        assert_eq!(body["think"], "high");
        assert_eq!(body["stream"], true);
        assert_eq!(body["tools"][0]["function"]["name"], "x");
    }
    #[test]
    fn provider_circuit_breaker_opens_then_resets() {
        reset_provider_health();
        let p = Provider::new(
            "p_breaker",
            "openai",
            "Breaker",
            "http://127.0.0.1:1/v1",
            "m",
            "",
            "",
        );
        assert!(!provider_in_cooldown(&p.id));
        record_provider_failure(&p.id);
        record_provider_failure(&p.id);
        assert!(!provider_in_cooldown(&p.id));
        record_provider_failure(&p.id);
        assert!(provider_in_cooldown(&p.id));
        let kept = filter_cooldown(vec![&p]);
        assert_eq!(
            kept.len(),
            1,
            "si tous les fournisseurs sont en pause, on les réessaie"
        );
        record_provider_success(&p.id);
        assert!(!provider_in_cooldown(&p.id));
        reset_provider_health();
    }
    #[test]
    fn routing_prefers_local_and_cheapest_models() {
        reset_provider_health();
        let mut local = Provider::new(
            "p_local",
            "ollama",
            "Local",
            "http://127.0.0.1:11434/v1",
            "",
            "",
            "",
        );
        local.enabled = true;
        local.chat_model = "gemma4:e2b".into();
        local.state = "ready".into();
        let mut expensive = Provider::new(
            "p_cloud",
            "openai",
            "Cloud",
            "https://api.example.com/v1",
            "",
            "",
            "",
        );
        expensive.enabled = true;
        expensive.chat_model = "gpt-4o".into();
        expensive.state = "ready".into();
        let providers = vec![expensive.clone(), local.clone()];
        let auto = routed_order(&providers, "auto");
        assert_eq!(auto[0].id, "p_local");
        note_provider_call("p_local", false, 3000, Some("boom"));
        note_provider_call("p_local", false, 3000, Some("boom"));
        let latency = routed_order(&providers, "latency");
        assert!(latency.iter().any(|p| p.id == "p_local"));
        let cost = routed_order(&providers, "cost");
        assert_eq!(cost[0].id, "p_local");
        let manual = routed_order(&providers, "manual");
        assert_eq!(manual[0].id, "p_local");
        let status = routing_status(&providers, "auto");
        assert_eq!(status["preference"], "auto");
        assert_eq!(status["providers"].as_array().unwrap().len(), 2);
        reset_provider_health();
    }

    #[test]
    fn tool_images_are_sent_after_all_tool_messages_openai_and_ollama() {
        let img =
            |label: &str, data: &str| json!({"mime": "image/jpeg", "data": data, "label": label});
        let msgs = vec![
            json!({"role": "user", "content": "analyse"}),
            json!({"role": "assistant", "content": "", "tool_calls": [
                {"id": "c1", "name": "browser_screenshot", "arguments": {}},
                {"id": "c2", "name": "library_search", "arguments": {"query": "aube"}}
            ]}),
            json!({"role": "tool", "tool_call_id": "c1", "name": "browser_screenshot", "content": "capture", "images": [img("capture navigateur", "QUFB")]}),
            json!({"role": "tool", "tool_call_id": "c2", "name": "library_search", "content": "[]"}),
            json!({"role": "assistant", "content": "Je regarde"}),
        ];
        let oa = to_openai_messages(&msgs);
        assert_eq!(oa[2]["role"], "tool");
        assert_eq!(oa[3]["role"], "tool");
        assert_eq!(oa[4]["role"], "user");
        assert_eq!(oa[4]["content"][0]["type"], "text");
        assert_eq!(oa[4]["content"][1]["type"], "image_url");
        assert_eq!(
            oa[4]["content"][1]["image_url"]["url"],
            "data:image/jpeg;base64,QUFB"
        );
        assert_eq!(oa[5]["role"], "assistant");

        let ol = to_ollama_messages(&msgs);
        assert_eq!(ol[2]["role"], "tool");
        assert_eq!(ol[3]["role"], "tool");
        assert_eq!(ol[4]["role"], "user");
        assert_eq!(ol[4]["images"][0], "QUFB");
        assert!(ol[4]["content"]
            .as_str()
            .unwrap()
            .contains("capture navigateur"));
        assert_eq!(ol[5]["role"], "assistant");
    }

    #[test]
    fn image_context_is_capped_and_text_fallback_strips_images() {
        let img = |n: usize| json!({"mime": "image/png", "data": format!("img{n}"), "label": format!("vue {n}")});
        let msgs = vec![
            json!({"role": "tool", "tool_call_id": "t", "name": "browser_screenshot", "content": "ok", "images": [img(1), img(2), img(3), img(4), img(5)]}),
        ];
        let oa = to_openai_messages(&msgs);
        let parts = oa[1]["content"].as_array().unwrap();
        assert_eq!(parts.len(), 5);
        assert!(oa[1]["content"][4]["image_url"]["url"]
            .as_str()
            .unwrap()
            .contains("img5"));
        assert!(messages_have_images(&msgs));
        let stripped = messages_without_images(&msgs);
        assert!(!messages_have_images(&stripped));
        assert!(stripped[0]["content"]
            .as_str()
            .unwrap()
            .contains("non transmise"));
        let cp = sanitize_checkpoint_messages(&msgs);
        assert!(cp[0].get("images").is_none());
        assert!(cp[0]["content"].as_str().unwrap().contains("checkpoint"));
        let est = estimate_message_tokens(&msgs[0]);
        assert!((4500..5000).contains(&est), "estimation inattendue : {est}");
    }

    #[test]
    fn detects_vision_unsupported_errors() {
        assert!(looks_like_image_unsupported(
            "Ollama (400) : this model does not support images"
        ));
        assert!(looks_like_image_unsupported(
            "OpenRouter (404) : No endpoints found that support image input"
        ));
        assert!(looks_like_image_unsupported("invalid image_url content"));
        assert!(!looks_like_image_unsupported("401 Unauthorized"));
        assert!(!looks_like_image_unsupported("délai d'attente dépassé"));
    }
}
