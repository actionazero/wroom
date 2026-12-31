//! Local retrieval-augmented generation (RAG): searches the encrypted workspace, the local
//! library metadata, long-term memories and conversations using lexical matching (accent and
//! case insensitive) with snippet extraction. No network access is required.
use crate::agent_db::AgentStore;
use serde_json::{json, Value};
use std::path::Path;

const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_FILES: usize = 400;
const CHUNK_CHARS: usize = 900;

const TEXT_EXTS: &[&str] = &[
    "txt", "md", "markdown", "json", "jsonl", "csv", "tsv", "ts", "tsx", "js", "jsx", "py", "rs",
    "html", "htm", "css", "yaml", "yml", "toml", "sql", "sh", "bash", "zsh", "log", "srt", "vtt",
    "xml", "ini", "conf", "cfg", "env", "go", "java", "c", "h", "cpp", "hpp", "rb", "php", "vue",
    "svelte",
];

const STOPWORDS: &[&str] = &[
    "les", "des", "une", "dans", "pour", "avec", "sur", "par", "est", "sont", "que", "qui", "quoi",
    "pas", "plus", "mais", "comme", "tout", "tous", "cette", "ces", "mon", "mes", "ton", "tes",
    "son", "ses", "leur", "leurs", "nous", "vous", "ils", "elles", "elle", "avec", "sans", "sous",
    "entre", "the", "and", "for", "with", "from", "this", "that", "these", "those", "into", "onto",
    "your", "you", "are", "was", "were", "have", "has", "had", "not", "but", "all", "any", "can",
    "will", "what", "when", "where", "which", "how", "why", "who", "please", "peux", "veux",
    "faire", "fait", "dans", "sur", "au", "aux", "du", "de", "le", "la", "un", "et", "ou", "en",
    "il", "on", "se", "ce", "au", "ne", "me", "te", "lui", "nos", "vos", "a", "à", "d", "l", "s",
    "n", "y", "j",
];

/// Lowercases and strips common Latin diacritics so "résumé" matches "resume".
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        let repl = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            'œ' => 'o',
            'æ' => 'a',
            other => other,
        };
        out.push(repl);
    }
    out
}

pub fn query_terms(query: &str) -> Vec<String> {
    let norm = normalize(query);
    let mut terms: Vec<String> = Vec::new();
    let mut cur = String::new();
    for c in norm.chars() {
        if c.is_alphanumeric() || c == '_' || c == '-' {
            cur.push(c);
        } else if !cur.is_empty() {
            if cur.chars().count() >= 2
                && !STOPWORDS.contains(&cur.as_str())
                && !terms.contains(&cur)
            {
                terms.push(cur.clone());
            }
            cur.clear();
        }
    }
    if cur.chars().count() >= 2 && !STOPWORDS.contains(&cur.as_str()) && !terms.contains(&cur) {
        terms.push(cur);
    }
    terms.truncate(14);
    terms
}

fn score_normalized(norm_text: &str, terms: &[String]) -> f32 {
    if terms.is_empty() {
        return 0.0;
    }
    let hits = terms
        .iter()
        .filter(|t| norm_text.contains(t.as_str()))
        .count();
    if hits == 0 {
        return 0.0;
    }
    let coverage = hits as f32 / terms.len() as f32;
    let density = (hits as f32 / (1.0 + norm_text.len() as f32 / 600.0)).min(0.35);
    coverage + density
}

fn truncate_chars(s: &str, max: usize) -> String {
    let cleaned = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.chars().count() <= max {
        cleaned
    } else {
        let mut out: String = cleaned.chars().take(max).collect();
        out.push('…');
        out
    }
}

