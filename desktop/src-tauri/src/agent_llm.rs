//! Tool-calling chat completions for the agent (Ollama /api/chat and OpenAI-compatible /chat/completions).
use crate::models::Provider;
use serde_json::{json, Value};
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
    reqwest::Client::builder().timeout(Duration::from_secs(timeout_s)).build().unwrap_or_else(|_| reqwest::Client::new())
}

fn norm_base(base: &str) -> String {
    base.trim().trim_end_matches('/').to_string()
}

fn parse_args(raw: &Value) -> Value {
    match raw {
        Value::String(s) => serde_json::from_str::<Value>(s).unwrap_or_else(|_| json!({})),
        Value::Null => json!({}),
        other => other.clone(),
    }
}

pub fn parse_openai_reply(v: &Value) -> LlmReply {
    let msg = v.pointer("/choices/0/message").cloned().unwrap_or(Value::Null);
    let content = match msg.get("content") {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Array(arr)) => arr.iter().filter_map(|x| x.get("text").and_then(|t| t.as_str())).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    };
    let mut tool_calls = Vec::new();
    if let Some(arr) = msg.get("tool_calls").and_then(|t| t.as_array()) {
        for (i, tc) in arr.iter().enumerate() {
            let name = tc.pointer("/function/name").and_then(|n| n.as_str()).unwrap_or("").to_string();
            if name.is_empty() {
                continue;
            }
            let id = tc.get("id").and_then(|x| x.as_str()).map(|s| s.to_string()).unwrap_or_else(|| format!("call_{}_{}", i, uuid::Uuid::new_v4().simple().to_string().chars().take(6).collect::<String>()));
            let arguments = parse_args(tc.pointer("/function/arguments").unwrap_or(&Value::Null));
            tool_calls.push(ToolCall { id, name, arguments });
        }
    }
    LlmReply { content, tool_calls }
}

pub fn parse_ollama_reply(v: &Value) -> LlmReply {
    let msg = v.get("message").cloned().unwrap_or(Value::Null);
    let content = msg.get("content").and_then(|c| c.as_str()).unwrap_or("").trim().to_string();
    let mut tool_calls = Vec::new();
    if let Some(arr) = msg.get("tool_calls").and_then(|t| t.as_array()) {
        for (i, tc) in arr.iter().enumerate() {
            let name = tc.pointer("/function/name").and_then(|n| n.as_str()).unwrap_or("").to_string();
            if name.is_empty() {
                continue;
            }
            let arguments = parse_args(tc.pointer("/function/arguments").unwrap_or(&Value::Null));
            let id = tc.get("id").and_then(|x| x.as_str()).map(|s| s.to_string()).unwrap_or_else(|| format!("call_ollama_{i}"));
            tool_calls.push(ToolCall { id, name, arguments });
        }
    }
    LlmReply { content, tool_calls }
}

fn to_openai_messages(messages: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for m in messages {
        let role = m.get("role").and_then(|r| r.as_str()).unwrap_or("user");
        match role {
            "assistant" => {
                let content = m.get("content").and_then(|c| c.as_str()).unwrap_or("");
                if let Some(calls) = m.get("tool_calls").and_then(|t| t.as_array()).filter(|a| !a.is_empty()) {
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
            }
            _ => out.push(json!({"role": role, "content": m.get("content").and_then(|x| x.as_str()).unwrap_or("")})),
        }
    }
    out
}

fn to_ollama_messages(messages: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for m in messages {
        let role = m.get("role").and_then(|r| r.as_str()).unwrap_or("user");
        match role {
            "assistant" => {
                let content = m.get("content").and_then(|c| c.as_str()).unwrap_or("");
                if let Some(calls) = m.get("tool_calls").and_then(|t| t.as_array()).filter(|a| !a.is_empty()) {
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
            }
            _ => out.push(json!({"role": role, "content": m.get("content").and_then(|x| x.as_str()).unwrap_or("")})),
        }
    }
    out
}

fn error_text(v: &Value) -> String {
    v.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()).or_else(|| v.get("error").and_then(|e| e.as_str())).or_else(|| v.get("message").and_then(|m| m.as_str())).unwrap_or("erreur").to_string()
}

async fn call_ollama(p: &Provider, model: &str, messages: &[Value], tools: &[Value]) -> Result<LlmReply, String> {
    let url = format!("{}/api/chat", norm_base(&p.base_url));
    let mut body = json!({"model": model, "messages": to_ollama_messages(messages), "stream": false});
    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }
    let resp = http(240).post(&url).json(&body).send().await.map_err(|e| format!("{} : {}", p.label, e))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        return Err(format!("{} ({}) : {}", p.label, status.as_u16(), crate::sandbox::truncate_chars(&error_text(&v), 180)));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
    Ok(parse_ollama_reply(&v))
}

