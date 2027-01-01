//! Sentinel local : classification de risque des outils et application des capacités
//! pré-autorisées (outil + site + quota + expiration). Les règles déterministes de l'agent
//! (politique `deny`, garde-fou achats) restent prioritaires : une capacité ne peut jamais
//! contourner un refus explicite ni un achat/paiement, qui exige toujours une validation humaine.
use crate::agent_db::AgentStore;
use serde_json::{json, Value};

/// Niveau de risque utilisé pour l'audit et l'affichage des capacités.
pub fn risk_level(tool: &str) -> &'static str {
    match tool {
        "web_fetch" | "web_search" | "read_file" | "list_files" | "memory_search"
        | "memory_save" | "local_search" | "places_search" | "browser_read"
        | "browser_snapshot" | "browser_screenshot" | "browser_tabs" | "library_search"
        | "media_job_status" | "ocr_image" | "voice_transcribe" => "read",
        "write_file" | "delete_file" | "create_document" | "edit_image" | "generate_image"
        | "generate_video" | "browser_click" | "browser_type" | "browser_key" | "browser_open"
        | "browser_new_tab" | "browser_select" | "browser_scroll" | "browser_wait" => "write",
        "run_shell"
        | "run_python"
        | "skill_create"
        | "computer_screenshot"
        | "computer_click"
        | "computer_type_text"
        | "computer_press_key"
        | "computer_cursor_move" => "system",
        _ if tool.starts_with("computer_") || tool.starts_with("skill_") => "system",
        _ if tool.starts_with("browser_") => "write",
        _ => "external",
    }
}

/// Vrai si l'outil est considéré comme sensible (journalisé/affiché comme tel).
pub fn is_sensitive(tool: &str) -> bool {
    !matches!(risk_level(tool), "read")
}