fn best_snippet(text: &str, terms: &[String], max_chars: usize) -> (f32, String) {
    // Split into paragraph-ish chunks with a bounded window so long files stay fast.
    let mut chunks: Vec<&str> = Vec::new();
    let mut start = 0usize;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let total = chars.len();
    let chunk = CHUNK_CHARS.max(200);
    let mut i = 0usize;
    while i < total {
        let end = (i + chunk).min(total);
        let end_byte = if end < total {
            chars[end].0
        } else {
            text.len()
        };
        chunks.push(&text[start..end_byte]);
        if end >= total {
            break;
        }
        // Prefer cutting on a newline near the end of the window.
        let candidate = &text[start..end_byte];
        if let Some(pos) = candidate.rfind('\n') {
            if pos > chunk / 3 {
                let cut = start + pos + 1;
                chunks.pop();
                chunks.push(&text[start..cut]);
                start = cut;
                i = text[..start].chars().count();
                continue;
            }
        }
        // Overlap 80 chars with the next chunk.
        let back = 80.min(chunk / 4);
        let next_i = end.saturating_sub(back);
        start = chars[next_i].0;
        i = next_i;
        let _ = start;
    }
    let mut best = (0.0f32, String::new());
    for ch in chunks {
        let s = score_normalized(&normalize(ch), terms);
        if s > best.0 {
            // Center the excerpt around the first matching term when possible.
            let excerpt = truncate_chars(ch, max_chars);
            best = (s, excerpt);
        }
    }
    best
}

fn is_text_candidate(path: &Path) -> bool {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if name.starts_with('.') {
        return false;
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    TEXT_EXTS.contains(&ext.as_str())
}

fn collect_files(root: &Path) -> Vec<(String, std::path::PathBuf)> {
    let mut out = Vec::new();
    fn walk(base: &Path, dir: &Path, depth: usize, out: &mut Vec<(String, std::path::PathBuf)>) {
        if depth > 5 || out.len() >= MAX_FILES {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if out.len() >= MAX_FILES {
                break;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.')
                || matches!(
                    name.as_str(),
                    "node_modules" | "target" | "dist" | "build" | "__pycache__"
                )
            {
                continue;
            }
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                walk(base, &path, depth + 1, out);
            } else if ft.is_file() && is_text_candidate(&path) {
                let Ok(meta) = entry.metadata() else { continue };
                if meta.len() == 0 || meta.len() > MAX_FILE_BYTES {
                    continue;
                }
                let rel = path
                    .strip_prefix(base)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| name.clone());
                out.push((rel, path));
            }
        }
    }
    walk(root, root, 0, &mut out);
    out
}