async fn call_openai(p: &Provider, model: &str, messages: &[Value], tools: &[Value]) -> Result<LlmReply, String> {
    let url = format!("{}/chat/completions", norm_base(&p.base_url));
    let mut body = json!({"model": model, "messages": to_openai_messages(messages), "stream": false});
    if !tools.is_empty() {
        body["tools"] = json!(tools);
        body["tool_choice"] = json!("auto");
    }
    let mut rb = http(240).post(&url).json(&body);
    if !p.api_key.is_empty() {
        rb = rb.bearer_auth(&p.api_key);
    }
    let resp = rb.send().await.map_err(|e| format!("{} : {}", p.label, e))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        return Err(format!("{} ({}) : {}", p.label, status.as_u16(), crate::sandbox::truncate_chars(&error_text(&v), 180)));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{} : réponse invalide ({})", p.label, e))?;
    Ok(parse_openai_reply(&v))
}

/// Calls the requested provider/model or falls back through the chat provider order.
/// Returns the reply plus the provider label and model actually used.
pub async fn chat_with_tools(providers: &[Provider], provider_id: Option<&str>, model: Option<&str>, messages: &[Value], tools: &[Value]) -> Result<(LlmReply, String, String), String> {
    let mut candidates: Vec<&Provider> = Vec::new();
    if let Some(pid) = provider_id.filter(|s| !s.is_empty()) {
        if let Some(p) = providers.iter().find(|p| p.id == pid) {
            candidates.push(p);
        }
    }
    for p in crate::engine::chat_order(providers) {
        if !candidates.iter().any(|c| c.id == p.id) {
            candidates.push(p);
        }
    }
    if candidates.is_empty() {
        return Err("Aucun fournisseur de chat configuré — ouvrez Fournisseurs pour en ajouter un.".into());
    }
    let mut errors = Vec::new();
    for p in candidates {
        let use_model = model.map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).unwrap_or_else(|| p.chat_model.clone());
        if use_model.trim().is_empty() {
            continue;
        }
        let r = if p.kind == "ollama" { call_ollama(p, &use_model, messages, tools).await } else { call_openai(p, &use_model, messages, tools).await };
        match r {
            Ok(reply) => return Ok((reply, p.label.clone(), use_model)),
            Err(e) => errors.push(e),
        }
    }
    Err(format!("Aucun fournisseur n'a pu répondre : {}", errors.join(" · ")))
}

/// Local embeddings via Ollama (`/api/embeddings`), best-effort.
pub async fn embed(providers: &[Provider], model: &str, text: &str) -> Option<Vec<f32>> {
    let p = providers.iter().find(|p| p.kind == "ollama" && p.enabled && !p.base_url.trim().is_empty())?;
    let url = format!("{}/api/embeddings", norm_base(&p.base_url));
    let resp = http(30).post(&url).json(&json!({"model": model, "prompt": text})).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
    let arr = v.get("embedding")?.as_array()?;
    Some(arr.iter().filter_map(|x| x.as_f64().map(|f| f as f32)).collect())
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
        let spec = tool_to_openai(&json!({"name": "x", "description": "d", "inputSchema": {"type": "object"}}));
        assert_eq!(spec["function"]["name"], "x");
    }
}