/// Normalise un domaine/site (minuscules, sans schéma, chemin, port ni www.).
pub fn normalize_site(raw: &str) -> String {
    let mut s = raw.trim().to_ascii_lowercase();
    for p in ["https://", "http://"] {
        if let Some(rest) = s.strip_prefix(p) {
            s = rest.to_string();
        }
    }
    let host = s.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or("").trim_matches('.');
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

/// Décide si une capacité peut auto-autoriser un appel. Retourne `None` (fail-closed) en cas
/// d'erreur de lecture/écriture de la base : l'appel suivra alors le flux d'approbation normal.
pub fn try_capability(
    store: &AgentStore,
    tool: &str,
    site: Option<&str>,
    purchase_intent: bool,
    now: i64,
) -> Option<Value> {
    if purchase_intent {
        return None;
    }
    match store.capability_consume(tool, site, now) {
        Ok(v) => v,
        Err(_) => None,
    }
}

/// Décrit une capacité consommée pour l'audit et les événements UI.
pub fn capability_audit(capability: &Value) -> String {
    let label = capability["label"].as_str().unwrap_or("");
    let tool = capability["tool"].as_str().unwrap_or("");
    let site = capability["site"].as_str().unwrap_or("");
    let used = capability["used"].as_i64().unwrap_or(0);
    let max = capability["maxUses"].as_i64().unwrap_or(0);
    let quota = if max == 0 {
        format!("{used}/illimité")
    } else {
        format!("{used}/{max}")
    };
    let name = if label.is_empty() {
        capability["id"].as_str().unwrap_or("capacité")
    } else {
        label
    };
    format!(
        "Capacité Sentinel « {name} » utilisée pour {tool}{} ({quota})",
        if site.is_empty() {
            String::new()
        } else {
            format!(" sur {site}")
        }
    )
}

pub fn sentinel_event(run_id: &str, session_id: &str, tool: &str, capability: &Value) -> Value {
    json!({
        "runId": run_id,
        "sessionId": session_id,
        "tool": tool,
        "risk": risk_level(tool),
        "capabilityId": capability["id"],
        "label": capability["label"],
        "used": capability["used"],
        "maxUses": capability["maxUses"],
        "remaining": capability["remaining"],
        "message": capability_audit(capability)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::now_ms;

    fn temp_store(tag: &str) -> AgentStore {
        let base = std::env::temp_dir().join(format!(
            "wroom-sentinel-{tag}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::create_dir_all(&base);
        let store = AgentStore::new(&base);
        store.init().unwrap();
        store
    }

    #[test]
    fn classifies_tool_risk() {
        assert_eq!(risk_level("library_search"), "read");
        assert_eq!(risk_level("generate_image"), "write");
        assert_eq!(risk_level("library_publish"), "external");
        assert_eq!(risk_level("run_shell"), "system");
        assert_eq!(risk_level("computer_click"), "system");
        assert!(is_sensitive("library_publish"));
        assert!(!is_sensitive("read_file"));
        assert_eq!(
            normalize_site("https://www.Instagram.com:443/abc?x=1"),
            "instagram.com"
        );
    }

    #[test]
    fn capability_matches_tool_site_quota_and_expiry_fail_closed_for_purchases() {
        let store = temp_store("consume");
        // Capacité limitée à 1 utilisation sur instagram.com.
        let cap = store
            .capability_create(
                "library_publish",
                "https://www.instagram.com/",
                "Publication Aube",
                1,
                Some(24),
            )
            .unwrap();
        assert_eq!(cap["active"], true);
        assert_eq!(cap["site"], "instagram.com");
        // Un autre site ne correspond pas.
        assert!(store
            .capability_consume("library_publish", Some("facebook.com"), now_ms())
            .unwrap()
            .is_none());
        // Un achat ne consomme jamais de capacité.
        assert!(try_capability(
            &store,
            "library_publish",
            Some("instagram.com"),
            true,
            now_ms()
        )
        .is_none());
        // Le bon site consomme l'unique utilisation.
        let used = try_capability(
            &store,
            "library_publish",
            Some("instagram.com"),
            false,
            now_ms(),
        )
        .unwrap();
        assert_eq!(used["used"], 1);
        assert_eq!(used["remaining"], 0);
        // Quota épuisé → plus d'auto-autorisation.
        assert!(try_capability(
            &store,
            "library_publish",
            Some("instagram.com"),
            false,
            now_ms()
        )
        .is_none());

        // Capacité sans site ni quota, mais expirée.
        let expired = store
            .capability_create("generate_video", "", "Tests vidéo", 0, Some(1))
            .unwrap();
        assert_eq!(expired["active"], true);
        let later = now_ms() + 2 * 3_600_000;
        assert!(store
            .capability_consume("generate_video", None, later)
            .unwrap()
            .is_none());
        assert!(store
            .capability_revoke(expired["id"].as_str().unwrap())
            .unwrap());
        // Capacité sans site ni quota : consommée, puis révoquée immédiatement.
        let active = store
            .capability_create("browser_open", "", "Navigateur", 0, None)
            .unwrap();
        assert!(store
            .capability_consume("browser_open", None, now_ms())
            .unwrap()
            .is_some());
        assert!(store
            .capability_revoke(active["id"].as_str().unwrap())
            .unwrap());
        assert!(store
            .capability_consume("browser_open", None, now_ms())
            .unwrap()
            .is_none());
        let all = store.capabilities_list(true);
        assert!(all
            .iter()
            .any(|c| c["id"] == expired["id"] && c["active"] == false));
        assert!(all
            .iter()
            .any(|c| c["id"] == active["id"] && c["active"] == false));
        // Nettoyage des événements : le message d'audit mentionne la capacité.
        let c = store
            .capability_create("generate_image", "", "Visuels", 2, None)
            .unwrap();
        let msg = capability_audit(&c);
        assert!(msg.contains("Visuels") && msg.contains("generate_image") && msg.contains("0/2"));
    }
}