/// Searches a plain directory of text files (used for the workspace runtime view and tests).
pub fn search_workspace_in_dir(root: &Path, query: &str, limit: usize) -> Vec<Value> {
    let terms = query_terms(query);
    if terms.is_empty() || !root.is_dir() {
        return Vec::new();
    }
    let mut hits: Vec<(f32, Value)> = Vec::new();
    for (rel, path) in collect_files(root) {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.contains(&0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        let (score, snippet) = best_snippet(&text, &terms, 320);
        if score > 0.05 {
            hits.push((
                score,
                json!({
                    "kind": "workspace",
                    "ref": rel,
                    "title": rel,
                    "snippet": snippet,
                    "score": (score * 1000.0).round() / 1000.0
                }),
            ));
        }
    }
    hits.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    hits.into_iter()
        .take(limit.clamp(1, 50))
        .map(|(_, v)| v)
        .collect()
}

/// Searches the media library index (state.json) by prompt, tags and filename.
pub fn search_library_in_data_dir(data_dir: &Path, query: &str, limit: usize) -> Vec<Value> {
    let terms = query_terms(query);
    if terms.is_empty() {
        return Vec::new();
    }
    let Ok(raw) = std::fs::read_to_string(data_dir.join("state.json")) else {
        return Vec::new();
    };
    let Ok(db) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let mut hits: Vec<(f32, Value)> = Vec::new();
    for a in db
        .get("assets")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
    {
        if a.get("trashedAt").and_then(|v| v.as_i64()).is_some()
            || a.get("missing").and_then(|v| v.as_bool()).unwrap_or(false)
        {
            continue;
        }
        let prompt = a.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
        let filename = a.get("filename").and_then(|v| v.as_str()).unwrap_or("");
        let tags: Vec<String> = a
            .get("tags")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let kind = a.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let haystack = format!("{filename} {prompt} {}", tags.join(" "));
        let norm = normalize(&haystack);
        let mut score = score_normalized(&norm, &terms);
        if tags
            .iter()
            .any(|t| terms.iter().any(|q| normalize(t).contains(q.as_str())))
        {
            score += 0.25;
        }
        if score <= 0.05 {
            continue;
        }
        let title = if !filename.trim().is_empty() {
            filename.to_string()
        } else {
            truncate_chars(prompt, 80)
        };
        hits.push((
            score,
            json!({
                "kind": "library",
                "ref": a.get("id").cloned().unwrap_or(Value::Null),
                "title": title,
                "snippet": truncate_chars(prompt, 280),
                "assetKind": kind,
                "path": a.get("path").cloned().unwrap_or(Value::Null),
                "score": (score * 1000.0).round() / 1000.0
            }),
        ));
    }
    hits.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    hits.into_iter()
        .take(limit.clamp(1, 50))
        .map(|(_, v)| v)
        .collect()
}

/// Searches workspace files then library metadata (no DB access).
pub fn search_workspace_and_library(data_dir: &Path, query: &str, limit: usize) -> Vec<Value> {
    let limit = limit.clamp(1, 30);
    let mut hits = search_workspace_in_dir(&crate::sandbox::workspace_dir(data_dir), query, limit);
    let remaining = limit.saturating_sub(hits.len());
    if remaining > 0 {
        hits.extend(search_library_in_data_dir(data_dir, query, remaining));
    }
    hits.truncate(limit);
    hits
}

/// Hybrid local retrieval: workspace, library, memories, conversations, spaces, goals and
/// workflows (via the FTS index). Returns a ranked list of `{kind, ref, title, snippet, score}`.
pub fn search_all(data_dir: &Path, store: &AgentStore, query: &str, limit: usize) -> Vec<Value> {
    let limit = limit.clamp(1, 30);
    let mut hits = search_workspace_and_library(data_dir, query, limit);
    if let Ok(fts) = store.search_global(query, limit as i64) {
        for (i, item) in fts.into_iter().enumerate() {
            if hits.len() >= limit {
                break;
            }
            let score = 0.65 - (i as f32 * 0.03);
            hits.push(json!({
                "kind": item["kind"],
                "ref": item["ref"],
                "title": item["title"],
                "snippet": item["snippet"],
                "score": score
            }));
        }
    }
    hits.sort_by(|a, b| {
        b["score"]
            .as_f64()
            .unwrap_or(0.0)
            .partial_cmp(&a["score"].as_f64().unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits.truncate(limit);
    hits
}

/// Formats retrieved hits into a compact system-prompt block.
pub fn format_context(hits: &[Value]) -> String {
    let mut lines = Vec::new();
    for h in hits {
        let kind = h["kind"].as_str().unwrap_or("local");
        let title = h["title"].as_str().unwrap_or("");
        let snippet = h["snippet"].as_str().unwrap_or("");
        let r = h["ref"].as_str().unwrap_or("");
        if snippet.trim().is_empty() && title.trim().is_empty() {
            continue;
        }
        lines.push(format!(
            "- [{kind}] {title} ({r}) : {}",
            truncate_chars(snippet, 260)
        ));
    }
    lines.join("\n")
}

// ---------------------------------------------------------------- incremental vector index

fn text_chunks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let total = chars.len();
    if total == 0 {
        return out;
    }
    let chunk = 1200usize;
    let mut start = 0usize;
    while start < total {
        let end = (start + chunk).min(total);
        let end_byte = if end < total {
            chars[end].0
        } else {
            text.len()
        };
        let mut cut = end_byte;
        if end < total {
            if let Some(pos) = text[start..end_byte].rfind('\n') {
                if pos > chunk / 3 {
                    cut = start + pos + 1;
                }
            }
        }
        let piece = text[start..cut].trim();
        if piece.chars().count() >= 12 {
            out.push(piece.to_string());
        }
        if cut <= start {
            break;
        }
        start = cut;
    }
    out
}

fn chunk_hash(kind: &str, ref_id: &str, text: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(kind.as_bytes());
    h.update(b"|");
    h.update(ref_id.as_bytes());
    h.update(b"|");
    h.update(text.as_bytes());
    hex::encode(h.finalize())[..20].to_string()
}

#[derive(Clone, Debug)]
struct RagChunk {
    kind: String,
    ref_id: String,
    hash: String,
    text: String,
}

/// Extracts indexable chunks from the workspace text files and library metadata.
pub fn collect_chunks(data_dir: &Path) -> Vec<RagChunk> {
    let mut out: Vec<RagChunk> = Vec::new();
    let ws = crate::sandbox::workspace_dir(data_dir);
    for (rel, path) in collect_files(&ws) {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.contains(&0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        for piece in text_chunks(&text) {
            let hash = chunk_hash("workspace", &rel, &piece);
            out.push(RagChunk {
                kind: "workspace".into(),
                ref_id: rel.clone(),
                hash,
                text: piece,
            });
            if out.len() >= 1600 {
                break;
            }
        }
        if out.len() >= 1600 {
            break;
        }
    }
    if let Ok(raw) = std::fs::read_to_string(data_dir.join("state.json")) {
        if let Ok(db) = serde_json::from_str::<Value>(&raw) {
            for a in db
                .get("assets")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
            {
                if a.get("trashedAt").and_then(|v| v.as_i64()).is_some()
                    || a.get("missing").and_then(|v| v.as_bool()).unwrap_or(false)
                {
                    continue;
                }
                let id = a.get("id").and_then(|v| v.as_str()).unwrap_or("");
                if id.is_empty() {
                    continue;
                }
                let prompt = a.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
                let filename = a.get("filename").and_then(|v| v.as_str()).unwrap_or("");
                let kind = a.get("kind").and_then(|v| v.as_str()).unwrap_or("");
                let tags: Vec<String> = a
                    .get("tags")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let text = format!(
                    "{} | {} | tags: {} | type: {}",
                    filename.trim(),
                    prompt.trim(),
                    tags.join(", "),
                    kind
                );
                if text.trim().chars().count() >= 8 {
                    let hash = chunk_hash("library", id, &text);
                    out.push(RagChunk {
                        kind: "library".into(),
                        ref_id: id.to_string(),
                        hash,
                        text: truncate_chars(&text, 1200),
                    });
                }
            }
        }
    }
    out
}

fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..a.len() {
        dot += a[i] * b[i];
        na += a[i] * a[i];
        nb += b[i] * b[i];
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

fn vector_embed_text(text: &str) -> String {
    truncate_chars(text, 2000)
}

fn plan_vector_diff(store: &AgentStore, chunks: &[RagChunk]) -> (Vec<RagChunk>, Vec<i64>) {
    let existing = store.rag_vectors_all();
    let mut existing_keys = std::collections::HashSet::new();
    let mut stale_ids = Vec::new();
    let valid: std::collections::HashSet<String> = chunks
        .iter()
        .map(|c| format!("{}|{}|{}", c.kind, c.ref_id, c.hash))
        .collect();
    for row in &existing {
        let kind = row["kind"].as_str().unwrap_or("");
        let ref_id = row["ref"].as_str().unwrap_or("");
        let hash = row["chunkHash"].as_str().unwrap_or("");
        let key = format!("{kind}|{ref_id}|{hash}");
        if matches!(kind, "workspace" | "library") && !valid.contains(&key) {
            if let Some(id) = row["id"].as_i64() {
                stale_ids.push(id);
            }
        } else {
            existing_keys.insert(key);
        }
    }
    let pending: Vec<RagChunk> = chunks
        .iter()
        .filter(|c| !existing_keys.contains(&format!("{}|{}|{}", c.kind, c.ref_id, c.hash)))
        .cloned()
        .collect();
    (pending, stale_ids)
}

/// Synchronous incremental indexing with an injected embedder (used by tests and offline tools).
pub fn index_vectors_sync(
    data_dir: &Path,
    store: &AgentStore,
    max_embeds: usize,
    embed: &mut dyn FnMut(&str) -> Option<Vec<f32>>,
) -> Value {
    let chunks = collect_chunks(data_dir);
    let (pending, delete_ids) = plan_vector_diff(store, &chunks);
    let max_embeds = max_embeds.max(1);
    let mut upserts: Vec<(String, String, String, String, Vec<f32>)> = Vec::new();
    let mut attempted = 0usize;
    let mut embed_failed = false;
    for c in pending.iter() {
        if attempted >= max_embeds {
            break;
        }
        attempted += 1;
        match embed(&vector_embed_text(&c.text)) {
            Some(emb) if !emb.is_empty() => {
                upserts.push((
                    c.kind.clone(),
                    c.ref_id.clone(),
                    c.hash.clone(),
                    c.text.clone(),
                    emb,
                ));
            }
            _ => {
                embed_failed = true;
                break;
            }
        }
    }
    let _ = store.rag_vectors_apply(&upserts, &delete_ids);
    json!({
        "indexed": upserts.len(),
        "removed": delete_ids.len(),
        "pending": pending.len().saturating_sub(attempted),
        "total": store.rag_vectors_count(),
        "embedded": !embed_failed && !upserts.is_empty(),
        "chunks": chunks.len()
    })
}

/// Async incremental indexing using the configured Ollama embedding model (best effort).
pub async fn index_vectors(
    data_dir: &Path,
    store: &AgentStore,
    providers: &[crate::models::Provider],
    model: &str,
    max_embeds: usize,
) -> Value {
    let chunks = collect_chunks(data_dir);
    let (pending, delete_ids) = plan_vector_diff(store, &chunks);
    let max_embeds = max_embeds.max(1);
    let mut upserts: Vec<(String, String, String, String, Vec<f32>)> = Vec::new();
    let mut attempted = 0usize;
    let mut embed_failed = false;
    for c in pending.iter() {
        if attempted >= max_embeds {
            break;
        }
        attempted += 1;
        match crate::agent_llm::embed(providers, model, &vector_embed_text(&c.text)).await {
            Some(emb) if !emb.is_empty() => {
                upserts.push((
                    c.kind.clone(),
                    c.ref_id.clone(),
                    c.hash.clone(),
                    c.text.clone(),
                    emb,
                ));
            }
            _ => {
                embed_failed = true;
                break;
            }
        }
    }
    let _ = store.rag_vectors_apply(&upserts, &delete_ids);
    json!({
        "indexed": upserts.len(),
        "removed": delete_ids.len(),
        "pending": pending.len().saturating_sub(attempted),
        "total": store.rag_vectors_count(),
        "embedded": !embed_failed && !upserts.is_empty(),
        "chunks": chunks.len()
    })
}

/// Semantic search over the vector index with a query embedding.
pub fn search_vectors(store: &AgentStore, query_embedding: &[f32], limit: usize) -> Vec<Value> {
    let mut scored: Vec<(f32, Value)> = Vec::new();
    for row in store.rag_vectors_all() {
        let emb: Vec<f32> = row["embedding"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_f64().map(|f| f as f32))
                    .collect()
            })
            .unwrap_or_default();
        let score = cosine_similarity(query_embedding, &emb);
        if score > 0.28 {
            let text = row["text"].as_str().unwrap_or("");
            let kind = row["kind"].as_str().unwrap_or("local");
            let ref_id = row["ref"].as_str().unwrap_or("");
            let title = if kind == "workspace" {
                ref_id.to_string()
            } else {
                truncate_chars(text, 70)
            };
            scored.push((
                score,
                json!({
                    "kind": kind,
                    "ref": ref_id,
                    "title": title,
                    "snippet": truncate_chars(text, 320),
                    "score": ((score * 0.9) * 1000.0).round() / 1000.0,
                    "semantic": true
                }),
            ));
        }
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored
        .into_iter()
        .take(limit.clamp(1, 30))
        .map(|(_, v)| v)
        .collect()
}

/// Hybrid retrieval: lexical workspace/library/FTS hits merged with semantic vector hits.
pub async fn search_hybrid(
    data_dir: &Path,
    store: &AgentStore,
    providers: &[crate::models::Provider],
    embedding_model: &str,
    query: &str,
    limit: usize,
) -> Value {
    let limit = limit.clamp(1, 30);
    let lexical = search_all(data_dir, store, query, limit);
    let qemb = crate::agent_llm::embed(providers, embedding_model, query).await;
    let semantic = qemb
        .as_ref()
        .map(|e| search_vectors(store, e, limit * 2))
        .unwrap_or_default();
    let mut merged: Vec<Value> = Vec::new();
    let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for h in lexical.iter().chain(semantic.iter()) {
        let key = format!(
            "{}|{}",
            h["kind"].as_str().unwrap_or(""),
            h["ref"].as_str().unwrap_or("")
        );
        let score = h["score"].as_f64().unwrap_or(0.0);
        if let Some(&i) = index.get(&key) {
            let prev = merged[i]["score"].as_f64().unwrap_or(0.0);
            if score > prev {
                if let Some(obj) = merged[i].as_object_mut() {
                    obj.insert("score".into(), json!(score));
                    if h["semantic"].as_bool() == Some(true) {
                        obj.insert("semantic".into(), json!(true));
                    }
                }
            }
            if let Some(obj) = merged[i].as_object_mut() {
                let boosted = (prev.max(score) + 0.12).min(1.0);
                obj.insert("score".into(), json!((boosted * 1000.0).round() / 1000.0));
            }
        } else {
            index.insert(key, merged.len());
            merged.push(h.clone());
        }
    }
    merged.sort_by(|a, b| {
        b["score"]
            .as_f64()
            .unwrap_or(0.0)
            .partial_cmp(&a["score"].as_f64().unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    merged.truncate(limit);
    json!({"items": merged, "embedded": qemb.is_some(), "semanticCount": semantic.len()})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_accents_and_extracts_terms() {
        assert_eq!(normalize("Résumé Élève"), "resume eleve");
        let terms = query_terms("Où est le résumé du projet Alpha ?");
        assert!(terms.contains(&"resume".to_string()));
        assert!(terms.contains(&"projet".to_string()));
        assert!(terms.contains(&"alpha".to_string()));
        assert!(!terms.contains(&"le".to_string()));
    }

    #[test]
    fn searches_workspace_files_and_returns_snippet() {
        let base = std::env::temp_dir().join(format!(
            "wroom-rag-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(base.join("notes")).unwrap();
        std::fs::write(
            base.join("notes/plan.md"),
            "# Plan de lancement\nLe budget marketing du projet Alpha est de 12000 euros.\n",
        )
        .unwrap();
        std::fs::write(base.join("autre.txt"), "Rien à voir ici, juste du texte.").unwrap();
        let hits = search_workspace_in_dir(&base, "budget projet Alpha", 5);
        assert!(!hits.is_empty());
        assert_eq!(hits[0]["kind"], "workspace");
        assert_eq!(hits[0]["ref"], "notes/plan.md");
        assert!(hits[0]["snippet"].as_str().unwrap().contains("12000"));
        let empty = search_workspace_in_dir(&base, "x", 5);
        assert!(empty.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn format_context_lists_hits() {
        let hits = vec![
            json!({"kind":"library","ref":"ast_1","title":"portrait.png","snippet":"Portrait studio"}),
        ];
        let txt = format_context(&hits);
        assert!(txt.contains("[library] portrait.png (ast_1)"));
    }
    #[test]
    fn incremental_vector_index_updates_and_searches() {
        use crate::agent_db::AgentStore;
        use sha2::{Digest, Sha256};
        let base = std::env::temp_dir().join(format!(
            "wroom-vec-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(base.join(".workspace-runtime/notes"));
        let _ = std::fs::create_dir_all(base.join("docs"));
        std::fs::write(
            base.join(".workspace-runtime/notes/alpha.md"),
            "Le projet Alpha contient un budget marketing détaillé et un calendrier de lancement.",
        )
        .unwrap();
        std::fs::write(
            base.join(".workspace-runtime/notes/beta.md"),
            "Le projet Beta concerne uniquement la maintenance du serveur.",
        )
        .unwrap();
        std::fs::write(
            base.join("state.json"),
            r#"{"assets":[{"id":"ast_1","kind":"image","prompt":"Portrait studio Alpha","tags":["portrait"],"trashedAt":null,"missing":false}]}"#,
        )
        .unwrap();
        let store = AgentStore::new(&base);
        store.init().unwrap();
        let mut embed_alpha = |text: &str| -> Option<Vec<f32>> {
            if text.to_lowercase().contains("alpha") {
                Some(vec![1.0, 0.0, 0.0])
            } else {
                Some(vec![0.0, 1.0, 0.0])
            }
        };
        let first = index_vectors_sync(&base, &store, 50, &mut embed_alpha);
        assert_eq!(first["indexed"], 3);
        assert_eq!(first["total"], 3);
        let second = index_vectors_sync(&base, &store, 50, &mut embed_alpha);
        assert_eq!(second["indexed"], 0);
        assert_eq!(second["total"], 3);
        let hits = search_vectors(&store, &[1.0, 0.0, 0.0], 5);
        assert!(!hits.is_empty());
        assert!(hits
            .iter()
            .any(|h| h["ref"] == "notes/alpha.md" || h["ref"] == "ast_1"));
        let _ = Sha256::new();
        // Modify one file: only its changed chunk is re-indexed, old chunk removed.
        std::fs::write(
            base.join(".workspace-runtime/notes/beta.md"),
            "Le projet Beta est maintenant lié au projet Alpha pour la campagne.",
        )
        .unwrap();
        let mut embed_alpha2 = |text: &str| -> Option<Vec<f32>> {
            if text.to_lowercase().contains("alpha") {
                Some(vec![1.0, 0.0, 0.0])
            } else {
                Some(vec![0.0, 1.0, 0.0])
            }
        };
        let third = index_vectors_sync(&base, &store, 50, &mut embed_alpha2);
        assert!(third["indexed"].as_u64().unwrap() >= 1);
        assert!(third["removed"].as_u64().unwrap() >= 1);
        // Deleted state.json metadata is pruned on the next index pass.
        let _ = std::fs::remove_file(base.join("state.json"));
        let mut embed_alpha3 = |text: &str| -> Option<Vec<f32>> {
            if text.to_lowercase().contains("alpha") {
                Some(vec![1.0, 0.0, 0.0])
            } else {
                Some(vec![0.0, 1.0, 0.0])
            }
        };
        let fourth = index_vectors_sync(&base, &store, 50, &mut embed_alpha3);
        assert!(fourth["removed"].as_u64().unwrap() >= 1);
        let _ = std::fs::remove_dir_all(&base);
    }
}
