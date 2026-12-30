//! In-memory live token stream per agent run, consumed by the REST SSE endpoint (PWA).
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn streams() -> &'static Mutex<HashMap<String, String>> {
    static MAP: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn append(run_id: &str, delta: &str) {
    if let Ok(mut map) = streams().lock() {
        let entry = map.entry(run_id.to_string()).or_default();
        entry.push_str(delta);
        if entry.len() > 200_000 {
            let mut cut = entry.len() - 200_000;
            while cut < entry.len() && !entry.is_char_boundary(cut) {
                cut += 1;
            }
            entry.drain(..cut);
        }
    }
}

pub fn get(run_id: &str) -> String {
    streams()
        .lock()
        .ok()
        .and_then(|map| map.get(run_id).cloned())
        .unwrap_or_default()
}

pub fn clear(run_id: &str) {
    if let Ok(mut map) = streams().lock() {
        map.remove(run_id);
    }
}
