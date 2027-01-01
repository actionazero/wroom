//! Built-in tools of the Wroom agent: workspace files, sandboxed shell/Python, web, browser,
//! documents, OCR, voice, memory, goals, workflows, Computer Use, custom skills, connectors and MCP.
use crate::agent_db::AgentStore;
use crate::models::Provider;
use crate::sandbox::{self, binary_available, truncate_chars};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub struct ToolCtx<'a> {
    pub app: &'a AppHandle,
    pub store: &'a AgentStore,
    pub data_dir: &'a Path,
    pub providers: &'a [Provider],
    pub run_id: &'a str,
}

// ---------------------------------------------------------------- policy defaults

/// Safe read-only tools run without asking; mutating / external / local-control tools ask by default.
pub fn default_policy(tool: &str) -> &'static str {
    match tool {
        "update_plan"
        | "list_files"
        | "read_file"
        | "web_fetch"
        | "web_search"
        | "browser_open"
        | "browser_read"
        | "browser_screenshot"
        | "browser_tabs"
        | "browser_new_tab"
        | "browser_scroll"
        | "browser_wait"
        | "browser_snapshot"
        | "browser_downloads"
        | "create_document"
        | "ocr_image"
        | "memory_save"
        | "memory_search"
        | "local_search"
        | "places_search"
        | "reminder_create"
        | "reminder_list"
        | "reminder_delete"
        | "goal_list"
        | "goal_add"
        | "goal_update"
        | "workflow_list"
        | "voice_speak"
        | "voice_transcribe"
        | "rss_latest"
        | "calendar_upcoming"
        | "calendar_add_event"
        | "github_notifications"
        | "github_search_issues"
        | "notion_search"
        | "email_list"
        | "email_read"
        | "telegram_send_message"
        | "discord_send_message"
        | "slack_send_message"
        | "whatsapp_send_message"
        | "instagram_profile"
        | "instagram_list_media"
        | "meta_ads_insights"
        | "meta_ads_campaigns"
        | "facebook_page_info"
        | "hubspot_contacts_search"
        | "hubspot_deals_list"
        | "xero_invoices_list"
        | "xero_contacts_list"
        | "slack_read_messages"
        | "discord_read_messages"
        | "gmail_list"
        | "gmail_read"
        | "outlook_list"
        | "outlook_read"
        | "gmail_labels"
        | "gmail_thread"
        | "gmail_drafts"
        | "outlook_folders"
        | "outlook_thread"
        | "outlook_drafts"
        | "drive_list"
        | "drive_download"
        | "dropbox_list"
        | "dropbox_download"
        | "stripe_list_customers"
        | "stripe_list_payments"
        | "paypal_transactions"
        | "poppy_manifest"
        | "poppy_call"
        | "vm_status"
        | "space_list"
        | "space_get"
        | "space_create"
        | "space_update"
        | "idea_list"
        | "idea_add"
        | "library_search"
        | "edit_image"
        | "media_job_status" => "allow",
        "write_file"
        | "delete_file"
        | "run_shell"
        | "run_python"
        | "browser_click"
        | "browser_type"
        | "browser_key"
        | "browser_select"
        | "workflow_create"
        | "skill_create"
        | "email_send"
        | "webhook_post"
        | "github_create_issue"
        | "notion_create_page"
        | "instagram_publish_image"
        | "calendar_delete_event"
        | "vm_exec"
        | "vm_upload"
        | "vm_download"
        | "facebook_page_post"
        | "hubspot_create_contact"
        | "gmail_send"
        | "outlook_send"
        | "gmail_draft_create"
        | "gmail_draft_send"
        | "outlook_draft_create"
        | "outlook_draft_send"
        | "drive_upload"
        | "dropbox_upload"
        | "generate_image"
        | "generate_video"
        | "library_publish" => "ask",
        _ if tool.starts_with("computer_") => "ask",
        _ if tool.starts_with("skill_") => "ask",
        _ if tool.starts_with("mcp__") => "ask",
        _ => "ask",
    }
}

// ---------------------------------------------------------------- definitions

fn spec(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"name": name, "description": description, "inputSchema": {"type": "object", "properties": properties, "required": required}})
}

pub fn builtin_defs() -> Vec<Value> {
    vec![
        spec("update_plan", "Afficher ou mettre à jour le plan de travail (étapes et étape en cours). À utiliser pour les tâches en plusieurs étapes.", json!({"steps": {"type": "array", "items": {"type": "string"}}, "current": {"type": "number"}, "note": {"type": "string"}}), &["steps"]),
        spec("list_files", "Lister les fichiers du dossier de travail (workspace).", json!({"path": {"type": "string"}}), &[]),
        spec("read_file", "Lire un fichier texte du dossier de travail.", json!({"path": {"type": "string"}, "max_chars": {"type": "number"}}), &["path"]),
        spec("write_file", "Écrire (ou remplacer) un fichier dans le dossier de travail.", json!({"path": {"type": "string"}, "content": {"type": "string"}}), &["path", "content"]),
        spec("delete_file", "Supprimer un fichier du dossier de travail.", json!({"path": {"type": "string"}}), &["path"]),
        spec("run_shell", "Exécuter une commande shell dans une sandbox bubblewrap (workspace monté sur /workspace, réseau coupé par défaut).", json!({"command": {"type": "string"}, "timeout_s": {"type": "number"}, "network": {"type": "boolean"}}), &["command"]),
        spec("run_python", "Exécuter du Python dans la sandbox bubblewrap (workspace /workspace).", json!({"code": {"type": "string"}, "timeout_s": {"type": "number"}}), &["code"]),
        spec("web_fetch", "Récupérer une page http(s) et en extraire le texte lisible.", json!({"url": {"type": "string"}, "max_chars": {"type": "number"}}), &["url"]),
        spec("web_search", "Rechercher sur le web (DuckDuckGo ou SearXNG configuré).", json!({"query": {"type": "string"}, "max_results": {"type": "number"}}), &["query"]),
        spec("browser_open", "Ouvrir une URL dans le navigateur Chromium piloté de Wroom.", json!({"url": {"type": "string"}}), &["url"]),
        spec("browser_read", "Lire le titre, le texte, les liens et les éléments interactifs de la page courante.", json!({"max_chars": {"type": "number"}}), &[]),
        spec("browser_click", "Cliquer sur un élément de la page (sélecteur CSS ou texte visible).", json!({"selector": {"type": "string"}, "text": {"type": "string"}}), &[]),
        spec("browser_type", "Saisir du texte dans un champ (sélecteur CSS optionnel), avec validation éventuelle.", json!({"selector": {"type": "string"}, "text": {"type": "string"}, "submit": {"type": "boolean"}}), &["text"]),
        spec("browser_key", "Appuyer sur une touche dans la page (enter, tab, escape, arrowdown, pagedown…).", json!({"key": {"type": "string"}}), &["key"]),
        spec("browser_screenshot", "Capturer la page courante en PNG dans le dossier des captures.", json!({"path": {"type": "string"}}), &[]),
        spec("browser_tabs", "Lister les onglets ouverts du navigateur piloté.", json!({}), &[]),
        spec("browser_new_tab", "Ouvrir un nouvel onglet dans le navigateur piloté.", json!({"url": {"type": "string"}}), &[]),
        spec("browser_scroll", "Défiler la page courante (dy en pixels, positif = bas).", json!({"dy": {"type": "number"}}), &["dy"]),
        spec("browser_wait", "Attendre qu'un sélecteur CSS ou un texte apparaisse dans la page.", json!({"selector": {"type": "string"}, "text": {"type": "string"}, "timeout_ms": {"type": "number"}}), &[]),
        spec("browser_select", "Choisir une valeur dans une liste déroulante (sélecteur CSS).", json!({"selector": {"type": "string"}, "value": {"type": "string"}}), &["selector", "value"]),
        spec("browser_snapshot", "Obtenir un instantané de l'arbre d'accessibilité de la page (rôles et noms des éléments) pour cibler les interactions plus sûrement.", json!({}), &[]),
        spec("browser_downloads", "Lister les fichiers téléchargés par le navigateur et mettre en quarantaine ceux aux extensions dangereuses (exécutables, scripts, etc.).", json!({}), &[]),
        spec("create_document", "Créer un document (md, html, pdf, docx, xlsx, pptx, txt) dans le dossier Documents de Wroom.", json!({"format": {"type": "string"}, "title": {"type": "string"}, "content": {"type": "string"}, "rows": {"type": "array"}}), &["format", "title"]),
        spec("library_search", "Rechercher des médias (images et vidéos) dans la Bibliothèque Wroom par prompt, type, tag ou favori. Retourne les identifiants et métadonnées à réutiliser avec edit_image, generate_image (reference_asset_ids) ou library_publish.", json!({"query": {"type": "string", "description": "Texte à rechercher dans les prompts"}, "kind": {"type": "string", "enum": ["image", "video"]}, "tag": {"type": "string"}, "favorite": {"type": "boolean"}, "sort": {"type": "string", "enum": ["newest", "oldest", "largest", "smallest", "longest", "shortest"]}, "limit": {"type": "number", "description": "Nombre de résultats (défaut 8, max 30)"}, "include_images": {"type": "boolean", "description": "Joindre jusqu'à 2 images des premiers résultats à l'observation visuelle (défaut false)"}}), &[]),
        spec("generate_image", "Générer une image avec le fournisseur d'images configuré (OpenRouter ou compatible) et l'enregistrer dans la Bibliothèque. La ou les images produites sont jointes à l'observation pour que tu puisses les inspecter. Peut consommer des crédits : demande l'approbation. Pour utiliser un média existant comme référence, passe son identifiant dans reference_asset_ids.", json!({"prompt": {"type": "string", "description": "Description détaillée de l'image à générer"}, "reference_asset_ids": {"type": "array", "items": {"type": "string"}, "description": "Identifiants de médias de la Bibliothèque à utiliser comme références (optionnel)"}, "wait_seconds": {"type": "number", "description": "Durée d'attente max avant de rendre la main (5–185 s, défaut 170)"}}), &["prompt"]),
        spec("generate_video", "Générer une vidéo (texte ou image de référence) avec le fournisseur vidéo configuré et l'enregistrer dans la Bibliothèque. L'image clé de la vidéo est jointe à l'observation. Peut consommer des crédits et prendre du temps : demande l'approbation ; si la génération continue, utilise media_job_status avec le jobId.", json!({"prompt": {"type": "string", "description": "Description détaillée de la vidéo ou du mouvement"}, "reference_asset_ids": {"type": "array", "items": {"type": "string"}, "description": "Identifiant d'une image de la Bibliothèque pour une vidéo image → vidéo (optionnel)"}, "duration_s": {"type": "number", "enum": [4, 5, 6, 8, 10, 15, 20, 30], "description": "Durée souhaitée en secondes (défaut 5)"}, "resolution": {"type": "string", "enum": ["480p", "720p", "1080p"]}, "aspect_ratio": {"type": "string", "enum": ["16:9", "9:16", "1:1"]}, "wait_seconds": {"type": "number", "description": "Durée d'attente max avant de rendre la main (5–185 s, défaut 170)"}}), &["prompt"]),
        spec("media_job_status", "Vérifier l'état d'une génération d'image ou de vidéo lancée par generate_image/generate_video (jobId) et récupérer les médias produits.", json!({"job_id": {"type": "string"}}), &["job_id"]),
        spec("edit_image", "Éditer localement une image de la Bibliothèque sans consommer de crédit : retouche (auto-niveaux, luminosité, contraste, saturation, chaleur, netteté), upscale Lanczos ×2–×4, ou recadrage au format d'un réseau social. Crée un nouveau média dérivé (l'original est conservé) et joint le résultat à l'observation.", json!({"asset_id": {"type": "string"}, "operation": {"type": "string", "enum": ["retouch", "upscale", "social"]}, "auto": {"type": "boolean"}, "brightness": {"type": "number"}, "contrast": {"type": "number"}, "saturation": {"type": "number"}, "warmth": {"type": "number"}, "sharpen": {"type": "number"}, "factor": {"type": "number", "description": "Upscale : facteur 2, 3 ou 4"}, "max_dimension": {"type": "number", "description": "Upscale : dimension maximale (64–16384 px)"}, "preset": {"type": "string", "enum": ["instagram_post", "instagram_story", "instagram_reel", "tiktok", "youtube_thumb", "youtube_video", "x_post", "facebook_post", "linkedin_post", "pinterest_pin"], "description": "Format réseau social pour operation=social"}, "format": {"type": "string", "enum": ["jpeg", "png", "webp"]}}), &["asset_id", "operation"]),
        spec("library_publish", "Publier un média de la Bibliothèque sur Instagram (photo ou Reels via URL publique temporaire) ou sur une Page Facebook (upload multipart local). Action externe et irréversible : demande l'approbation de l'utilisateur et nécessite un connecteur Meta configuré.", json!({"asset_id": {"type": "string"}, "target": {"type": "string", "enum": ["instagram", "facebook"]}, "caption": {"type": "string", "description": "Légende (max 2200 caractères pour Instagram)"}, "connector_id": {"type": "string", "description": "Connecteur à utiliser (optionnel)"}, "public_base_url": {"type": "string", "description": "URL publique de base pour Instagram (optionnel, sinon tunnel Wroom)"}}), &["asset_id", "target", "caption"]),
        spec("ocr_image", "Extraire le texte d'une image du workspace avec tesseract.", json!({"path": {"type": "string"}, "lang": {"type": "string"}}), &["path"]),
        spec("voice_transcribe", "Transcrire un fichier audio/vidéo du workspace avec whisper.cpp (ou enregistrer quelques secondes si aucun chemin).", json!({"path": {"type": "string"}, "seconds": {"type": "number"}}), &[]),
        spec("voice_speak", "Lire un texte à voix haute (espeak-ng ou Piper configuré).", json!({"text": {"type": "string"}, "lang": {"type": "string"}}), &["text"]),
        spec("memory_save", "Enregistrer une information en mémoire long terme.", json!({"text": {"type": "string"}, "tags": {"type": "string"}}), &["text"]),
        spec("memory_search", "Rechercher dans la mémoire long terme.", json!({"query": {"type": "string"}, "limit": {"type": "number"}}), &["query"]),
        spec("local_search", "Recherche locale hybride (sans réseau) dans le workspace, la bibliothèque de médias, les souvenirs, les conversations, les espaces, les objectifs et les automatisations. À utiliser pour retrouver des fichiers, documents ou informations déjà présents dans Wroom.", json!({"query": {"type": "string"}, "limit": {"type": "number"}}), &["query"]),
        spec("places_search", "Rechercher de vrais lieux autour de la position enregistrée de l'utilisateur (ou détectée par IP et mise en cache) : restaurants, cafés, boulangeries, pharmacies, supermarchés, hôtels, etc. Utilise Google Places si une clé est configurée (nom, adresse, distance, note, avis, ouvert maintenant, prix, horaires, téléphone, site, lien carte), sinon repli OpenStreetMap (sans notes/avis). À utiliser directement pour « j'ai faim » (query « restaurant »), « près de moi », « où manger », « bon restaurant », « ouvert maintenant » : ne redemande ni la ville ni le type de lieu, la position est réutilisée automatiquement.", json!({"query": {"type": "string", "description": "Type de lieu ou besoin, ex. restaurant, café, boulangerie, pharmacie, restaurant marocain, pizza (défaut : restaurant)"}, "location": {"type": "string", "description": "Ville/quartier facultatif ; vide = position enregistrée (userLocation/userLat/userLon) ou détection IP mise en cache"}, "radius_m": {"type": "number", "description": "Rayon en mètres (défaut 1500, max 10000)"}, "limit": {"type": "number", "description": "Nombre de résultats (défaut 5, max 10)"}, "open_now": {"type": "boolean", "description": "Filtre les lieux ouverts maintenant"}}), &[]),
        spec("reminder_create", "Créer un rappel naturel (« rappelle-moi de… »). Le champ when accepte : « demain à 10h », « dans 30 minutes », « ce soir à 20h30 », « lundi 9h », « 2026-12-31 18:00 ». Utiliser repeat pour daily/weekly, sinon once.", json!({"text": {"type": "string", "description": "Texte du rappel (quoi)"}, "when": {"type": "string", "description": "Quand, en langage naturel ou date ISO"}, "repeat": {"type": "string", "enum": ["once", "daily", "weekly"], "description": "Répétition (défaut once)"}}), &["text", "when"]),
        spec("reminder_list", "Lister les rappels actifs (non déclenchés).", json!({}), &[]),
        spec("reminder_delete", "Supprimer un rappel par son identifiant.", json!({"id": {"type": "string"}}), &["id"]),
        spec("goal_list", "Lister les objectifs suivis par l'utilisateur.", json!({}), &[]),
        spec("goal_add", "Créer un objectif avec jalons.", json!({"title": {"type": "string"}, "description": {"type": "string"}, "milestones": {"type": "array", "items": {"type": "string"}}}), &["title"]),
        spec("goal_update", "Mettre à jour la progression ou le statut d'un objectif.", json!({"id": {"type": "string"}, "progress": {"type": "number"}, "status": {"type": "string"}, "note": {"type": "string"}}), &["id"]),
        spec("space_list", "Lister les espaces interactifs (dashboards, trackers, guides) de l'utilisateur.", json!({}), &[]),
        spec("space_get", "Lire le HTML et l'état d'un espace interactif.", json!({"id": {"type": "string"}}), &["id"]),
        spec("space_create", "Créer un espace interactif affiché dans l'onglet Espaces de Wroom (HTML/CSS/JS sandboxé ; état persistant via wroomSpace.save(state)).", json!({"title": {"type": "string"}, "description": {"type": "string"}, "icon": {"type": "string"}, "html": {"type": "string"}, "state": {"type": "object"}}), &["title", "html"]),
        spec("space_update", "Mettre à jour un espace interactif existant (titre, description, icône, HTML ou état).", json!({"id": {"type": "string"}, "title": {"type": "string"}, "description": {"type": "string"}, "icon": {"type": "string"}, "html": {"type": "string"}, "state": {"type": "object"}}), &["id"]),
        spec("idea_list", "Lister les idées enregistrées (suggestions de l'agent ou ajoutées par l'utilisateur).", json!({}), &[]),
        spec("idea_add", "Ajouter une idée ou suggestion dans l'onglet Idées.", json!({"title": {"type": "string"}, "description": {"type": "string"}}), &["title"]),
        spec("workflow_list", "Lister les automatisations configurées.", json!({}), &[]),
        spec("workflow_create", "Créer une automatisation (déclencheur interval, daily, cron, webhook ou rss).", json!({"name": {"type": "string"}, "prompt": {"type": "string"}, "trigger_kind": {"type": "string"}, "trigger_config": {"type": "object"}}), &["name", "prompt", "trigger_kind"]),
        spec("computer_screenshot", "Computer Use — capture d'écran de la session Wayland.", json!({}), &[]),
        spec("computer_cursor_move", "Computer Use — déplacer le pointeur à des coordonnées absolues.", json!({"x": {"type": "number"}, "y": {"type": "number"}}), &["x", "y"]),
        spec("computer_click", "Computer Use — cliquer (left/right/middle).", json!({"button": {"type": "string"}}), &[]),
        spec("computer_type_text", "Computer Use — saisir du texte au clavier.", json!({"text": {"type": "string"}}), &["text"]),
        spec("computer_press_key", "Computer Use — appuyer sur une touche ou combinaison.", json!({"key": {"type": "string"}}), &["key"]),
        spec("delegate_tasks", "Déléguer plusieurs sous-tâches en parallèle à des sous-agents isolés (max 5, mêmes politiques/approbations/audit). Retourne un résultat par tâche.", json!({"tasks": {"type": "array", "items": {"type": "object", "properties": {"task": {"type": "string"}, "context": {"type": "string"}, "tools": {"type": "array", "items": {"type": "string"}}, "max_steps": {"type": "number"}}, "required": ["task"]}}}), &["tasks"]),
        spec("delegate_task", "Déléguer une sous-tâche à un sous-agent isolé (contexte séparé, mêmes politiques/approbations/audit, sans récursion). Retourne son résultat final.", json!({"task": {"type": "string", "description": "Sous-tâche précise à accomplir"}, "context": {"type": "string", "description": "Contexte utile (facultatif)"}, "tools": {"type": "array", "items": {"type": "string"}, "description": "Liste optionnelle de noms d'outils autorisés pour le sous-agent"}, "max_steps": {"type": "number", "description": "Étapes max du sous-agent (défaut 8, max 20)"}}), &["task"]),
        spec("skill_create", "Créer un outil personnalisé (script bash ou python) réutilisable ensuite par l'agent.", json!({"name": {"type": "string", "description": "minuscules, chiffres, _"}, "description": {"type": "string"}, "language": {"type": "string", "enum": ["bash", "python"]}, "code": {"type": "string"}}), &["name", "description", "language", "code"]),
    ]
}

pub fn all_defs(store: &AgentStore) -> Vec<Value> {
    let mut defs = builtin_defs();
    for d in defs.iter_mut() {
        let name = d["name"].as_str().unwrap_or("").to_string();
        if let Some(obj) = d.as_object_mut() {
            obj.insert(
                "policy".into(),
                json!(store
                    .policy_get(&name)
                    .unwrap_or_else(|| default_policy(&name).to_string())),
            );
        }
    }
    for t in crate::connectors::tool_defs(store) {
        let name = t["name"].as_str().unwrap_or("").to_string();
        let mut t = t;
        if let Some(obj) = t.as_object_mut() {
            obj.insert(
                "policy".into(),
                json!(store
                    .policy_get(&name)
                    .unwrap_or_else(|| default_policy(&name).to_string())),
            );
        }
        defs.push(t);
    }
    for skill in store.skills_list() {
        if skill["enabled"].as_bool() == Some(false) {
            continue;
        }
        let id = skill["id"].as_str().unwrap_or("").to_string();
        let name = skill["name"].as_str().unwrap_or("").to_string();
        let tool = format!("skill_{name}");
        let desc = format!(
            "Outil personnalisé « {name} » : {}",
            skill["description"].as_str().unwrap_or("")
        );
        let mut t = spec(
            &tool,
            &desc,
            json!({"input": {"type": "string", "description": "Entrée transmise au script"}}),
            &[],
        );
        if let Some(obj) = t.as_object_mut() {
            obj.insert(
                "policy".into(),
                json!(store.policy_get(&tool).unwrap_or_else(|| "ask".to_string())),
            );
            obj.insert("skillId".into(), json!(id));
        }
        defs.push(t);
    }
    for server in store.mcp_list().unwrap_or_default() {
        if server["enabled"].as_bool() != Some(true) {
            continue;
        }
        let sid = server["id"].as_str().unwrap_or("").to_string();
        let label = server["label"].as_str().unwrap_or("MCP").to_string();
        for (tname, desc, schema) in store.mcp_tools_all(&sid) {
            let full = crate::mcp_client::namespaced_name(&sid, &tname);
            let t = json!({
                "name": full,
                "description": format!("[MCP {label}] {desc}"),
                "inputSchema": schema,
                "policy": store.policy_get(&full).unwrap_or_else(|| "ask".into())
            });
            defs.push(t);
        }
    }
    defs
}

// ---------------------------------------------------------------- web helpers

fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    hay.to_lowercase().find(&needle.to_lowercase())
}

fn remove_block(html: &str, tag: &str) -> String {
    let mut s = html.to_string();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut guard = 0;
    while guard < 60 {
        guard += 1;
        let Some(start) = find_ci(&s, &open) else {
            break;
        };
        let Some(rel_end) = find_ci(&s[start..], &close) else {
            s.replace_range(start.., " ");
            break;
        };
        s.replace_range(start..start + rel_end + close.len(), " ");
    }
    s
}

pub fn html_to_text(html: &str) -> String {
    let mut s = html.to_string();
    for tag in ["script", "style", "noscript", "svg", "template"] {
        s = remove_block(&s, tag);
    }
    let mut out = String::new();
    let mut in_tag = false;
    let mut tag = String::new();
    for c in s.chars() {
        if c == '<' {
            in_tag = true;
            tag.clear();
        } else if in_tag {
            if c == '>' {
                let t = tag.trim().to_ascii_lowercase();
                if t == "br"
                    || t == "br/"
                    || t.starts_with("/p")
                    || t.starts_with("/div")
                    || t.starts_with("/li")
                    || t.starts_with("/h")
                    || t.starts_with("/tr")
                    || t.starts_with("/section")
                    || t.starts_with("/article")
                    || t.starts_with("/pre")
                {
                    out.push('\n');
                }
                in_tag = false;
            } else {
                tag.push(c);
            }
        } else {
            out.push(c);
        }
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&hellip;", "…");
    decoded
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&input[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn extract_attr(tag: &str, attr: &str) -> String {
    let needle = format!("{attr}=\"");
    if let Some(i) = tag.find(&needle) {
        let rest = &tag[i + needle.len()..];
        rest.split('"').next().unwrap_or("").to_string()
    } else {
        String::new()
    }
}

pub fn parse_ddg_html(html: &str, max: usize) -> Vec<Value> {
    let mut out = Vec::new();
    let mut rest = html;
    while out.len() < max {
        let Some(pos) = rest.find("result__a") else {
            break;
        };
        let before = &rest[..pos];
        let tag_start = before.rfind('<').unwrap_or(0);
        let tag = &rest[tag_start..];
        let Some(gt) = tag.find('>') else { break };
        let open_tag = &tag[..gt];
        let href = extract_attr(open_tag, "href");
        let after = &tag[gt + 1..];
        let title_end = after.find("</a>").unwrap_or(after.len().min(200));
        let title = html_to_text(&after[..title_end]);
        let mut url = href.clone();
        if let Some(idx) = href.find("uddg=") {
            let raw = &href[idx + 5..];
            let enc = raw.split('&').next().unwrap_or(raw);
            url = percent_decode(enc);
        }
        if url.starts_with("//") {
            url = format!("https:{url}");
        }
        let snippet = after.find("result__snippet").map(|sp| {
            let chunk = &after[sp..];
            let text = chunk.split('>').skip(1).collect::<Vec<_>>().join(">");
            let end = text
                .find("</a>")
                .or_else(|| text.find("</div>"))
                .unwrap_or(text.len().min(300));
            html_to_text(&text[..end])
        });
        if !title.is_empty() && url.starts_with("http") {
            out.push(json!({"title": title, "url": url, "snippet": snippet.unwrap_or_default()}));
        }
        rest = &after[title_end.min(after.len())..];
        if rest.len() == after.len() {
            break;
        }
    }
    out
}

async fn web_search(ctx: &ToolCtx<'_>, query: &str, max_results: usize) -> Result<Value, String> {
    let max_results = max_results.clamp(1, 10);
    let searx = ctx.store.kv_get("searxUrl").unwrap_or_default();
    let allow_private = crate::net_guard::allow_private(ctx.store);
    let client = if !searx.trim().is_empty() && crate::egress::is_loopback_url(searx.trim()) {
        // User-configured local SearXNG is a trusted local service (like local MCP servers).
        reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    } else {
        crate::net_guard::client(20, allow_private)
    };
    if !searx.trim().is_empty() {
        let url = format!("{}/search", searx.trim().trim_end_matches('/'));
        let resp = client
            .get(&url)
            .query(&[("q", query), ("format", "json")])
            .send()
            .await
            .map_err(|e| format!("SearXNG : {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("SearXNG HTTP {}", resp.status().as_u16()));
        }
        let v: Value = resp.json().await.map_err(|e| format!("SearXNG : {e}"))?;
        let items: Vec<Value> = v["results"]
            .as_array()
            .map(|a| {
                a.iter()
                    .take(max_results)
                    .map(|r| json!({"title": r["title"], "url": r["url"], "snippet": r["content"]}))
                    .collect()
            })
            .unwrap_or_default();
        return Ok(json!({"engine": "searxng", "items": items}));
    }
    let resp = client
        .get("https://html.duckduckgo.com/html/")
        .query(&[("q", query)])
        .send()
        .await
        .map_err(|e| format!("Recherche web : {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "Recherche web HTTP {} : {}",
            status.as_u16(),
            truncate_chars(&text, 120)
        ));
    }
    let items = parse_ddg_html(&text, max_results);
    Ok(json!({"engine": "duckduckgo", "items": items}))
}

// ---------------------------------------------------------------- memory search

/// Shared semantic + keyword memory search used by the `memory_search` tool and UI command.
pub async fn search_memories(
    store: &AgentStore,
    providers: &[Provider],
    query: &str,
    limit: usize,
) -> Value {
    let limit = limit.clamp(1, 50);
    let model = store
        .kv_get("embeddingModel")
        .unwrap_or_else(|| "nomic-embed-text".into());
    let qemb = crate::agent_llm::embed(providers, &model, query).await;
    let q_lower = query.to_lowercase();
    let terms: Vec<&str> = q_lower.split_whitespace().filter(|w| w.len() > 2).collect();
    let mut scored: Vec<(f32, Value)> = Vec::new();
    for m in store.memories_all() {
        let text = m["text"].as_str().unwrap_or("").to_string();
        let mut score = 0.0f32;
        if let (Some(qv), Some(emb)) = (&qemb, m["embedding"].as_array()) {
            let bv: Vec<f32> = emb
                .iter()
                .filter_map(|x| x.as_f64().map(|f| f as f32))
                .collect();
            score = cosine(qv, &bv);
        }
        if score <= 0.01 {
            let lower = text.to_lowercase();
            let hits = terms.iter().filter(|t| lower.contains(**t)).count() as f32;
            score = if terms.is_empty() {
                0.0
            } else {
                hits / terms.len() as f32
            };
        }
        if score > 0.01 {
            scored.push((
                score,
                json!({"id": m["id"], "text": text, "tags": m["tags"], "ts": m["ts"], "score": (score * 1000.0).round() / 1000.0}),
            ));
        }
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let items: Vec<Value> = scored.into_iter().take(limit).map(|(_, v)| v).collect();
    json!({"items": items, "embedded": qemb.is_some()})
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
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

// ---------------------------------------------------------------- execution

async fn run_subagents(ctx: &ToolCtx<'_>, args: &Value) -> Result<Value, String> {
    let tasks: Vec<Value> = args
        .get("tasks")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if tasks.is_empty() {
        return Err("tasks manquant (liste de sous-tâches).".into());
    }
    if tasks.len() > 5 {
        return Err("Maximum 5 sous-tâches en parallèle.".into());
    }
    let futures = tasks
        .iter()
        .enumerate()
        .map(|(i, t)| async move {
            let res = run_subagent(ctx, t).await;
            match res {
                Ok(v) => json!({"index": i, "ok": true, "result": v}),
                Err(e) => json!({"index": i, "ok": false, "error": e}),
            }
        })
        .collect::<Vec<_>>();
    let results: Vec<Value> = futures_util::future::join_all(futures).await;
    let ok_count = results
        .iter()
        .filter(|r| r["ok"].as_bool() == Some(true))
        .count();
    Ok(json!({"subagents": results, "count": results.len(), "succeeded": ok_count}))
}

async fn run_subagent(ctx: &ToolCtx<'_>, args: &Value) -> Result<Value, String> {
    let task = args
        .get("task")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("task manquant")?;
    let context = args.get("context").and_then(|v| v.as_str()).unwrap_or("");
    let max_steps = args
        .get("max_steps")
        .and_then(|v| v.as_i64())
        .unwrap_or(8)
        .clamp(1, 20) as usize;
    let allowed: Option<Vec<String>> = args.get("tools").and_then(|v| v.as_array()).map(|a| {
        a.iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect()
    });
    let mut defs = all_defs(ctx.store);
    defs.retain(|d| {
        let n = d["name"].as_str().unwrap_or("");
        if n == "delegate_task" {
            return false;
        }
        if n.starts_with("computer_")
            && !allowed
                .as_ref()
                .map(|a| a.iter().any(|x| x == n))
                .unwrap_or(false)
        {
            return false;
        }
        if let Some(a) = &allowed {
            a.iter().any(|x| x == n)
        } else {
            true
        }
    });
    let tool_specs: Vec<Value> = defs.iter().map(crate::agent_llm::tool_to_openai).collect();
    let mut system_prompt = "Tu es un sous-agent délégué par l'agent principal de Wroom. Accomplis la tâche confiée avec les outils autorisés, vérifie les résultats et réponds de façon concise avec les faits, chemins ou sources utiles. Les actions sensibles suivent les mêmes politiques, approbations et capacités Sentinel que l'agent principal. Ne délègue pas à d'autres sous-agents.".to_string();
    let shared = crate::agent::subagent_context_prompt(ctx.store);
    if !shared.trim().is_empty() {
        system_prompt.push_str("\n\nContexte partagé avec l'agent principal :\n");
        system_prompt.push_str(&shared);
    }
    let mut messages = vec![
        json!({"role": "system", "content": system_prompt}),
        json!({"role": "user", "content": format!("Tâche : {task}\n\nContexte fourni : {context}")}),
    ];
    let mut steps = 0usize;
    let mut calls_done = 0usize;
    while steps < max_steps {
        steps += 1;
        let (reply, _label, _model) = crate::agent_llm::chat_with_tools(
            ctx.providers,
            None,
            None,
            None,
            &messages,
            &tool_specs,
        )
        .await?;
        if reply.tool_calls.is_empty() {
            let content = reply.content.trim();
            if content.is_empty() {
                continue;
            }
            return Ok(
                json!({"result": content, "steps": steps, "toolCalls": calls_done, "subagent": true}),
            );
        }
        let calls_json: Vec<Value> = reply
            .tool_calls
            .iter()
            .map(|c| json!({"id": c.id, "name": c.name, "arguments": c.arguments}))
            .collect();
        messages
            .push(json!({"role": "assistant", "content": reply.content, "tool_calls": calls_json}));
        for call in &reply.tool_calls {
            calls_done += 1;
            let (policy, approval_site, sentinel_cap) = crate::agent::resolve_tool_policy(
                ctx.app,
                ctx.store,
                &call.name,
                &call.arguments,
                ctx.run_id,
            )
            .await;
            let mut sentinel_decision = "allowed";
            if let Some(cap) = &sentinel_cap {
                sentinel_decision = "sentinel_capability";
                crate::agent::audit_sentinel_capability(
                    ctx.app,
                    ctx.store,
                    Some(ctx.run_id),
                    None,
                    &call.name,
                    &call.arguments,
                    cap,
                );
            }
            let (allowed_call, decision, reason) = if policy == "deny" {
                (
                    false,
                    "denied_policy",
                    Some("Action refusée par la politique d'outils.".to_string()),
                )
            } else if policy == "ask" {
                let state = ctx.app.state::<crate::store::AppState>();
                match crate::agent::request_approval(
                    ctx.app,
                    &state.approvals,
                    &call.name,
                    &call.arguments,
                    ctx.run_id,
                    approval_site.as_deref(),
                )
                .await
                {
                    Ok(()) => (true, "approved", None),
                    Err(e) => (false, "denied_user", Some(e)),
                }
            } else {
                (true, sentinel_decision, None)
            };
            let (ok, text, dur) = if !allowed_call {
                (
                    false,
                    format!("Action non exécutée : {}", reason.unwrap_or_default()),
                    0i64,
                )
            } else {
                let started = std::time::Instant::now();
                let tool_timeout = crate::agent::tool_timeout_secs(&call.name);
                let outcome = tokio::time::timeout(
                    Duration::from_secs(tool_timeout),
                    execute(ctx, &call.name, &call.arguments),
                )
                .await;
                let (ok, v) = match outcome {
                    Ok(Ok(v)) => (true, v),
                    Ok(Err(e)) => (false, json!({"error": e})),
                    Err(_) => (
                        false,
                        json!({"error": format!("Outil interrompu : délai dépassé ({tool_timeout} s).")}),
                    ),
                };
                let text = if ok {
                    v.to_string()
                } else {
                    v["error"].as_str().unwrap_or("Erreur inconnue").to_string()
                };
                (
                    ok,
                    truncate_chars(&text, 6000),
                    started.elapsed().as_millis() as i64,
                )
            };
            ctx.store.audit_add(
                Some(ctx.run_id),
                None,
                "subagent_tool",
                Some(&call.name),
                Some(&call.arguments),
                Some(decision),
                if ok { "ok" } else { "error" },
                Some(&text),
                Some(dur),
            );
            messages.push(json!({
                "role": "tool",
                "tool_call_id": call.id,
                "name": call.name,
                "content": crate::agent::for_llm_tool(&call.name, &text)
            }));
        }
    }
    Err(format!(
        "Sous-agent : limite d'étapes atteinte ({max_steps}) sans réponse finale."
    ))
}

// ---------------------------------------------------------------- médias, vision & publication

fn compact_asset(a: &Value, include_path: bool) -> Value {
    let mut v = json!({
        "id": a["id"], "kind": a["kind"], "prompt": a["prompt"],
        "width": a["width"], "height": a["height"], "durationMs": a["durationMs"],
        "bytes": a["bytes"], "favorite": a["favorite"], "tags": a["tags"],
        "collectionId": a["collectionId"], "createdAt": a["createdAt"],
        "remoteModel": a["remoteModel"], "jobId": a["jobId"]
    });
    if include_path {
        v["path"] = a["path"].clone();
    }
    v
}

/// Charge une image locale, la redimensionne (max 1280 px) et l'encode en JPEG base64 pour
/// l'envoyer comme observation visuelle au modèle (si celui-ci accepte les images).
pub fn image_attachment_from_path(path: &Path, label: &str) -> Option<Value> {
    if !path.is_file() {
        return None;
    }
    let img = image::open(path).ok()?;
    let resized = if img.width() > 1280 || img.height() > 1280 {
        img.resize(1280, 1280, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let rgb = image::DynamicImage::ImageRgb8(resized.to_rgb8());
    let mut buf: Vec<u8> = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 82);
    enc.encode_image(&rgb).ok()?;
    if buf.is_empty() || buf.len() > 2_500_000 {
        return None;
    }
    use base64::Engine as _;
    Some(json!({
        "mime": "image/jpeg",
        "data": base64::engine::general_purpose::STANDARD.encode(&buf),
        "label": label
    }))
}

fn push_asset_image(images: &mut Vec<Value>, asset: &Value, data_dir: &Path) {
    if images.len() >= 2 {
        return;
    }
    let id = asset["id"].as_str().unwrap_or("média");
    if asset["kind"].as_str() == Some("video") {
        let thumb = data_dir.join("thumbs").join(format!("{id}.jpg"));
        if let Some(att) =
            image_attachment_from_path(&thumb, &format!("image clé de la vidéo {id}"))
        {
            images.push(att);
        }
    } else if let Some(p) = asset["path"].as_str() {
        if let Some(att) = image_attachment_from_path(Path::new(p), &format!("média {id}")) {
            images.push(att);
        }
    }
}

/// Images à joindre à l'observation après un outil : captures navigateur/Computer Use et médias
/// générés ou édités (max 2 par résultat). Les autres outils ne joignent rien.
pub fn result_images(name: &str, value: &Value, data_dir: &Path) -> Vec<Value> {
    let mut images = Vec::new();
    match name {
        "browser_screenshot" => {
            if let Some(p) = value["path"].as_str() {
                if let Some(att) =
                    image_attachment_from_path(Path::new(p), "capture de la page navigateur")
                {
                    images.push(att);
                }
            }
        }
        "computer_screenshot" => {
            if let Some(p) = value["path"].as_str() {
                if let Some(att) =
                    image_attachment_from_path(Path::new(p), "capture d'écran Computer Use")
                {
                    images.push(att);
                }
            }
        }
        "library_search" => {
            if let Some(list) = value["items"].as_array() {
                for a in list {
                    push_asset_image(&mut images, a, data_dir);
                }
            }
        }
        "generate_image" | "generate_video" | "media_job_status" | "edit_image" => {
            if let Some(list) = value["assets"].as_array() {
                for a in list {
                    push_asset_image(&mut images, a, data_dir);
                }
            }
            if let Some(asset) = value.get("asset").filter(|a| a.is_object()) {
                push_asset_image(&mut images, asset, data_dir);
            }
        }
        _ => {}
    }
    images
}

fn media_job_snapshot(detail: &Value) -> Value {
    let job = &detail["job"];
    let assets = detail["assets"].as_array().cloned().unwrap_or_default();
    let state = job["state"].as_str().unwrap_or("unknown");
    let message = match state {
        "completed" => format!(
            "{} média(s) généré(s) et enregistré(s) dans la Bibliothèque. Inspecte l'observation visuelle jointe puis poursuis (retouche, format social, publication avec accord).",
            assets.len()
        ),
        "running" | "queued" => "Génération encore en cours : rappelle media_job_status avec ce jobId dans quelques instants.".to_string(),
        "failed" => job["errorMessage"].as_str().unwrap_or("La génération a échoué.").to_string(),
        "cancelled" => "Génération annulée.".to_string(),
        _ => format!("État de la génération : {state}"),
    };
    json!({
        "status": state,
        "jobId": job["id"],
        "kind": job["kind"],
        "prompt": job["prompt"],
        "model": job["remoteModel"].as_str().or(job["model"].as_str()),
        "message": message,
        "assets": assets
    })
}

async fn wait_for_media_job(
    ctx: &ToolCtx<'_>,
    job_id: &str,
    wait_seconds: u64,
) -> Result<Value, String> {
    let state = ctx.app.state::<crate::store::AppState>();
    let started = std::time::Instant::now();
    loop {
        let detail = {
            let db = state.db.lock().await;
            crate::jobs::job_detail(&db, job_id).map_err(|e| e.message)?
        };
        let job_status = detail["job"]["state"].as_str().unwrap_or("").to_string();
        match job_status.as_str() {
            "completed" => return Ok(media_job_snapshot(&detail)),
            "failed" | "cancelled" => {
                let msg = detail["job"]["errorMessage"]
                    .as_str()
                    .filter(|m| !m.trim().is_empty())
                    .unwrap_or(if job_status == "cancelled" {
                        "Génération annulée."
                    } else {
                        "La génération a échoué."
                    });
                return Err(format!("Génération {job_status} : {msg}"));
            }
            "needs_review" => {
                return Err(
                    "Génération à vérifier dans la File d'attente (résultat incertain).".into(),
                );
            }
            _ => {}
        }
        if started.elapsed().as_secs() >= wait_seconds {
            return Ok(media_job_snapshot(&detail));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn tool_generate_media(ctx: &ToolCtx<'_>, kind: &str, args: &Value) -> Result<Value, String> {
    let prompt = args
        .get("prompt")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .ok_or("prompt requis pour générer un média.")?;
    let wait_seconds = args
        .get("wait_seconds")
        .and_then(|v| v.as_u64())
        .unwrap_or(170)
        .clamp(5, 185);
    let refs: Vec<String> = args
        .get("reference_asset_ids")
        .or_else(|| args.get("referenceIds"))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .take(4)
                .collect()
        })
        .unwrap_or_default();
    let mut payload = json!({
        "kind": kind,
        "mode": if refs.is_empty() { "text" } else { "reference" },
        "prompt": prompt,
        "repeat": 1,
        "accountPref": "auto",
        "clientRequestId": format!("agent:{}:{}", ctx.run_id, &uuid::Uuid::new_v4().simple().to_string()[..8])
    });
    if kind == "video" {
        if let Some(d) = args
            .get("duration_s")
            .or_else(|| args.get("durationS"))
            .and_then(|v| v.as_i64())
        {
            payload["durationS"] = json!(d.clamp(4, 30));
        }
        if let Some(r) = args.get("resolution").and_then(|v| v.as_str()) {
            if matches!(r, "480p" | "720p" | "1080p") {
                payload["resolution"] = json!(r);
            }
        }
        if let Some(a) = args
            .get("aspect_ratio")
            .or_else(|| args.get("aspectRatio"))
            .and_then(|v| v.as_str())
        {
            if matches!(a, "16:9" | "9:16" | "1:1") {
                payload["aspectRatio"] = json!(a);
            }
        }
    }
    let state = ctx.app.state::<crate::store::AppState>();
    let job_id = {
        let mut db = state.db.lock().await;
        let mut events: Vec<crate::models::EventItem> = Vec::new();
        let mut ref_ids: Vec<String> = Vec::new();
        for rid in &refs {
            let r = crate::jobs::cmd_reference_from_asset(
                &mut db,
                &state.paths,
                &json!({"assetId": rid}),
            )
            .map_err(|e| format!("Référence {rid} invalide : {}", e.message))?;
            if let Some(id) = r["id"].as_str() {
                ref_ids.push(id.to_string());
            }
        }
        if !ref_ids.is_empty() {
            payload["referenceIds"] = json!(ref_ids);
        }
        let ids =
            crate::jobs::cmd_job_create(&mut db, &mut events, &payload).map_err(|e| e.message)?;
        let id = ids
            .get(0)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        crate::store::save_db(&state.paths, &db);
        drop(db);
        if !events.is_empty() {
            let _ = ctx.app.emit("muse:events", &events);
        }
        id
    };
    if job_id.is_empty() {
        return Err("Impossible de créer la tâche de génération.".into());
    }
    ctx.store.audit_add(
        Some(ctx.run_id),
        None,
        "media",
        Some(if kind == "video" {
            "generate_video"
        } else {
            "generate_image"
        }),
        Some(&json!({"jobId": job_id, "prompt": prompt})),
        Some("submitted"),
        "ok",
        Some(&format!("Tâche de génération {kind} créée : {job_id}")),
        None,
    );
    wait_for_media_job(ctx, &job_id, wait_seconds).await
}

async fn tool_media_job_status(ctx: &ToolCtx<'_>, args: &Value) -> Result<Value, String> {
    let job_id = args
        .get("job_id")
        .or_else(|| args.get("jobId"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("job_id requis.")?;
    let state = ctx.app.state::<crate::store::AppState>();
    let detail = {
        let db = state.db.lock().await;
        crate::jobs::job_detail(&db, job_id).map_err(|e| e.message)?
    };
    Ok(media_job_snapshot(&detail))
}

async fn tool_library_search(ctx: &ToolCtx<'_>, args: &Value) -> Result<Value, String> {
    let state = ctx.app.state::<crate::store::AppState>();
    let limit = args
        .get("limit")
        .and_then(|v| v.as_i64())
        .unwrap_or(8)
        .clamp(1, 30);
    let mut input = json!({"limit": limit, "sort": args.get("sort").and_then(|v| v.as_str()).unwrap_or("newest")});
    for key in ["query", "kind", "tag"] {
        if let Some(v) = args
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            if key == "kind" && !matches!(v, "image" | "video") {
                continue;
            }
            let mapped = if key == "query" { "search" } else { key };
            input[mapped] = json!(v);
        }
    }
    if let Some(f) = args.get("favorite").and_then(|v| v.as_bool()) {
        input["favorite"] = json!(f);
    }
    let include_images = args
        .get("include_images")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let db = state.db.lock().await;
    let res = crate::jobs::cmd_library_query(&db, &input).map_err(|e| e.message)?;
    let total = res["total"].as_i64().unwrap_or(0);
    // Le chemin n'est exposé au modèle que lorsqu'il demande les observations visuelles.
    let items: Vec<Value> = res["items"]
        .as_array()
        .map(|a| a.iter().map(|x| compact_asset(x, include_images)).collect())
        .unwrap_or_default();
    Ok(json!({"count": items.len(), "total": total, "items": items}))
}

async fn tool_edit_image(ctx: &ToolCtx<'_>, args: &Value) -> Result<Value, String> {
    let asset_id = args
        .get("asset_id")
        .or_else(|| args.get("assetId"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("asset_id requis.")?;
    let operation = args
        .get("operation")
        .and_then(|v| v.as_str())
        .unwrap_or("retouch");
    let (command, payload) = match operation {
        "retouch" => {
            let num = |k: &str| args.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let mut p = json!({
                "assetId": asset_id,
                "auto": args.get("auto").and_then(|v| v.as_bool()).unwrap_or(false),
                "brightness": num("brightness"), "contrast": num("contrast"),
                "saturation": num("saturation"), "warmth": num("warmth"), "sharpen": num("sharpen")
            });
            if let Some(f) = args.get("format").and_then(|v| v.as_str()) {
                p["format"] = json!(f);
            }
            ("image.retouch", p)
        }
        "upscale" => {
            let mut p = json!({
                "assetId": asset_id,
                "factor": args.get("factor").and_then(|v| v.as_f64()).unwrap_or(2.0).clamp(1.1, 8.0),
                "sharpen": args.get("sharpen").and_then(|v| v.as_bool()).unwrap_or(true)
            });
            if let Some(m) = args
                .get("max_dimension")
                .or_else(|| args.get("maxDimension"))
                .and_then(|v| v.as_u64())
            {
                p["maxDimension"] = json!(m.clamp(64, 16384));
            }
            if let Some(f) = args.get("format").and_then(|v| v.as_str()) {
                p["format"] = json!(f);
            }
            ("image.upscale", p)
        }
        "social" => {
            let raw = args.get("preset").and_then(|v| v.as_str()).unwrap_or("");
            let preset = if raw == "instagram_reel" {
                "instagram_story"
            } else {
                raw
            };
            if crate::media::social_preset(preset).is_none() {
                return Err(format!("Format réseau social inconnu : {raw}. Formats : instagram_post, instagram_story, instagram_reel, tiktok, youtube_thumb, youtube_video, x_post, facebook_post, linkedin_post, pinterest_pin."));
            }
            let mut p = json!({"assetId": asset_id, "preset": preset});
            if let Some(f) = args.get("format").and_then(|v| v.as_str()) {
                p["format"] = json!(f);
            }
            ("image.socialPreset", p)
        }
        other => {
            return Err(format!(
                "Opération edit_image inconnue : {other} (retouch, upscale ou social)."
            ))
        }
    };
    let state = ctx.app.state::<crate::store::AppState>();
    let res = crate::commands::dispatch(ctx.app.clone(), &state, command, payload).await;
    if res.ok {
        Ok(res.data.unwrap_or(json!({})))
    } else {
        Err(res
            .error
            .unwrap_or_else(|| "Édition d'image impossible.".into()))
    }
}

async fn tool_library_publish(ctx: &ToolCtx<'_>, args: &Value) -> Result<Value, String> {
    let asset_id = args
        .get("asset_id")
        .or_else(|| args.get("assetId"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("asset_id requis.")?;
    let target = args
        .get("target")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if target != "instagram" && target != "facebook" {
        return Err("target doit être « instagram » ou « facebook ».".into());
    }
    let caption = args.get("caption").and_then(|v| v.as_str()).unwrap_or("");
    let mut payload = json!({"assetId": asset_id, "target": target, "caption": caption});
    if let Some(c) = args
        .get("connector_id")
        .or_else(|| args.get("connectorId"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    {
        payload["connectorId"] = json!(c.trim());
    }
    if let Some(u) = args
        .get("public_base_url")
        .or_else(|| args.get("publicBaseUrl"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    {
        payload["publicBaseUrl"] = json!(u.trim());
    }
    let state = ctx.app.state::<crate::store::AppState>();
    let res = crate::commands::dispatch(ctx.app.clone(), &state, "library.publish", payload).await;
    if res.ok {
        Ok(res.data.unwrap_or(json!({})))
    } else {
        Err(res
            .error
            .unwrap_or_else(|| "Publication impossible.".into()))
    }
}

pub fn execute<'a>(
    ctx: &'a ToolCtx<'a>,
    name: &'a str,
    args: &'a Value,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>> {
    Box::pin(async move {
        crate::workspace::sync_throttled(ctx.data_dir);
        if let Some(short) = name.strip_prefix("computer_") {
            let state = ctx.app.state::<crate::store::AppState>();
            return crate::computer::run_tool(
                ctx.app,
                &state.db,
                &state.paths,
                &state.approvals,
                short,
                args,
                true,
            )
            .await;
        }
        if crate::connectors::is_connector_tool(name) {
            return crate::connectors::call_tool(ctx.store, ctx.data_dir, name, args).await;
        }
        if let Some((sid, tool)) = crate::mcp_client::split_namespaced(name) {
            let server = ctx.store.mcp_get(&sid).ok_or("Serveur MCP introuvable")?;
            if server["enabled"].as_bool() != Some(true) {
                return Err("Serveur MCP désactivé.".into());
            }
            return crate::mcp_client::call_tool(&server, &tool, args).await;
        }
        if let Some(skill_name) = name.strip_prefix("skill_") {
            let skill = ctx
                .store
                .skill_get(skill_name)
                .ok_or("Outil personnalisé introuvable")?;
            if skill["enabled"].as_bool() == Some(false) {
                return Err("Outil personnalisé désactivé.".into());
            }
            let language = skill["language"].as_str().unwrap_or("bash");
            let code = skill["code"].as_str().unwrap_or("");
            let input = args.get("input").and_then(|v| v.as_str()).unwrap_or("");
            let escaped = input.replace('\'', "'\\''");
            let ws = sandbox::workspace_dir(ctx.data_dir);
            let tmp = ws.join(".wroom-tmp");
            std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
            let file = tmp.join(format!(
                "skill_{skill_name}.{}",
                if language == "python" { "py" } else { "sh" }
            ));
            std::fs::write(&file, code).map_err(|e| e.to_string())?;
            let rel = format!(
                ".wroom-tmp/skill_{skill_name}.{}",
                if language == "python" { "py" } else { "sh" }
            );
            let cmd = if language == "python" {
                format!("SKILL_INPUT='{escaped}' python3 {rel}")
            } else {
                format!("SKILL_INPUT='{escaped}' bash {rel}")
            };
            let timeout = args
                .get("timeout_s")
                .and_then(|v| v.as_i64())
                .unwrap_or(60)
                .clamp(1, 180) as u64;
            let allow_unsandboxed = ctx
                .store
                .kv_get("allowUnsandboxed")
                .map(|v| v == "true")
                .unwrap_or(false);
            let out = sandbox::run_command(&ws, &cmd, timeout, false, allow_unsandboxed).await;
            let _ = crate::workspace::sync(ctx.data_dir);
            if let Some(id) = skill["id"].as_str() {
                let _ = ctx.store.skill_record_use(id, out.is_ok());
            }
            return out.map(|o| o.to_json());
        }
        let ws = sandbox::workspace_dir(ctx.data_dir);
        let allow_unsandboxed = ctx
            .store
            .kv_get("allowUnsandboxed")
            .map(|v| v == "true")
            .unwrap_or(false);
        match name {
            "library_search" => tool_library_search(ctx, args).await,
            "generate_image" => tool_generate_media(ctx, "image", args).await,
            "generate_video" => tool_generate_media(ctx, "video", args).await,
            "media_job_status" => tool_media_job_status(ctx, args).await,
            "edit_image" => tool_edit_image(ctx, args).await,
            "library_publish" => tool_library_publish(ctx, args).await,
            "update_plan" => {
                let steps = args.get("steps").cloned().unwrap_or(json!([]));
                if !steps.is_array() {
                    return Err("steps doit être un tableau de chaînes.".into());
                }
                let plan = json!({"steps": steps, "current": args.get("current").and_then(|v| v.as_i64()).unwrap_or(0), "note": args.get("note").and_then(|v| v.as_str()).unwrap_or("")});
                ctx.store
                    .run_update(ctx.run_id, &[("plan", plan.clone())])?;
                Ok(json!({"plan": plan}))
            }
            "list_files" => {
                let rel = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                let dir = sandbox::safe_join(&ws, rel)?;
                let mut entries = Vec::new();
                let rd = std::fs::read_dir(&dir).map_err(|e| format!("Dossier illisible : {e}"))?;
                for e in rd.flatten().take(400) {
                    let meta = e.metadata().ok();
                    entries.push(json!({
                    "name": e.file_name().to_string_lossy(), "dir": meta.as_ref().map(|m| m.is_dir()).unwrap_or(false),
                    "size": meta.as_ref().map(|m| m.len()).unwrap_or(0)
                }));
                }
                Ok(json!({"path": rel, "entries": entries}))
            }
            "read_file" => {
                let rel = args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .ok_or("path manquant")?;
                let path = sandbox::safe_join(&ws, rel)?;
                let bytes =
                    std::fs::read(&path).map_err(|e| format!("Lecture impossible : {e}"))?;
                if bytes.len() > 2_000_000 {
                    return Err("Fichier trop volumineux (> 2 Mo).".into());
                }
                let max = args
                    .get("max_chars")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(20000)
                    .clamp(200, 60000) as usize;
                let text = truncate_chars(&String::from_utf8_lossy(&bytes), max);
                Ok(json!({"path": rel, "content": text, "bytes": bytes.len()}))
            }
            "write_file" => {
                let rel = args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .ok_or("path manquant")?;
                let content = args
                    .get("content")
                    .and_then(|v| v.as_str())
                    .ok_or("content manquant")?;
                let path = sandbox::safe_join(&ws, rel)?;
                let max = crate::workspace::max_file_bytes(ctx.data_dir);
                if content.len() as u64 > max {
                    return Err(format!(
                        "Fichier trop volumineux : {} octets (limite workspace {} Mo).",
                        content.len(),
                        max / (1024 * 1024)
                    ));
                }
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                std::fs::write(&path, content).map_err(|e| format!("Écriture impossible : {e}"))?;
                let _ = crate::workspace::sync(ctx.data_dir);
                Ok(json!({"path": rel, "bytes": content.len()}))
            }
            "delete_file" => {
                let rel = args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .ok_or("path manquant")?;
                let path = sandbox::safe_join(&ws, rel)?;
                if path == ws {
                    return Err("Impossible de supprimer le dossier de travail.".into());
                }
                if path.is_dir() {
                    std::fs::remove_dir_all(&path).map_err(|e| e.to_string())?;
                } else {
                    std::fs::remove_file(&path)
                        .map_err(|e| format!("Suppression impossible : {e}"))?;
                }
                let _ = crate::workspace::sync(ctx.data_dir);
                Ok(json!({"deleted": rel}))
            }
            "run_shell" => {
                let command = args
                    .get("command")
                    .and_then(|v| v.as_str())
                    .ok_or("command manquant")?;
                let timeout = args
                    .get("timeout_s")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(30)
                    .clamp(1, 300) as u64;
                let network = args
                    .get("network")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let out =
                    sandbox::run_command(&ws, command, timeout, network, allow_unsandboxed).await?;
                let _ = crate::workspace::sync(ctx.data_dir);
                Ok(out.to_json())
            }
            "run_python" => {
                let code = args
                    .get("code")
                    .and_then(|v| v.as_str())
                    .ok_or("code manquant")?;
                let timeout = args
                    .get("timeout_s")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(30)
                    .clamp(1, 300) as u64;
                let out = sandbox::run_python(&ws, code, timeout, allow_unsandboxed).await?;
                let _ = crate::workspace::sync(ctx.data_dir);
                Ok(out.to_json())
            }
            "web_fetch" => {
                let url = args
                    .get("url")
                    .and_then(|v| v.as_str())
                    .ok_or("url manquant")?
                    .trim();
                if let Some(d) = crate::net_guard::blocked_domain(
                    url,
                    &ctx.store.kv_get("blockedDomains").unwrap_or_default(),
                ) {
                    return Err(format!("Domaine bloqué par les réglages : {d}"));
                }
                let allow_private = crate::net_guard::allow_private(ctx.store);
                let safe = crate::net_guard::check_url(url, allow_private).await?;
                let resp = crate::net_guard::client(20, allow_private)
                    .get(safe)
                    .send()
                    .await
                    .map_err(|e| format!("Requête web : {e}"))?;
                let status = resp.status().as_u16();
                let ct = resp
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                if let Some(len) = resp.content_length() {
                    if len > 3_000_000 {
                        return Err(format!("Page trop volumineuse ({len} octets)."));
                    }
                }
                let text = resp.text().await.unwrap_or_default();
                let clean = if ct.contains("html") {
                    html_to_text(&text)
                } else {
                    text
                };
                let max = args
                    .get("max_chars")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(12000)
                    .clamp(500, 40000) as usize;
                Ok(
                    json!({"url": url, "status": status, "contentType": ct, "text": truncate_chars(&clean, max)}),
                )
            }
            "web_search" => {
                let query = args
                    .get("query")
                    .and_then(|v| v.as_str())
                    .ok_or("query manquant")?;
                let max = args
                    .get("max_results")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(5) as usize;
                web_search(ctx, query, max).await
            }
            "browser_open" => {
                let url = args
                    .get("url")
                    .and_then(|v| v.as_str())
                    .ok_or("url manquant")?;
                if let Some(d) = crate::net_guard::blocked_domain(
                    url,
                    &ctx.store.kv_get("blockedDomains").unwrap_or_default(),
                ) {
                    return Err(format!("Domaine bloqué par les réglages : {d}"));
                }
                let allow_private = crate::net_guard::allow_private(ctx.store);
                let safe = crate::net_guard::check_url(url, allow_private).await?;
                crate::browser::open(ctx.data_dir, safe.as_str()).await
            }
            "browser_read" => {
                let max = args
                    .get("max_chars")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(12000) as usize;
                crate::browser::read(ctx.data_dir, max).await
            }
            "browser_click" => {
                let selector = args.get("selector").and_then(|v| v.as_str());
                let text = args.get("text").and_then(|v| v.as_str());
                if selector.is_none() && text.is_none() {
                    return Err("Précisez selector ou text.".into());
                }
                crate::browser::click(ctx.data_dir, selector, text).await
            }
            "browser_type" => {
                let selector = args.get("selector").and_then(|v| v.as_str());
                let text = args
                    .get("text")
                    .and_then(|v| v.as_str())
                    .ok_or("text manquant")?;
                let submit = args
                    .get("submit")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                crate::browser::type_text(ctx.data_dir, selector, text, submit).await
            }
            "browser_key" => {
                let key = args
                    .get("key")
                    .and_then(|v| v.as_str())
                    .ok_or("key manquant")?;
                crate::browser::press_key(ctx.data_dir, key).await
            }
            "browser_screenshot" => {
                let path = args.get("path").and_then(|v| v.as_str());
                crate::browser::screenshot(ctx.data_dir, path).await
            }
            "browser_tabs" => crate::browser::tabs(ctx.data_dir).await,
            "browser_new_tab" => {
                let url = args.get("url").and_then(|v| v.as_str());
                if let Some(u) = url.filter(|u| u.starts_with("http")) {
                    if let Some(d) = crate::net_guard::blocked_domain(
                        u,
                        &ctx.store.kv_get("blockedDomains").unwrap_or_default(),
                    ) {
                        return Err(format!("Domaine bloqué par les réglages : {d}"));
                    }
                    let allow_private = crate::net_guard::allow_private(ctx.store);
                    let safe = crate::net_guard::check_url(u, allow_private).await?;
                    crate::browser::new_tab(ctx.data_dir, Some(safe.as_str())).await
                } else {
                    crate::browser::new_tab(ctx.data_dir, url).await
                }
            }
            "browser_snapshot" => crate::browser::snapshot(ctx.data_dir).await,
            "browser_downloads" => crate::browser::downloads(ctx.data_dir).await,
            "browser_scroll" => {
                let dy = args.get("dy").and_then(|v| v.as_i64()).unwrap_or(600);
                crate::browser::scroll(ctx.data_dir, dy).await
            }
            "browser_wait" => {
                let selector = args.get("selector").and_then(|v| v.as_str());
                let text = args.get("text").and_then(|v| v.as_str());
                if selector.is_none() && text.is_none() {
                    return Err("Précisez selector ou text.".into());
                }
                let timeout = args
                    .get("timeout_ms")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(10_000) as u64;
                crate::browser::wait_for(ctx.data_dir, selector, text, timeout).await
            }
            "browser_select" => {
                let selector = args
                    .get("selector")
                    .and_then(|v| v.as_str())
                    .ok_or("selector manquant")?;
                let value = args
                    .get("value")
                    .and_then(|v| v.as_str())
                    .ok_or("value manquant")?;
                crate::browser::select_option(ctx.data_dir, selector, value).await
            }
            "create_document" => {
                let format = args
                    .get("format")
                    .and_then(|v| v.as_str())
                    .ok_or("format manquant")?;
                let title = args
                    .get("title")
                    .and_then(|v| v.as_str())
                    .ok_or("title manquant")?;
                let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
                let rows = args.get("rows");
                let dir = ctx.data_dir.join("documents");
                let path = crate::documents::save_document(&dir, format, title, content, rows)?;
                Ok(
                    json!({"path": path.to_string_lossy().to_string(), "title": title, "format": format}),
                )
            }
            "ocr_image" => {
                if !binary_available("tesseract") {
                    return Err(
                        "tesseract introuvable : installez-le (pacman -S tesseract) pour l'OCR."
                            .into(),
                    );
                }
                let rel = args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .ok_or("path manquant")?;
                let path = sandbox::safe_join(&ws, rel)?;
                if !path.is_file() {
                    return Err(format!("Image introuvable dans le workspace : {rel}"));
                }
                let default_lang =
                    if std::path::Path::new("/usr/share/tessdata/fra.traineddata").is_file() {
                        "fra+eng"
                    } else {
                        "eng"
                    };
                let lang = args
                    .get("lang")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(default_lang);
                let out = tokio::time::timeout(
                    Duration::from_secs(90),
                    tokio::process::Command::new("tesseract")
                        .arg(&path)
                        .arg("stdout")
                        .args(["-l", lang])
                        .output(),
                )
                .await
                .map_err(|_| "OCR interrompu (timeout).".to_string())?
                .map_err(|e| format!("tesseract : {e}"))?;
                if !out.status.success() {
                    return Err(format!(
                        "tesseract a échoué : {}",
                        truncate_chars(&String::from_utf8_lossy(&out.stderr), 300)
                    ));
                }
                Ok(
                    json!({"path": rel, "text": truncate_chars(&String::from_utf8_lossy(&out.stdout), 30000)}),
                )
            }
            "voice_transcribe" => {
                let model = ctx.store.kv_get("voiceModelPath");
                if let Some(rel) = args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    let path = sandbox::safe_join(&ws, rel)?;
                    let text = crate::voice::transcribe_file(&path, ctx.data_dir, model.as_deref())
                        .await?;
                    Ok(json!({"text": text}))
                } else {
                    let seconds = args
                        .get("seconds")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(5)
                        .clamp(1, 60) as u32;
                    let text = crate::voice::record_and_transcribe(
                        seconds,
                        ctx.data_dir,
                        model.as_deref(),
                        false,
                    )
                    .await?;
                    Ok(json!({"text": text}))
                }
            }
            "voice_speak" => {
                let text = args
                    .get("text")
                    .and_then(|v| v.as_str())
                    .ok_or("text manquant")?;
                let lang = args
                    .get("lang")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| ctx.store.kv_get("voiceLang"))
                    .unwrap_or_else(|| "fr".into());
                let piper = ctx.store.kv_get("voicePiperModel");
                let rate = ctx
                    .store
                    .kv_get("voiceRate")
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(1.0);
                let voice_name = ctx.store.kv_get("voiceName");
                let msg = crate::voice::speak(
                    text,
                    &lang,
                    piper.as_deref(),
                    Some(ctx.data_dir),
                    rate,
                    voice_name.as_deref(),
                )
                .await?;
                Ok(json!({"message": msg}))
            }
            "memory_save" => {
                let text = args
                    .get("text")
                    .and_then(|v| v.as_str())
                    .ok_or("text manquant")?;
                let tags = args.get("tags").and_then(|v| v.as_str()).unwrap_or("");
                if let Some(existing) = ctx.store.memory_find_duplicate(text) {
                    return Ok(json!({"saved": false, "duplicate": true, "id": existing}));
                }
                let model = ctx
                    .store
                    .kv_get("embeddingModel")
                    .unwrap_or_else(|| "nomic-embed-text".into());
                let emb = crate::agent_llm::embed(ctx.providers, &model, text).await;
                let id = ctx.store.memory_add(text, tags, emb.as_deref())?;
                Ok(json!({"saved": true, "id": id, "embedded": emb.is_some()}))
            }
            "memory_search" => {
                let query = args
                    .get("query")
                    .and_then(|v| v.as_str())
                    .ok_or("query manquant")?;
                let limit = args
                    .get("limit")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(8)
                    .clamp(1, 30) as usize;
                Ok(search_memories(ctx.store, ctx.providers, query, limit).await)
            }
            "places_search" => {
                let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                let query = if query.trim().is_empty() {
                    "restaurant"
                } else {
                    query
                };
                let location = args.get("location").and_then(|v| v.as_str());
                let radius = args
                    .get("radius_m")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1500.0);
                let limit = args
                    .get("limit")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(5)
                    .clamp(1, 10) as usize;
                let open_now = args
                    .get("open_now")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                places_search_query(ctx.store, query, location, radius, limit, open_now).await
            }
            "reminder_create" => {
                let text = args
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if text.is_empty() {
                    return Err("Texte du rappel manquant.".into());
                }
                let when = args.get("when").and_then(|v| v.as_str()).unwrap_or("");
                let repeat = args
                    .get("repeat")
                    .and_then(|v| v.as_str())
                    .unwrap_or("once");
                let (at, label) = parse_reminder_when(when, chrono::Local::now())?;
                let reminder = ctx.store.reminder_add(text, at, repeat, None)?;
                Ok(
                    json!({"ok": true, "reminder": reminder, "message": format!("Rappel programmé pour {label} : {text}")}),
                )
            }
            "reminder_list" => {
                let items = ctx.store.reminders_list(true);
                Ok(json!({"items": items, "count": items.len()}))
            }
            "reminder_delete" => {
                let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
                if id.trim().is_empty() {
                    return Err("Identifiant du rappel manquant.".into());
                }
                let deleted = ctx.store.reminder_delete(id.trim())?;
                Ok(json!({"ok": deleted, "deleted": deleted}))
            }
            "local_search" => {
                let query = args
                    .get("query")
                    .and_then(|v| v.as_str())
                    .ok_or("query manquant")?;
                let limit = args
                    .get("limit")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(8)
                    .clamp(1, 25) as usize;
                let mut items = crate::rag::search_all(ctx.data_dir, ctx.store, query, limit);
                let mem = search_memories(ctx.store, ctx.providers, query, 4).await;
                if let Some(extra) = mem["items"].as_array() {
                    for m in extra {
                        let id = m["id"].as_i64().unwrap_or_default().to_string();
                        if items.iter().any(|x| {
                            x["kind"] == "memory" && x["ref"].as_str() == Some(id.as_str())
                        }) {
                            continue;
                        }
                        if items.len() >= limit {
                            break;
                        }
                        items.push(json!({
                            "kind": "memory",
                            "ref": id,
                            "title": "Mémoire long terme",
                            "snippet": m["text"],
                            "score": m["score"]
                        }));
                    }
                }
                items.truncate(limit);
                Ok(
                    json!({"items": items, "count": items.len(), "embedded": mem["embedded"].as_bool().unwrap_or(false)}),
                )
            }
            "space_list" => {
                let items: Vec<Value> = ctx
                .store
                .spaces_list()
                .into_iter()
                .map(|s| json!({"id": s["id"], "title": s["title"], "description": s["description"], "icon": s["icon"], "updatedAt": s["updatedAt"]}))
                .collect();
                Ok(json!({"items": items}))
            }
            "space_get" => {
                let id = args
                    .get("id")
                    .and_then(|v| v.as_str())
                    .ok_or("id manquant")?;
                ctx.store
                    .space_get(id)
                    .ok_or_else(|| "Espace introuvable.".into())
            }
            "space_create" | "space_update" => {
                let id_opt = args
                    .get("id")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty());
                let existing = id_opt.and_then(|id| ctx.store.space_get(id));
                if id_opt.is_some() && existing.is_none() {
                    return Err("Espace introuvable.".into());
                }
                let pick = |key: &str| {
                    args.get(key)
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                };
                let title = pick("title")
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        existing
                            .as_ref()
                            .and_then(|e| e["title"].as_str().map(String::from))
                    })
                    .ok_or("title manquant")?;
                let description = pick("description")
                    .or_else(|| {
                        existing
                            .as_ref()
                            .and_then(|e| e["description"].as_str().map(String::from))
                    })
                    .unwrap_or_default();
                let icon = pick("icon")
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        existing
                            .as_ref()
                            .and_then(|e| e["icon"].as_str().map(String::from))
                    })
                    .unwrap_or_else(|| "📊".into());
                let html = pick("html")
                .or_else(|| existing.as_ref().and_then(|e| e["html"].as_str().map(String::from)))
                .unwrap_or_else(|| "<div style=\"font-family:system-ui;padding:24px\"><h1>Nouvel espace</h1><p>Modifiez ce contenu ou demandez à l'agent de le créer.</p></div>".into());
                if html.len() > 800_000 {
                    return Err("HTML trop volumineux (800 Ko maximum).".into());
                }
                let state = args.get("state").filter(|v| !v.is_null());
                let saved = ctx.store.space_save(
                    id_opt,
                    title.trim(),
                    description.trim(),
                    icon.trim(),
                    &html,
                    state,
                )?;
                crate::agent::emit_agent(ctx.app, "space.updated", json!({"id": saved["id"]}));
                Ok(
                    json!({"space": {"id": saved["id"], "title": saved["title"], "description": saved["description"], "icon": saved["icon"], "updatedAt": saved["updatedAt"]}, "route": format!("/spaces/{}", saved["id"].as_str().unwrap_or("")), "hint": "État persistant : window.wroomSpace.save(objet) dans le HTML."}),
                )
            }
            "idea_list" => Ok(json!({"items": ctx.store.ideas_list()})),
            "idea_add" => {
                let title = args
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .ok_or("title manquant")?;
                if title.is_empty() {
                    return Err("title manquant".into());
                }
                let description = args
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let idea = ctx.store.idea_save(
                    None,
                    truncate_chars(title, 140).as_str(),
                    &truncate_chars(description, 1200),
                    "new",
                    "agent",
                )?;
                Ok(json!({"idea": idea}))
            }
            "goal_list" => Ok(json!({"items": ctx.store.goals_list()})),
            "goal_add" => {
                let title = args
                    .get("title")
                    .and_then(|v| v.as_str())
                    .ok_or("title manquant")?;
                let desc = args
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let milestones: Vec<Value> = args
                    .get("milestones")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .map(|m| json!({"text": m.as_str().unwrap_or(""), "done": false}))
                            .collect()
                    })
                    .unwrap_or_default();
                let id = ctx.store.goal_save(
                    None,
                    title,
                    desc,
                    "active",
                    0,
                    &Value::Array(milestones),
                )?;
                Ok(json!({"created": true, "id": id}))
            }
            "goal_update" => {
                let id = args
                    .get("id")
                    .and_then(|v| v.as_str())
                    .ok_or("id manquant")?;
                let existing = ctx.store.goal_get(id).ok_or("Objectif introuvable")?;
                let title = existing["title"].as_str().unwrap_or("");
                let desc = existing["description"].as_str().unwrap_or("");
                let status = args
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or(existing["status"].as_str().unwrap_or("active"));
                let progress = args
                    .get("progress")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(existing["progress"].as_i64().unwrap_or(0));
                let milestones = existing["milestones"].clone();
                ctx.store
                    .goal_save(Some(id), title, desc, status, progress, &milestones)?;
                Ok(json!({"updated": true, "id": id, "progress": progress, "status": status}))
            }
            "workflow_list" => Ok(json!({"items": ctx.store.workflows_list()})),
            "workflow_create" => {
                let name = args
                    .get("name")
                    .and_then(|v| v.as_str())
                    .ok_or("name manquant")?;
                let prompt = args
                    .get("prompt")
                    .and_then(|v| v.as_str())
                    .ok_or("prompt manquant")?;
                let kind = args
                    .get("trigger_kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("manual");
                let config = args
                    .get("trigger_config")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let id = ctx
                    .store
                    .workflow_save(None, name, true, kind, &config, prompt, None)?;
                Ok(json!({"created": true, "id": id}))
            }
            "skill_create" => {
                let name = args
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_lowercase();
                if name.len() < 2
                    || name.len() > 40
                    || !name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                {
                    return Err("Nom d'outil invalide (2–40 caractères : a-z, 0-9, _).".into());
                }
                let description = args
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let language = args
                    .get("language")
                    .and_then(|v| v.as_str())
                    .unwrap_or("bash");
                if !matches!(language, "bash" | "python") {
                    return Err("Langage non pris en charge (bash ou python).".into());
                }
                let code = args.get("code").and_then(|v| v.as_str()).unwrap_or("");
                if code.trim().is_empty() {
                    return Err("Code vide.".into());
                }
                let id = ctx.store.skill_save(&name, description, language, code)?;
                Ok(json!({"created": true, "id": id, "toolName": format!("skill_{name}")}))
            }
            "delegate_task" => run_subagent(ctx, args).await,
            "delegate_tasks" => run_subagents(ctx, args).await,
            other => Err(format!("Outil inconnu : {other}")),
        }
    })
}

/// Normalise un texte pour la sélection d'outils : minuscules, accents retirés, ponctuation -> espaces.
pub(crate) fn fold_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let lc = ch.to_lowercase().next().unwrap_or(ch);
        let mapped = match lc {
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'œ' => 'o',
            c if c.is_ascii_alphanumeric() => c,
            _ => ' ',
        };
        out.push(mapped);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has_any(hay: &str, words: &[&str]) -> bool {
    words.iter().any(|w| hay.contains(w))
}

/// Sélectionne les outils pertinents pour un objectif donné afin de réduire le prompt (et donc la
/// latence/coût, surtout avec un modèle local). Les outils essentiels sont toujours présents ; les
/// catégories spécialisées (sandbox, navigateur, Computer Use, médias, espaces, connecteurs, MCP,
/// skills) ne sont ajoutées que si l'objectif évoque leur domaine. Un objectif long (> 600 car.)
/// conserve tous les outils pour ne rien manquer sur une tâche complexe.
pub fn select_tools_for_goal(defs: &[Value], goal: &str) -> Vec<Value> {
    let folded = fold_text(goal);
    if folded.is_empty() || folded.chars().count() > 600 || defs.len() <= 12 {
        return defs.to_vec();
    }
    let words: Vec<&str> = folded
        .split_whitespace()
        .filter(|w| w.chars().count() >= 4)
        .collect();
    let code = has_any(
        &folded,
        &[
            "code", "script", "python", "bash", "shell", "commande", "terminal", "execut",
            "lancer", "calcul", "install", "convert", "ffmpeg", "zip", "tester", "compile",
        ],
    );
    let browser = has_any(
        &folded,
        &[
            "navig",
            "browser",
            "site",
            "page web",
            "cliqu",
            "remplir",
            "formulaire",
            "onglet",
            "capture",
            "telecharg",
            "connexion",
            "connecter",
            "lien http",
            "adresse web",
        ],
    );
    let computer = has_any(
        &folded,
        &[
            "ordinateur",
            "bureau",
            "souris",
            "clavier",
            "computer",
            "capture d ecran",
            "ferme la fenetre",
            "ouvre l application",
        ],
    );
    let media = has_any(
        &folded,
        &[
            "image",
            "photo",
            "ocr",
            "texte dans",
            "audio",
            "voix",
            "transcri",
            "parle",
            "lire a voix",
            "enregistr",
            "video",
            "sous titre",
            "sous-titre",
            "son",
        ],
    );
    let files = has_any(
        &folded,
        &[
            "fichier",
            "dossier",
            "workspace",
            "document",
            "rapport",
            "pdf",
            "docx",
            "xlsx",
            "pptx",
            "csv",
            "markdown",
            "html",
            "ecri",
            "ecrire",
            "creer",
            "cree",
            "supprim",
            "modifi",
            "enregistre",
            "lire le",
            "contenu du",
            "tableur",
            "word",
            "excel",
        ],
    );
    let goals = has_any(
        &folded,
        &["objectif", "goal", "jalon", "progression", "atteindre"],
    );
    let spaces = has_any(
        &folded,
        &[
            "espace",
            "space",
            "tableau de bord",
            "dashboard",
            "tracker",
            "mini outil",
            "mini-outil",
            "guide interactif",
        ],
    );
    let ideas = has_any(&folded, &["idee", "suggestion", "inspiration"]);
    let creation = has_any(
        &folded,
        &[
            "image",
            "photo",
            "visuel",
            "packshot",
            "illustration",
            "dessin",
            "affiche",
            "portrait",
            "logo",
            "video",
            "anime",
            "animer",
            "animation",
            "film",
            "clip",
            "reel",
            "storyboard",
            "retouche",
            "retoucher",
            "upscale",
            "agrandi",
            "format social",
            "campagne",
            "media",
            "creer une image",
            "genere",
            "generer",
            "cree une",
        ],
    );
    let publishing = has_any(
        &folded,
        &[
            "publie",
            "publier",
            "publication",
            "post",
            "instagram",
            "facebook",
            "reseaux sociaux",
            "reels",
        ],
    );
    let library = has_any(
        &folded,
        &[
            "bibliotheque",
            "library",
            "media",
            "asset",
            "image",
            "photo",
            "video",
            "visuel",
            "packshot",
        ],
    );
    let workflows = has_any(
        &folded,
        &[
            "automatisation",
            "workflow",
            "cron",
            "planification",
            "rappel",
            "tache planifiee",
            "tache planifie",
        ],
    );
    let delegation = has_any(
        &folded,
        &[
            "delegu",
            "sous tache",
            "sous-tache",
            "sous agent",
            "sous-agent",
            "parallele",
            "paralleliser",
            "skill",
            "competence",
            "outil personnalise",
            "outil personnalise",
        ],
    );
    // Alias courants pour les connecteurs (les noms d'outils sont en anglais).
    let mut goal_for_connectors = folded.clone();
    if folded.contains("email") || folded.contains("e mail") || folded.contains("courriel") {
        goal_for_connectors.push_str(" mail email gmail outlook");
    }
    if folded.contains("agenda") || folded.contains("rendez") {
        goal_for_connectors.push_str(" calendar");
    }
    if folded.contains("publicit") || folded.contains("campagne") || folded.contains("pub ") {
        goal_for_connectors.push_str(" ads campagne meta");
    }
    if folded.contains("insta") {
        goal_for_connectors.push_str(" instagram");
    }
    if folded.contains("facebook") || folded.contains("publi") {
        goal_for_connectors.push_str(" facebook page instagram");
    }
    if folded.contains("message") || folded.contains("envoie") || folded.contains("envoi") {
        goal_for_connectors.push_str(" send message");
    }
    const CORE: &[&str] = &[
        "update_plan",
        "web_search",
        "web_fetch",
        "places_search",
        "reminder_create",
        "reminder_list",
        "reminder_delete",
        "memory_save",
        "memory_search",
        "local_search",
        "list_files",
        "read_file",
    ];
    let mut out = Vec::with_capacity(defs.len().min(16));
    for d in defs {
        let name = d["name"].as_str().unwrap_or("");
        let keep = if CORE.contains(&name) {
            true
        } else if name == "run_shell" || name == "run_python" {
            code
        } else if name.starts_with("browser_") {
            browser
        } else if name.starts_with("computer_") {
            computer
        } else if matches!(name, "ocr_image" | "voice_transcribe" | "voice_speak") {
            media
        } else if matches!(name, "write_file" | "delete_file" | "create_document") {
            files
        } else if name.starts_with("goal_") {
            goals
        } else if name.starts_with("space_") {
            spaces
        } else if name.starts_with("idea_") {
            ideas
        } else if name.starts_with("workflow_") {
            workflows
        } else if matches!(name, "delegate_task" | "delegate_tasks" | "skill_create") {
            delegation
        } else if name == "library_search" {
            library
        } else if matches!(
            name,
            "generate_image" | "generate_video" | "edit_image" | "media_job_status"
        ) {
            creation
        } else if name == "library_publish" {
            publishing
        } else {
            // Connecteurs, outils MCP, skills personnalisés : pertinents si le nom ou la description
            // partage un radical avec un mot de l'objectif (4 premières lettres).
            let desc = d["description"].as_str().unwrap_or("");
            let hay = fold_text(&format!("{} {} {}", name, desc, name.replace('_', " ")));
            words.iter().any(|w| {
                let stem: String = w.chars().take(4).collect();
                stem.chars().count() == 4 && hay.contains(&stem)
            }) || name
                .to_ascii_lowercase()
                .split('_')
                .any(|part| part.chars().count() >= 4 && goal_for_connectors.contains(part))
        };
        if keep {
            out.push(d.clone());
        }
    }
    if out.is_empty() {
        return defs.to_vec();
    }
    out
}

// ---------------------------------------------------------------- local discovery (position + lieux)

/// Détecte une demande de lieux autour de l'utilisateur (« j'ai faim », restaurant, café, etc.).
pub fn looks_like_local_query(prompt: &str) -> bool {
    let q = fold_text(prompt);
    if q.is_empty() {
        return false;
    }
    [
        "faim",
        "restaurant",
        "resto",
        "manger",
        "ou manger",
        "ou boire",
        "dejeuner",
        "diner",
        "brunch",
        "cafe",
        "coffee",
        "boulangerie",
        "patisserie",
        "pizzeria",
        "pizza",
        "pharmacie",
        "supermarche",
        "courses",
        "epicerie",
        "pres de moi",
        "pres d ici",
        "pres de ma position",
        "autour de moi",
        "dans le coin",
        "bon endroit",
        "bons endroits",
        "bonne adresse",
        "bonnes adresses",
        "near me",
        "nearby",
        "coiffeur",
        "garage",
        "essence",
        "cinema",
        "medecin",
        "docteur",
        "dentiste",
        "banque",
        "hotel",
    ]
    .iter()
    .any(|k| q.contains(k))
}

/// Normalise une demande conversationnelle (« j'ai faim », « un café près de moi ») en requête
/// concrète de type de lieu, afin que « j'ai faim » cherche directement des restaurants sans
/// redemander « où ? » ni « quoi ? ». Les recherches déjà typées (pizza, boulangerie…) restent
/// inchangées.
pub fn normalize_places_query(query: &str) -> String {
    let raw = query.trim();
    if raw.is_empty() {
        return "restaurant".into();
    }
    let q = fold_text(raw);
    let has = |keys: &[&str]| keys.iter().any(|k| q.contains(k));
    let mapped: Option<&str> = if has(&["pharmacie"]) {
        Some("pharmacie")
    } else if has(&["boulangerie", "patisserie", "pain "]) || q == "pain" {
        Some("boulangerie")
    } else if has(&["supermarche", "epicerie", "courses"]) {
        Some("supermarché")
    } else if has(&["cinema"]) {
        Some("cinéma")
    } else if has(&["dentiste"]) {
        Some("dentiste")
    } else if has(&["medecin", "docteur"]) {
        Some("médecin")
    } else if has(&["coiffeur"]) {
        Some("coiffeur")
    } else if has(&["garage"]) {
        Some("garage")
    } else if has(&["essence", "station service"]) {
        Some("station service")
    } else if has(&["banque", "distributeur"]) {
        Some("banque")
    } else if has(&["hotel"]) {
        Some("hôtel")
    } else if has(&["pizzeria", "pizza"]) {
        Some("pizza")
    } else if has(&["sushi"]) {
        Some("sushi")
    } else if has(&["burger", "hamburger"]) {
        Some("burger")
    } else if has(&["kebab"]) {
        Some("kebab")
    } else if has(&["tajine", "couscous", "marocain", "marocaine"]) {
        Some("restaurant marocain")
    } else if has(&["italien", "italienne"]) {
        Some("restaurant italien")
    } else if has(&["japonais", "japonaise", "ramen"]) {
        Some("restaurant japonais")
    } else if has(&["chinois", "chinoise"]) {
        Some("restaurant chinois")
    } else if has(&["indien", "indienne"]) {
        Some("restaurant indien")
    } else if has(&["libanais", "libanaise"]) {
        Some("restaurant libanais")
    } else if has(&["francais", "francaise"]) {
        Some("restaurant français")
    } else if has(&["cafe", "coffee", "espresso"]) || has(&["soif", "boire", "boisson"]) {
        Some("café")
    } else if has(&[
        "faim", "manger", "dejeuner", "diner", "brunch", "plat", "cuisine",
    ]) {
        Some("restaurant")
    } else {
        // « un bon restaurant près de moi » : on garde la formulation (cuisine, filtre) telle quelle.
        None
    };
    match mapped {
        Some(v) => v.to_string(),
        None => {
            if raw.chars().count() > 200 {
                raw.chars().take(200).collect()
            } else {
                raw.to_string()
            }
        }
    }
}

/// Requête de lieux déduite du prompt de discussion (« j'ai faim » → « restaurant »).
pub fn local_search_query(prompt: &str) -> String {
    normalize_places_query(prompt)
}

fn fold_places(input: &str) -> String {
    fold_text(input)
}

fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const R: f64 = 6_371_000.0;
    let dlat = (lat2 - lat1).to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    2.0 * R * a.sqrt().atan2((1.0 - a).sqrt())
}

fn places_osm_filter(query: &str) -> (&'static str, &'static str) {
    let q = fold_places(query);
    if q.contains("cafe") || q.contains("coffee") {
        return ("amenity", "cafe");
    }
    if q.contains("boulangerie") || q.contains("pain") || q.contains("patisserie") {
        return ("shop", "bakery|pastry");
    }
    if q.contains("pharmacie") {
        return ("amenity", "pharmacy");
    }
    if q.contains("supermarche") || q.contains("courses") || q.contains("epicerie") {
        return ("shop", "supermarket|convenience");
    }
    if q.contains("hotel") {
        return ("tourism", "hotel|guest_house");
    }
    if q.contains("coiffeur") {
        return ("shop", "hairdresser");
    }
    if q.contains("garage") {
        return ("shop", "car_repair");
    }
    if q.contains("essence") || q.contains("station service") {
        return ("amenity", "fuel");
    }
    if q.contains("cinema") {
        return ("amenity", "cinema");
    }
    if q.contains("banque") || q.contains("distributeur") {
        return ("amenity", "bank|atm");
    }
    if q.contains("dentiste") {
        return ("amenity", "dentist");
    }
    if q.contains("medecin") || q.contains("docteur") {
        return ("amenity", "doctors|clinic");
    }
    // Faim / restaurant / pizzeria / cuisine : restaurants, fast-foods et cafés.
    ("amenity", "restaurant|fast_food|cafe|ice_cream")
}

fn place_tag<'a>(tags: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| tags.get(*k).and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Vrai si la demande évoque un lieu ouvert maintenant (« ouvert maintenant », « open now »…).
pub fn query_wants_open_now(query: &str) -> bool {
    let q = fold_text(query);
    q.contains("ouvert")
        || q.contains("open now")
        || q.contains("open right now")
        || q.contains("dispo maintenant")
}

fn parse_hhmm_token(raw: &str) -> Option<(u32, u32)> {
    let raw = raw.trim().trim_end_matches('h');
    let (h, m) = if let Some((h, m)) = raw.split_once(':') {
        (h, m)
    } else if let Some((h, m)) = raw.split_once('h') {
        (h, m)
    } else {
        (raw, "0")
    };
    let h: u32 = h.trim().parse().ok()?;
    let m: u32 = if m.trim().is_empty() {
        0
    } else {
        m.trim().parse().ok()?
    };
    if h <= 24 && m < 60 && !(h == 24 && m > 0) {
        Some((h, m))
    } else {
        None
    }
}

fn parse_day_token(tok: &str) -> Option<Vec<i32>> {
    fn one(tok: &str) -> Option<i32> {
        match tok.to_lowercase().as_str() {
            "mo" | "lu" | "mon" | "lun" => Some(0),
            "tu" | "ma" | "mar" => Some(1),
            "we" | "me" | "mer" | "wed" => Some(2),
            "th" | "je" | "jeu" | "thu" => Some(3),
            "fr" | "ve" | "ven" | "fri" => Some(4),
            "sa" | "sam" | "sat" => Some(5),
            "su" | "di" | "dim" | "sun" => Some(6),
            _ => None,
        }
    }
    let tok = tok.trim();
    if let Some((a, b)) = tok.split_once('-') {
        let (a, b) = (one(a)?, one(b)?);
        let mut out = Vec::new();
        let mut d = a;
        loop {
            out.push(d);
            if d == b {
                break;
            }
            d = (d + 1) % 7;
            if out.len() > 7 {
                return None;
            }
        }
        return Some(out);
    }
    let mut out = Vec::new();
    for part in tok.split(',') {
        out.push(one(part)?);
    }
    Some(out)
}

/// Évalue une expression `opening_hours` OpenStreetMap simple (24/7, Mo-Fr 09:00-18:00,
/// Mo,We 10:00-20:00, 09:00-12:00,14:00-18:00, …). Retourne None si le format n'est pas reconnu.
pub fn parse_open_now(opening_hours: &str, now: chrono::DateTime<chrono::Local>) -> Option<bool> {
    use chrono::{Datelike, Timelike};
    let raw = opening_hours.trim();
    if raw.is_empty() {
        return None;
    }
    let compact = raw.to_ascii_lowercase();
    if compact == "24/7" {
        return Some(true);
    }
    let cur_day = now.weekday().num_days_from_monday() as i32;
    let cur_min = now.hour() * 60 + now.minute();
    let mut recognized = false;
    let mut open = false;
    for rule in raw.split(';') {
        let rule = rule.trim();
        if rule.is_empty() || rule.eq_ignore_ascii_case("PH") {
            continue;
        }
        let mut parts = rule.split_whitespace();
        let Some(days_tok) = parts.next() else {
            continue;
        };
        let Some(days) = parse_day_token(days_tok) else {
            continue;
        };
        let rest: String = parts.collect::<Vec<_>>().join(" ");
        if rest.trim().is_empty() {
            continue;
        }
        recognized = true;
        if !days.contains(&cur_day) {
            continue;
        }
        let rest_l = rest.trim().to_lowercase();
        if rest_l == "off" || rest_l == "closed" {
            continue;
        }
        if rest_l == "24/7" || rest_l == "00:00-24:00" {
            open = true;
            continue;
        }
        for seg in rest.split(',') {
            let seg = seg.trim();
            let Some((a, b)) = seg.split_once('-') else {
                continue;
            };
            let (Some((h1, m1)), Some((h2, m2))) = (parse_hhmm_token(a), parse_hhmm_token(b))
            else {
                continue;
            };
            let start = h1 * 60 + m1;
            let mut end = h2 * 60 + m2;
            if end <= start {
                end += 24 * 60;
            }
            if cur_min >= start && cur_min < end {
                open = true;
            }
        }
    }
    if recognized {
        Some(open)
    } else {
        None
    }
}

/// Transforme le niveau de prix Google Places en libellé lisible (€ à €€€€).
pub fn google_price_label(level: &Value) -> Option<String> {
    let raw = match level {
        Value::String(s) => s.trim().to_uppercase(),
        Value::Number(n) => n.as_i64()?.to_string(),
        _ => return None,
    };
    let key = raw.trim_start_matches("PRICE_LEVEL_");
    match key {
        "FREE" | "0" => Some("Gratuit".into()),
        "INEXPENSIVE" | "1" => Some("€".into()),
        "MODERATE" | "2" => Some("€€".into()),
        "EXPENSIVE" | "3" => Some("€€€".into()),
        "VERY_EXPENSIVE" | "4" => Some("€€€€".into()),
        _ => None,
    }
}

fn google_str<'a>(p: &'a Value, ptr: &str) -> Option<&'a str> {
    p.pointer(ptr)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Transforme la réponse Google Places API (New) `places:searchText` en liste de lieux.
pub fn extract_places_from_google(
    payload: &Value,
    lat: f64,
    lon: f64,
    query: &str,
    limit: usize,
    open_now_only: bool,
) -> Vec<Value> {
    let Some(arr) = payload.get("places").and_then(|p| p.as_array()) else {
        return Vec::new();
    };
    let _ = query;
    let mut list: Vec<Value> = Vec::new();
    for p in arr {
        if google_str(p, "/businessStatus") == Some("CLOSED_PERMANENTLY") {
            continue;
        }
        let Some(name) = google_str(p, "/displayName/text") else {
            continue;
        };
        let pl_lat = p.pointer("/location/latitude").and_then(|v| v.as_f64());
        let pl_lon = p.pointer("/location/longitude").and_then(|v| v.as_f64());
        let (Some(pl_lat), Some(pl_lon)) = (pl_lat, pl_lon) else {
            continue;
        };
        let open_now = p
            .pointer("/regularOpeningHours/openNow")
            .and_then(|v| v.as_bool());
        if open_now_only && open_now != Some(true) {
            continue;
        }
        let dist = haversine_m(lat, lon, pl_lat, pl_lon);
        let hours = p
            .pointer("/regularOpeningHours/weekdayDescriptions")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(" ; ")
            })
            .filter(|s| !s.trim().is_empty());
        let category = google_str(p, "/primaryTypeDisplayName/text")
            .map(String::from)
            .or_else(|| {
                p.get("types")
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.first())
                    .and_then(|x| x.as_str())
                    .map(String::from)
            });
        let price_label = p.get("priceLevel").and_then(google_price_label);
        let map_url = google_str(p, "/googleMapsUri")
            .map(String::from)
            .unwrap_or_else(|| {
                format!("https://www.google.com/maps/search/?api=1&query={pl_lat:.6},{pl_lon:.6}")
            });
        list.push(json!({
            "name": name,
            "category": category,
            "cuisine": Value::Null,
            "address": google_str(p, "/formattedAddress").unwrap_or(""),
            "lat": pl_lat,
            "lon": pl_lon,
            "distanceM": dist.round() as i64,
            "openingHours": hours,
            "openNow": open_now,
            "phone": google_str(p, "/nationalPhoneNumber"),
            "website": google_str(p, "/websiteUri"),
            "rating": p.get("rating").and_then(|v| v.as_f64()),
            "reviewCount": p.get("userRatingCount").and_then(|v| v.as_i64()),
            "priceLevel": p.get("priceLevel").cloned().unwrap_or(Value::Null),
            "priceLabel": price_label,
            "source": "google_places",
            "mapUrl": map_url,
        }));
    }
    list.sort_by_key(|v| v["distanceM"].as_i64().unwrap_or(i64::MAX));
    list.truncate(limit.clamp(1, 10));
    list
}

/// Transforme la réponse Overpass en liste de lieux triés par distance.
pub fn extract_places_from_overpass(
    payload: &Value,
    lat: f64,
    lon: f64,
    query: &str,
    limit: usize,
    open_now_only: bool,
) -> Vec<Value> {
    const STOP: &[&str] = &[
        "faim",
        "manger",
        "restaurant",
        "restaurants",
        "resto",
        "cafe",
        "coffee",
        "boulangerie",
        "pain",
        "patisserie",
        "pharmacie",
        "supermarche",
        "courses",
        "epicerie",
        "hotel",
        "coiffeur",
        "garage",
        "essence",
        "cinema",
        "banque",
        "medecin",
        "docteur",
        "dentiste",
        "bon",
        "bons",
        "bonne",
        "bonnes",
        "meilleur",
        "meilleurs",
        "endroit",
        "endroits",
        "adresse",
        "adresses",
        "pres",
        "moi",
        "ma",
        "mon",
        "position",
        "autour",
        "coin",
        "ville",
        "quartier",
        "ouvert",
        "ouverte",
        "maintenant",
        "ce",
        "soir",
        "midi",
        "pas",
        "cher",
        "chere",
        "avec",
        "sans",
        "pour",
        "dans",
        "sur",
        "les",
        "des",
        "une",
        "un",
        "de",
        "du",
        "la",
        "le",
        "et",
        "a",
        "au",
        "aux",
        "en",
        "qui",
        "que",
        "quoi",
        "ou",
        "je",
        "ai",
        "veux",
        "voudrais",
        "peux",
        "tu",
        "me",
        "trouver",
        "trouve",
        "donne",
        "propose",
        "suggere",
        "cherche",
        "near",
        "me",
        "nearby",
        "good",
        "best",
        "places",
        "place",
        "food",
        "eat",
        "around",
    ];
    let q = fold_places(query);
    let terms: Vec<String> = q
        .split_whitespace()
        .filter(|w| w.chars().count() >= 3 && !STOP.contains(w))
        .map(String::from)
        .collect();
    let mut all: Vec<Value> = Vec::new();
    let mut matched: Vec<Value> = Vec::new();
    let Some(arr) = payload.get("elements").and_then(|e| e.as_array()) else {
        return Vec::new();
    };
    for el in arr {
        let Some(tags) = el.get("tags").and_then(|t| t.as_object()) else {
            continue;
        };
        let Some(name) = place_tag(tags, &["name"]) else {
            continue;
        };
        let el_lat = el
            .get("lat")
            .and_then(|v| v.as_f64())
            .or_else(|| el.pointer("/center/lat").and_then(|v| v.as_f64()));
        let el_lon = el
            .get("lon")
            .and_then(|v| v.as_f64())
            .or_else(|| el.pointer("/center/lon").and_then(|v| v.as_f64()));
        let (Some(el_lat), Some(el_lon)) = (el_lat, el_lon) else {
            continue;
        };
        let dist = haversine_m(lat, lon, el_lat, el_lon);
        let category = place_tag(tags, &["amenity", "shop", "tourism", "leisure", "office"]);
        let cuisine = place_tag(tags, &["cuisine"]);
        let street = place_tag(tags, &["addr:street"]);
        let number = place_tag(tags, &["addr:housenumber"]);
        let city = place_tag(
            tags,
            &["addr:city", "addr:town", "addr:village", "addr:suburb"],
        );
        let mut addr_parts: Vec<String> = Vec::new();
        if let Some(num) = number {
            if let Some(st) = street {
                addr_parts.push(format!("{num} {st}"));
            } else {
                addr_parts.push(num.to_string());
            }
        } else if let Some(st) = street {
            addr_parts.push(st.to_string());
        }
        if let Some(c) = city {
            addr_parts.push(c.to_string());
        }
        let address = place_tag(tags, &["addr:full"])
            .map(String::from)
            .unwrap_or_else(|| addr_parts.join(", "));
        let map_url = format!(
            "https://www.openstreetmap.org/?mlat={el_lat:.6}&mlon={el_lon:.6}#map=18/{el_lat:.5}/{el_lon:.5}"
        );
        let opening = place_tag(tags, &["opening_hours"]);
        let open_now = opening.and_then(|h| parse_open_now(h, chrono::Local::now()));
        if open_now_only && open_now != Some(true) {
            continue;
        }
        let item = json!({
            "name": name,
            "category": category,
            "cuisine": cuisine,
            "address": address,
            "lat": el_lat,
            "lon": el_lon,
            "distanceM": dist.round() as i64,
            "openingHours": opening,
            "openNow": open_now,
            "phone": place_tag(tags, &["phone", "contact:phone"]),
            "website": place_tag(tags, &["website", "contact:website"]),
            "rating": Value::Null,
            "reviewCount": Value::Null,
            "priceLevel": Value::Null,
            "priceLabel": Value::Null,
            "source": "openstreetmap",
            "takeaway": place_tag(tags, &["takeaway"]),
            "outdoorSeating": place_tag(tags, &["outdoor_seating"]),
            "wheelchair": place_tag(tags, &["wheelchair"]),
            "mapUrl": map_url,
        });
        let hay = fold_places(&format!(
            "{} {} {} {}",
            name,
            cuisine.unwrap_or(""),
            category.unwrap_or(""),
            place_tag(tags, &["description"]).unwrap_or("")
        ));
        let hit = terms.iter().any(|t| {
            let stem: String = t.chars().take(4).collect();
            hay.contains(&stem)
        });
        if terms.is_empty() || hit {
            matched.push(item.clone());
        }
        all.push(item);
    }
    let mut list = if matched.is_empty() { all } else { matched };
    list.sort_by_key(|v| v["distanceM"].as_i64().unwrap_or(i64::MAX));
    list.truncate(limit.clamp(1, 10));
    list
}

fn value_as_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

async fn geocode_place(store: &AgentStore, query: &str) -> Result<(String, f64, f64), String> {
    let allow_private = crate::net_guard::allow_private(store);
    let client = crate::net_guard::client(15, allow_private);
    let resp = client
        .get("https://nominatim.openstreetmap.org/search")
        .header("Accept-Language", "fr")
        .query(&[("format", "json"), ("limit", "1"), ("q", query)])
        .send()
        .await
        .map_err(|e| format!("Géocodage indisponible ({e})"))?;
    if !resp.status().is_success() {
        return Err(format!("Géocodage HTTP {}", resp.status().as_u16()));
    }
    let v: Value = resp
        .json()
        .await
        .map_err(|e| format!("Géocodage invalide ({e})"))?;
    let first = v
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(|| format!("Lieu introuvable : {query}"))?;
    let lat = value_as_f64(&first["lat"]).ok_or("Latitude introuvable")?;
    let lon = value_as_f64(&first["lon"]).ok_or("Longitude introuvable")?;
    let label = first["display_name"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| query.to_string());
    Ok((label, lat, lon))
}

async fn ip_geolocate(store: &AgentStore) -> Result<(String, f64, f64), String> {
    let allow_private = crate::net_guard::allow_private(store);
    let client = crate::net_guard::client(10, allow_private);
    for url in ["https://ipwho.is/", "https://ipapi.co/json/"] {
        let Ok(resp) = client.get(url).send().await else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(v) = resp.json::<Value>().await else {
            continue;
        };
        let lat = value_as_f64(&v["latitude"]).or_else(|| value_as_f64(&v["lat"]));
        let lon = value_as_f64(&v["longitude"]).or_else(|| value_as_f64(&v["lon"]));
        let city = v["city"].as_str().map(str::trim).filter(|s| !s.is_empty());
        let country = v["country"]
            .as_str()
            .or_else(|| v["country_name"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let (Some(city), Some(lat), Some(lon)) = (city, lat, lon) {
            let label = match country {
                Some(c) if !c.eq_ignore_ascii_case(city) => format!("{city}, {c}"),
                _ => city.to_string(),
            };
            return Ok((label, lat, lon));
        }
    }
    Err("géolocalisation IP indisponible".into())
}

/// Position enregistrée dans le kv (`userLocation` + `userLat` + `userLon`), sans aucun appel
/// réseau. Retourne `(label, lat, lon, source)` ; des coordonnées valides suffisent même si le
/// libellé est vide (base ancienne ou import).
pub fn stored_user_location(store: &AgentStore) -> Option<(String, f64, f64, String)> {
    let lat = store
        .kv_get("userLat")
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && (-90.0..=90.0).contains(v))?;
    let lon = store
        .kv_get("userLon")
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && (-180.0..=180.0).contains(v))?;
    let label = store.kv_get("userLocation").unwrap_or_default();
    let label = label.trim().to_string();
    let source = store
        .kv_get("userLocationSource")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "manual".into());
    let label = if label.is_empty() {
        format!("{lat:.4}, {lon:.4}")
    } else {
        label
    };
    Some((label, lat, lon, source))
}

/// Persiste une position résolue (ville saisie, géocodage ou détection IP) pour qu'elle soit
/// réutilisée par `places_search` et le contexte local de Discuter/Auto sans nouvel appel réseau.
pub fn persist_user_location(store: &AgentStore, label: &str, lat: f64, lon: f64, source: &str) {
    let _ = store.kv_set("userLocation", label.trim());
    let _ = store.kv_set("userLat", &format!("{lat:.6}"));
    let _ = store.kv_set("userLon", &format!("{lon:.6}"));
    let _ = store.kv_set("userLocationSource", source);
    let _ = store.kv_set(
        "userLocationResolvedAt",
        &crate::models::now_ms().to_string(),
    );
}

/// Vue de la position mémorisée pour le panneau Mémoire (sans réseau).
pub fn location_view(store: &AgentStore) -> Value {
    let label = store.kv_get("userLocation").unwrap_or_default();
    let lat = store
        .kv_get("userLat")
        .and_then(|s| s.trim().parse::<f64>().ok());
    let lon = store
        .kv_get("userLon")
        .and_then(|s| s.trim().parse::<f64>().ok());
    let source = store.kv_get("userLocationSource").unwrap_or_default();
    let resolved_at = store
        .kv_get("userLocationResolvedAt")
        .and_then(|s| s.trim().parse::<i64>().ok());
    json!({
        "label": label.trim(),
        "lat": lat,
        "lon": lon,
        "source": source.trim(),
        "resolvedAt": resolved_at,
        "hasCoordinates": lat.is_some() && lon.is_some()
    })
}

fn location_resolve_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// Position de l'utilisateur : lieu explicite > position enregistrée (`userLocation`,
/// `userLat`, `userLon` réutilisés tels quels) > géocodage une seule fois d'une ville saisie sans
/// coordonnées > détection IP approximative déclenchée une seule fois puis persistée. Le verrou
/// sérialise les demandes concurrentes pour éviter deux détections IP simultanées.
async fn resolve_user_location(
    store: &AgentStore,
    explicit: Option<&str>,
) -> Result<(String, f64, f64, String), String> {
    if let Some(loc) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((label, lat, lon, source)) = stored_user_location(store) {
            let stored_label = store.kv_get("userLocation").unwrap_or_default();
            if loc.eq_ignore_ascii_case(stored_label.trim()) {
                return Ok((label, lat, lon, source));
            }
        }
        let (label, lat, lon) = geocode_place(store, loc).await?;
        return Ok((label, lat, lon, "explicit".into()));
    }
    if let Some(cached) = stored_user_location(store) {
        return Ok(cached);
    }
    let _guard = location_resolve_lock().lock().await;
    // Une autre requête a pu détecter/persister la position pendant l'attente du verrou.
    if let Some(cached) = stored_user_location(store) {
        return Ok(cached);
    }
    let configured = store.kv_get("userLocation").unwrap_or_default();
    let configured = configured.trim().to_string();
    if !configured.is_empty() {
        let (_label, lat, lon) = geocode_place(store, &configured).await?;
        persist_user_location(store, &configured, lat, lon, "manual");
        return Ok((configured, lat, lon, "manual".into()));
    }
    let (label, lat, lon) = ip_geolocate(store).await?;
    persist_user_location(store, &label, lat, lon, "ip");
    Ok((label, lat, lon, "ip".into()))
}

pub async fn places_search_query(
    store: &AgentStore,
    query: &str,
    location: Option<&str>,
    radius_m: f64,
    limit: usize,
    open_now_flag: bool,
) -> Result<Value, String> {
    let open_now = open_now_flag || query_wants_open_now(query);
    let normalized_query = normalize_places_query(query);
    let query = normalized_query.as_str();
    let (label, lat, lon, source) = resolve_user_location(store, location).await?;
    let radius = radius_m.clamp(200.0, 10_000.0);
    let limit = limit.clamp(1, 10);
    let allow_private = crate::net_guard::allow_private(store);
    let google_key = crate::secrets::get_secret("googlePlacesApiKey")
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty());
    let mut google_error: Option<String> = None;
    if let Some(key) = google_key {
        let client = crate::net_guard::client(20, allow_private);
        let mut body = json!({
            "textQuery": query,
            "languageCode": "fr",
            "maxResultCount": (limit * 4).clamp(5, 20),
            "locationBias": {"circle": {"center": {"latitude": lat, "longitude": lon}, "radius": radius}},
        });
        if open_now {
            body["openNow"] = json!(true);
        }
        let field_mask = "places.id,places.displayName,places.formattedAddress,places.location,places.rating,places.userRatingCount,places.regularOpeningHours,places.priceLevel,places.nationalPhoneNumber,places.websiteUri,places.googleMapsUri,places.types,places.primaryTypeDisplayName,places.businessStatus";
        match client
            .post("https://places.googleapis.com/v1/places:searchText")
            .header("X-Goog-Api-Key", &key)
            .header("X-Goog-FieldMask", field_mask)
            .json(&body)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
                Ok(payload) => {
                    let items =
                        extract_places_from_google(&payload, lat, lon, query, limit, open_now);
                    if items.is_empty() {
                        google_error = Some(format!("aucun lieu Google Places pour « {query} »"));
                    } else {
                        let mut notice = "Données Google Places : notes, avis et ouverture fournis par Google ; vérifiez avant de vous déplacer.".to_string();
                        if open_now {
                            notice.push_str(" Filtre « ouvert maintenant » appliqué.");
                        }
                        return Ok(json!({
                            "location": {"label": label, "lat": lat, "lon": lon, "source": source},
                            "query": query,
                            "radiusM": radius.round() as i64,
                            "openNowFilter": open_now,
                            "provider": "google_places",
                            "count": items.len(),
                            "items": items,
                            "notice": notice
                        }));
                    }
                }
                Err(e) => google_error = Some(format!("réponse Google Places invalide ({e})")),
            },
            Ok(resp) => {
                let status = resp.status().as_u16();
                let text = resp.text().await.unwrap_or_default();
                let msg = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| {
                        v.pointer("/error/message")
                            .and_then(|m| m.as_str())
                            .map(String::from)
                    })
                    .unwrap_or_else(|| crate::sandbox::truncate_chars(&text, 140));
                google_error = Some(format!("Google Places HTTP {status} : {msg}"));
            }
            Err(e) => google_error = Some(format!("Google Places indisponible ({e})")),
        }
    }
    let (key, regex) = places_osm_filter(query);
    let fetch = (limit * 8).clamp(30, 80);
    let ql = format!(
        "[out:json][timeout:20];nwr[\"{key}\"~\"^({regex})$\"](around:{},{lat:.6},{lon:.6});out center tags {fetch};",
        radius.round()
    );
    let client = crate::net_guard::client(25, allow_private);
    let mut last_err = String::new();
    for url in [
        "https://overpass-api.de/api/interpreter",
        "https://overpass.private.coffee/api/interpreter",
        "https://overpass.openstreetmap.fr/api/interpreter",
        "https://overpass.osm.ch/api/interpreter",
        "https://overpass.kumi.systems/api/interpreter",
        "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
    ] {
        match client
            .post(url)
            .header("Accept", "application/json")
            .form(&[("data", ql.as_str())])
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
                Ok(payload) => {
                    let items =
                        extract_places_from_overpass(&payload, lat, lon, query, limit, open_now);
                    let mut notice = match &google_error {
                        Some(err) => format!(
                            "Google Places indisponible ({err}) — repli sur OpenStreetMap. Données OpenStreetMap : pas de notes/avis, horaires et fermetures à vérifier avant de se déplacer."
                        ),
                        None => "Données OpenStreetMap : pas de notes/avis, horaires et fermetures à vérifier avant de se déplacer. Configurez une clé Google Places dans Fournisseurs pour les notes/avis et « ouvert maintenant ».".to_string(),
                    };
                    if open_now {
                        notice.push_str(
                            " Filtre « ouvert maintenant » appliqué (horaires inconnus exclus).",
                        );
                    }
                    return Ok(json!({
                        "location": {"label": label, "lat": lat, "lon": lon, "source": source},
                        "query": query,
                        "radiusM": radius.round() as i64,
                        "openNowFilter": open_now,
                        "provider": "openstreetmap",
                        "count": items.len(),
                        "items": items,
                        "notice": notice
                    }));
                }
                Err(e) => last_err = format!("réponse Overpass invalide ({e})"),
            },
            Ok(resp) => last_err = format!("Overpass HTTP {}", resp.status().as_u16()),
            Err(e) => last_err = format!("Overpass indisponible ({e})"),
        }
    }
    let prefix = match &google_error {
        Some(err) => format!("{err} ; "),
        None => String::new(),
    };
    Err(format!(
        "Recherche de lieux indisponible : {prefix}{last_err}"
    ))
}

/// Formate le résultat de `places_search_query` en contexte système pour Discuter/Auto.
fn format_local_discovery_context(v: &Value) -> String {
    let loc = v["location"]["label"].as_str().unwrap_or("votre position");
    let source = v["location"]["source"].as_str().unwrap_or("manual");
    let source_label = if source == "ip" {
        "position estimée par IP"
    } else if source == "explicit" {
        "lieu précisé dans la demande"
    } else {
        "position enregistrée"
    };
    let provider = v["provider"].as_str().unwrap_or("openstreetmap");
    let from_google = provider == "google_places";
    let provider_label = if from_google {
        "Google Places"
    } else {
        "OpenStreetMap"
    };
    let items = v["items"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        let filter_note = if v["openNowFilter"].as_bool().unwrap_or(false) {
            " avec le filtre « ouvert maintenant »"
        } else {
            ""
        };
        return format!(
            "[Recherche locale automatique] Aucun lieu trouvé autour de {loc} ({source_label}) dans {provider_label}{filter_note}, même en élargissant le rayon jusqu'à 6 km. La position est déjà connue et réutilisée automatiquement : ne demande ni la ville/le quartier ni le type de lieu ; indique simplement qu'aucun lieu n'a été trouvé et n'invente aucune adresse."
        );
    }
    let mut out = format!(
        "Résultats locaux automatiques ({provider_label}, autour de {loc} — {source_label}) :\n"
    );
    for (i, it) in items.iter().enumerate() {
        let name = it["name"].as_str().unwrap_or("");
        let cat = it["category"].as_str().unwrap_or("");
        let cuisine = it["cuisine"].as_str().unwrap_or("");
        let addr = it["address"].as_str().unwrap_or("");
        let dist = it["distanceM"].as_i64().unwrap_or(0);
        let hours = it["openingHours"].as_str().unwrap_or("");
        let phone = it["phone"].as_str().unwrap_or("");
        let site = it["website"].as_str().unwrap_or("");
        let map = it["mapUrl"].as_str().unwrap_or("");
        let mut details: Vec<String> = Vec::new();
        if !cat.is_empty() {
            details.push(cat.to_string());
        }
        if !cuisine.is_empty() {
            details.push(format!("cuisine: {cuisine}"));
        }
        if !addr.is_empty() {
            details.push(addr.to_string());
        }
        details.push(format!("{dist} m"));
        if let Some(r) = it["rating"].as_f64() {
            let reviews = it["reviewCount"].as_i64().unwrap_or(0);
            let avis = if reviews > 0 {
                format!(" ({reviews} avis)")
            } else {
                String::new()
            };
            details.push(format!("note: {r:.1}/5{avis}"));
        }
        match it["openNow"].as_bool() {
            Some(true) => details.push("ouvert maintenant".into()),
            Some(false) => details.push("fermé actuellement".into()),
            None => {}
        }
        if let Some(price) = it["priceLabel"].as_str().filter(|s| !s.is_empty()) {
            details.push(format!("prix: {price}"));
        }
        if !hours.is_empty() {
            details.push(format!("horaires: {hours}"));
        }
        if !phone.is_empty() {
            details.push(format!("tél: {phone}"));
        }
        if !site.is_empty() {
            details.push(format!("site: {site}"));
        }
        if !map.is_empty() {
            details.push(format!("carte: {map}"));
        }
        out.push_str(&format!("{}. {name} — {}\n", i + 1, details.join(" | ")));
    }
    if from_google {
        out.push_str("Utilise ces lieux réels pour répondre précisément (nom, distance, adresse, note/avis, ouvert maintenant, prix, horaires, lien carte). La position est déjà connue et réutilisée automatiquement : ne demande ni « où ? » ni le type de lieu, réponds directement avec ces propositions. Cite Google Places et précise que les notes, avis et horaires peuvent changer : vérifie avant de te déplacer. N'invente jamais de lieu, d'adresse ni de numéro de téléphone. Si l'utilisateur veut réserver ou commander, explique ce qui est faisable (ouvrir le site/lien) et demande confirmation avant toute action.");
    } else {
        out.push_str("Utilise ces lieux réels pour répondre précisément (nom, distance, adresse, horaires, lien carte). La position est déjà connue et réutilisée automatiquement : ne demande ni « où ? » ni le type de lieu, réponds directement avec ces propositions. Cite OpenStreetMap et précise que les notes/avis ne sont pas fournis et que les horaires doivent être vérifiés. N'invente jamais de lieu, d'adresse ni de numéro de téléphone. Si l'utilisateur veut réserver ou commander, explique ce qui est faisable (ouvrir le site/lien) et demande confirmation avant toute action.");
    }
    out
}

/// Contexte local injecté automatiquement dans une question de chat (« j'ai faim ») pour que le
/// mode Discuter / Auto réponde avec de vrais lieux autour de l'utilisateur, comme un agent.
/// La requête est normalisée (« j'ai faim » → « restaurant ») et la position enregistrée (ou la
/// détection IP mise en cache) est réutilisée sans redemander ville ni type de lieu.
pub async fn local_discovery_context(store: &AgentStore, prompt: &str) -> Option<String> {
    if !looks_like_local_query(prompt) {
        return None;
    }
    let open_now = query_wants_open_now(prompt);
    let query = local_search_query(prompt);
    let mut last_ok: Option<Value> = None;
    let mut last_err: Option<String> = None;
    for radius in [1500.0_f64, 3000.0, 6000.0] {
        match places_search_query(store, &query, None, radius, 5, open_now).await {
            Ok(v) => {
                if v["items"]
                    .as_array()
                    .map(|a| !a.is_empty())
                    .unwrap_or(false)
                {
                    return Some(format_local_discovery_context(&v));
                }
                last_ok = Some(v);
            }
            Err(e) => {
                last_err = Some(e);
                break;
            }
        }
    }
    if let Some(v) = last_ok {
        return Some(format_local_discovery_context(&v));
    }
    let err = last_err.unwrap_or_else(|| "erreur inconnue".into());
    Some(format!(
        "[Recherche locale automatique] Recherche de lieux impossible pour « {query} » : {err}. La position enregistrée (userLocation/userLat/userLon) et la détection IP mise en cache sont réutilisées automatiquement : ne redemande pas la ville ni le type de lieu à chaque demande. Explique brièvement l'indisponibilité ; si aucune position n'a jamais été enregistrée, indique une seule fois où la renseigner dans Réglages › Mémoire."
    ))
}

// ---------------------------------------------------------------- rappels en langage naturel

fn parse_time_of_day(s: &str) -> Option<(u32, u32)> {
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let h_txt: String = chars[start..i].iter().collect();
            let h: u32 = h_txt.parse().ok()?;
            let mut m = 0u32;
            if i < chars.len() && (chars[i] == ':' || chars[i] == 'h') {
                i += 1;
                let ms = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i > ms && i - ms <= 2 {
                    m = chars[ms..i].iter().collect::<String>().parse().ok()?;
                }
            } else if start > 0 && chars[start - 1].is_ascii_digit() {
                continue;
            }
            if h <= 23 && m <= 59 {
                return Some((h, m));
            }
        } else {
            i += 1;
        }
    }
    None
}

/// Analyse une date/heure naturelle en français (« demain à 10h », « dans 30 minutes »,
/// « ce soir à 20h30 », « lundi 9h », « 2026-12-31 18:00 ») et retourne (timestamp ms, libellé).
pub fn parse_reminder_when(
    input: &str,
    now: chrono::DateTime<chrono::Local>,
) -> Result<(i64, String), String> {
    use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike};
    let raw = input.trim();
    if raw.is_empty() {
        return Err("Date/heure du rappel manquante.".into());
    }
    // Formats explicites.
    for fmt in [
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M",
        "%d/%m/%Y %H:%M",
        "%d/%m/%Y %Hh%M",
        "%d/%m/%Y %Hh",
    ] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(raw, fmt) {
            if let Some(dt) = now.timezone().from_local_datetime(&ndt).earliest() {
                if dt <= now {
                    return Err("La date du rappel est déjà passée.".into());
                }
                return Ok((
                    dt.timestamp_millis(),
                    dt.format("%d/%m/%Y %H:%M").to_string(),
                ));
            }
        }
    }
    for fmt in ["%Y-%m-%d", "%d/%m/%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(raw, fmt) {
            let ndt = d.and_hms_opt(9, 0, 0).unwrap();
            if let Some(dt) = now.timezone().from_local_datetime(&ndt).earliest() {
                if dt <= now {
                    return Err("La date du rappel est déjà passée.".into());
                }
                return Ok((
                    dt.timestamp_millis(),
                    dt.format("%d/%m/%Y %H:%M").to_string(),
                ));
            }
        }
    }
    let folded = fold_text(raw);
    // « dans N minutes/heures/jours/semaines »
    if let Some(rest) = folded.strip_prefix("dans ") {
        let parts: Vec<&str> = rest.split_whitespace().collect();
        if let Some(n) = parts.first().and_then(|p| p.parse::<i64>().ok()) {
            let unit = parts.get(1).copied().unwrap_or("");
            let dur = if unit.starts_with("seconde") {
                Duration::seconds(n)
            } else if unit.starts_with("minute") || unit == "min" {
                Duration::minutes(n)
            } else if unit.starts_with("heure") || unit == "h" {
                Duration::hours(n)
            } else if unit.starts_with("jour") {
                Duration::days(n)
            } else if unit.starts_with("semaine") {
                Duration::weeks(n)
            } else {
                return Err(
                    "Unité de durée non reconnue (minutes, heures, jours, semaines).".into(),
                );
            };
            let dt = now + dur;
            return Ok((
                dt.timestamp_millis(),
                dt.format("%d/%m/%Y %H:%M").to_string(),
            ));
        }
    }
    let day_offset = if folded.contains("apres demain") {
        2
    } else if folded.contains("demain") {
        1
    } else {
        0
    };
    let mut date = now.date_naive() + Duration::days(day_offset);
    let weekdays = [
        ("lundi", 1u32),
        ("mardi", 2),
        ("mercredi", 3),
        ("jeudi", 4),
        ("vendredi", 5),
        ("samedi", 6),
        ("dimanche", 7),
    ];
    let weekday_target = weekdays
        .iter()
        .find(|(name, _)| folded.contains(name))
        .map(|(_, n)| *n);
    let explicit_time = parse_time_of_day(&folded);
    let default_time = if folded.contains("ce soir") {
        Some((20u32, 0u32))
    } else if folded.contains("ce midi") {
        Some((12, 0))
    } else if folded.contains("apres midi") {
        Some((15, 0))
    } else if folded.contains("ce matin") {
        Some((9, 0))
    } else {
        None
    };
    let time = explicit_time.or(default_time);
    if let Some(target) = weekday_target {
        let cur = now.weekday().number_from_monday() as i64;
        let mut diff = (target as i64 + 7 - cur) % 7;
        let (h, m) = time.unwrap_or((9, 0));
        if diff == 0 {
            let today_at = now.date_naive().and_hms_opt(h, m, 0).unwrap();
            let passed = today_at <= now.naive_local();
            if passed {
                diff = 7;
            }
        }
        date = now.date_naive() + Duration::days(diff);
        let ndt = date.and_hms_opt(h, m, 0).unwrap();
        let dt = now
            .timezone()
            .from_local_datetime(&ndt)
            .earliest()
            .ok_or("Date locale invalide.")?;
        return Ok((
            dt.timestamp_millis(),
            dt.format("%d/%m/%Y %H:%M").to_string(),
        ));
    }
    let has_explicit_date = day_offset > 0 || folded.contains("aujourd hui");
    if time.is_none() && !has_explicit_date {
        return Err(
            "Date/heure non reconnue. Exemples : « demain à 10h », « dans 30 minutes », « ce soir à 20h30 », « lundi 9h », « 2026-12-31 18:00 »."
                .into(),
        );
    }
    let (h, m) = time.unwrap_or((9, 0));
    let ndt = date.and_hms_opt(h, m, 0).unwrap();
    let mut dt = now
        .timezone()
        .from_local_datetime(&ndt)
        .earliest()
        .ok_or("Date locale invalide.")?;
    if dt <= now && !has_explicit_date {
        if folded.contains("ce soir")
            || folded.contains("ce midi")
            || folded.contains("ce matin")
            || folded.contains("apres midi")
        {
            return Err("L'heure indiquée est déjà passée aujourd'hui.".into());
        }
        let next = date + Duration::days(1);
        let next_ndt = next.and_hms_opt(h, m, 0).unwrap();
        dt = now
            .timezone()
            .from_local_datetime(&next_ndt)
            .earliest()
            .ok_or("Date locale invalide.")?;
    } else if dt <= now {
        return Err("La date du rappel est déjà passée.".into());
    }
    let _ = NaiveTime::from_hms_opt(h, m, 0);
    Ok((
        dt.timestamp_millis(),
        dt.format("%d/%m/%Y %H:%M").to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policies_are_safe_by_default() {
        assert_eq!(default_policy("read_file"), "allow");
        assert_eq!(default_policy("web_fetch"), "allow");
        assert_eq!(default_policy("run_shell"), "ask");
        assert_eq!(default_policy("write_file"), "ask");
        assert_eq!(default_policy("computer_click"), "ask");
        assert_eq!(default_policy("mcp__x__y"), "ask");
        assert_eq!(default_policy("skill_test"), "ask");
    }

    #[test]
    fn html_extraction_strips_scripts_and_keeps_text() {
        let html = "<html><head><script>alert(1)</script><style>p{color:red}</style></head><body><h1>Titre</h1><p>Bonjour &amp; <b>monde</b></p><p>Ligne deux</p></body></html>";
        let text = html_to_text(html);
        assert!(text.contains("Titre"));
        assert!(text.contains("Bonjour & monde"));
        assert!(!text.contains("alert"));
        assert!(!text.contains("color:red"));
        assert!(text.contains('\n'));
    }

    #[test]
    fn parses_duckduckgo_results() {
        let html = r#"<div class="result"><a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fpage&amp;rut=abc">Exemple <b>titre</b></a><a class="result__snippet">Un résumé &amp; utile</a></div>"#;
        let items = parse_ddg_html(html, 5);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["url"], "https://example.com/page");
        assert!(items[0]["title"].as_str().unwrap().contains("Exemple"));
        assert!(items[0]["snippet"].as_str().unwrap().contains("résumé"));
    }
    #[test]
    fn disabled_skills_are_hidden_from_tool_definitions() {
        let base = std::env::temp_dir().join(format!(
            "wroom-skills-defs-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let _ = std::fs::create_dir_all(&base);
        let store = AgentStore::new(&base);
        store.init().unwrap();
        store
            .skill_save_full(
                "proc_active",
                "active",
                "procedure",
                "## Active",
                "auto",
                Some("run_1"),
            )
            .unwrap();
        let off = store
            .skill_save_full(
                "proc_off",
                "désactivée",
                "procedure",
                "## Off",
                "manual",
                None,
            )
            .unwrap();
        store.skill_set_enabled(&off, false).unwrap();
        let names: Vec<String> = all_defs(&store)
            .iter()
            .filter_map(|d| d["name"].as_str().map(String::from))
            .collect();
        assert!(names.contains(&"skill_proc_active".to_string()));
        assert!(!names.contains(&"skill_proc_off".to_string()));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn exposes_delegate_task_tool() {
        let defs = builtin_defs();
        let d = defs
            .iter()
            .find(|d| d["name"] == "delegate_task")
            .expect("delegate_task tool");
        assert!(d["description"].as_str().unwrap().contains("sous-agent"));
        assert_eq!(d["inputSchema"]["required"][0], "task");
    }

    #[test]
    fn tool_selection_trims_prompt_but_keeps_relevant_tools() {
        let mut defs = builtin_defs();
        defs.push(json!({"name": "email_send", "description": "Envoyer un email"}));
        defs.push(json!({"name": "instagram_publish_image", "description": "Publier une image sur Instagram"}));
        let simple = select_tools_for_goal(&defs, "Quelle est la capitale du Maroc ?");
        let names: Vec<&str> = simple.iter().filter_map(|d| d["name"].as_str()).collect();
        assert!(names.contains(&"web_search"));
        assert!(!names.contains(&"browser_click"));
        assert!(!names.contains(&"run_shell"));
        assert!(!names.contains(&"email_send"));
        assert!(
            simple.len() < defs.len() / 2,
            "trop d'outils: {}",
            simple.len()
        );

        let mail = select_tools_for_goal(&defs, "Envoie un email à Paul pour le rendez-vous");
        let mail_names: Vec<&str> = mail.iter().filter_map(|d| d["name"].as_str()).collect();
        assert!(mail_names.contains(&"email_send"));

        let web = select_tools_for_goal(&defs, "Ouvre le site example.com et clique sur le bouton");
        let web_names: Vec<&str> = web.iter().filter_map(|d| d["name"].as_str()).collect();
        assert!(web_names.contains(&"browser_click"));
        assert!(!web_names.contains(&"email_send"));

        let insta = select_tools_for_goal(&defs, "Publie une photo sur Instagram");
        let insta_names: Vec<&str> = insta.iter().filter_map(|d| d["name"].as_str()).collect();
        assert!(insta_names.contains(&"instagram_publish_image"));

        let long = "mot ".repeat(200);
        assert_eq!(select_tools_for_goal(&defs, &long).len(), defs.len());
    }

    #[test]
    fn local_places_query_and_overpass_parsing() {
        assert!(looks_like_local_query("j'ai faim"));
        assert!(looks_like_local_query("un bon restaurant près de moi"));
        assert!(looks_like_local_query("où manger ce soir ?"));
        assert!(!looks_like_local_query("Quelle est la capitale du Maroc ?"));
        let payload = json!({"elements": [
            {"type": "node", "lat": 33.9716, "lon": -6.8498, "tags": {"name": "Chez Ali", "amenity": "restaurant", "cuisine": "moroccan", "opening_hours": "Mo-Su 11:00-23:00", "addr:street": "Avenue Hassan II", "addr:housenumber": "12", "phone": "+212500000000"}},
            {"type": "way", "center": {"lat": 33.9750, "lon": -6.8400}, "tags": {"name": "Café Central", "amenity": "cafe"}},
            {"type": "node", "lat": 34.0, "lon": -6.85, "tags": {"name": "Sans categorie"}}
        ]});
        let items =
            extract_places_from_overpass(&payload, 33.9716, -6.8498, "restaurant", 5, false);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0]["name"], "Chez Ali");
        assert!(items[0]["distanceM"].as_i64().unwrap() < 50);
        assert!(items[0]["mapUrl"]
            .as_str()
            .unwrap()
            .contains("openstreetmap.org"));
        let pizza = json!({"elements": [
            {"type": "node", "lat": 33.97, "lon": -6.85, "tags": {"name": "Pizza Roma", "amenity": "restaurant"}},
            {"type": "node", "lat": 33.98, "lon": -6.85, "tags": {"name": "Chez Ali", "amenity": "restaurant"}}
        ]});
        let pi = extract_places_from_overpass(&pizza, 33.9716, -6.8498, "pizza", 5, false);
        assert_eq!(pi.len(), 1);
        assert_eq!(pi[0]["name"], "Pizza Roma");
    }

    #[test]
    fn hunger_normalizes_to_restaurant_and_location_cache_is_reused() {
        assert_eq!(local_search_query("j'ai faim"), "restaurant");
        assert_eq!(local_search_query("J’AI FAIM !"), "restaurant");
        assert_eq!(local_search_query("où manger ce soir ?"), "restaurant");
        assert_eq!(normalize_places_query("j'ai faim de pizza"), "pizza");
        assert_eq!(normalize_places_query("un café près de moi"), "café");
        assert_eq!(normalize_places_query("pharmacie de garde"), "pharmacie");
        assert_eq!(
            normalize_places_query("restaurant marocain"),
            "restaurant marocain"
        );
        assert_eq!(
            normalize_places_query("un bon restaurant près de moi"),
            "un bon restaurant près de moi"
        );
        assert_eq!(normalize_places_query(""), "restaurant");

        let base =
            std::env::temp_dir().join(format!("wroom-location-{}", uuid::Uuid::new_v4().simple()));
        let _ = std::fs::create_dir_all(&base);
        let store = AgentStore::new(&base);
        store.init().unwrap();
        assert!(stored_user_location(&store).is_none());

        // Position IP persistée : réutilisée telle quelle (aucun réseau nécessaire ici).
        persist_user_location(&store, "Fribourg, Suisse", 46.802374, 7.151668, "ip");
        let cached = stored_user_location(&store).expect("position en cache");
        assert_eq!(cached.0, "Fribourg, Suisse");
        assert!((cached.1 - 46.802374).abs() < 1e-5);
        assert_eq!(cached.3, "ip");
        assert_eq!(store.kv_get("userLocationSource").as_deref(), Some("ip"));
        assert!(store.kv_get("userLocationResolvedAt").is_some());

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let loc = rt
            .block_on(resolve_user_location(&store, None))
            .expect("cache utilisé sans réseau");
        assert_eq!(loc.0, "Fribourg, Suisse");
        assert_eq!(loc.3, "ip");
        // Un lieu explicite identique à la position enregistrée réutilise aussi le cache.
        let loc2 = rt
            .block_on(resolve_user_location(&store, Some("fribourg, suisse")))
            .expect("cache réutilisé pour le même lieu");
        assert_eq!(loc2.1, loc.1);
        assert_eq!(loc2.3, "ip");

        // Position manuelle : libellé + coordonnées stockés, source manual.
        store.kv_set("userLocation", "Rabat, Maroc").unwrap();
        store.kv_set("userLat", "33.971600").unwrap();
        store.kv_set("userLon", "-6.849800").unwrap();
        store.kv_set("userLocationSource", "manual").unwrap();
        let manual = rt.block_on(resolve_user_location(&store, None)).unwrap();
        assert_eq!(manual.0, "Rabat, Maroc");
        assert_eq!(manual.1, 33.9716);
        assert_eq!(manual.2, -6.8498);
        assert_eq!(manual.3, "manual");
        let view = location_view(&store);
        assert_eq!(view["label"], "Rabat, Maroc");
        assert_eq!(view["source"], "manual");
        assert_eq!(view["hasCoordinates"], true);

        // Sans coordonnées, une position saisie est géocodée puis persistée une seule fois.
        store.kv_set("userLat", "").unwrap();
        store.kv_set("userLon", "").unwrap();
        assert!(stored_user_location(&store).is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parses_natural_french_reminder_dates() {
        use chrono::{Datelike, TimeZone, Timelike};
        let now = chrono::Local
            .with_ymd_and_hms(2026, 12, 31, 12, 0, 0)
            .single()
            .unwrap();
        let (at, _) = parse_reminder_when("dans 5 minutes", now).unwrap();
        let d = chrono::Local.timestamp_millis_opt(at).single().unwrap();
        assert_eq!((d.hour(), d.minute()), (12, 5));
        let (at, _) = parse_reminder_when("demain à 10h", now).unwrap();
        let d = chrono::Local.timestamp_millis_opt(at).single().unwrap();
        assert_eq!((d.day(), d.hour(), d.minute()), (1, 10, 0));
        let (at, _) = parse_reminder_when("ce soir à 20h30", now).unwrap();
        let d = chrono::Local.timestamp_millis_opt(at).single().unwrap();
        assert_eq!((d.day(), d.hour(), d.minute()), (31, 20, 30));
        // 31/12/2026 est un jeudi : « lundi 9h » => lundi 4 janvier 2027.
        let (at, _) = parse_reminder_when("lundi 9h", now).unwrap();
        let d = chrono::Local.timestamp_millis_opt(at).single().unwrap();
        assert_eq!((d.month(), d.day(), d.hour()), (1, 4, 9));
        let (at, _) = parse_reminder_when("2027-01-02 18:00", now).unwrap();
        let d = chrono::Local.timestamp_millis_opt(at).single().unwrap();
        assert_eq!((d.day(), d.hour()), (2, 18));
        assert!(parse_reminder_when("bientôt", now).is_err());
        assert!(parse_reminder_when("2020-01-01 10:00", now).is_err());
    }

    #[test]
    fn parses_opening_hours_and_google_places_payload() {
        use chrono::TimeZone;
        let mon = chrono::Local
            .with_ymd_and_hms(2026, 12, 28, 12, 0, 0)
            .single()
            .unwrap();
        assert_eq!(parse_open_now("24/7", mon), Some(true));
        assert_eq!(parse_open_now("Mo-Fr 09:00-18:00", mon), Some(true));
        assert_eq!(
            parse_open_now(
                "Mo-Fr 09:00-18:00",
                chrono::Local
                    .with_ymd_and_hms(2026, 12, 28, 19, 0, 0)
                    .single()
                    .unwrap()
            ),
            Some(false)
        );
        assert_eq!(parse_open_now("Mo,We 10:00-20:00", mon), Some(true));
        assert_eq!(parse_open_now("Tu 10:00-20:00", mon), Some(false));
        assert_eq!(parse_open_now("unknown", mon), None);
        assert!(query_wants_open_now("un restaurant ouvert maintenant"));
        assert!(!query_wants_open_now("un restaurant près de moi"));
        assert_eq!(
            google_price_label(&json!("PRICE_LEVEL_MODERATE")).as_deref(),
            Some("€€")
        );
        assert_eq!(
            google_price_label(&json!("PRICE_LEVEL_VERY_EXPENSIVE")).as_deref(),
            Some("€€€€")
        );
        let payload = json!({"places": [
            {"displayName": {"text": "Chez Google"}, "formattedAddress": "12 rue Test, Rabat", "location": {"latitude": 33.9716, "longitude": -6.8498}, "rating": 4.6, "userRatingCount": 123, "regularOpeningHours": {"openNow": true, "weekdayDescriptions": ["lundi: 09:00–23:00"]}, "priceLevel": "PRICE_LEVEL_MODERATE", "nationalPhoneNumber": "+212500000000", "websiteUri": "https://example.com", "googleMapsUri": "https://maps.google.com/?cid=1", "primaryTypeDisplayName": {"text": "Restaurant"}, "types": ["restaurant"], "businessStatus": "OPERATIONAL"},
            {"displayName": {"text": "Fermé"}, "formattedAddress": "Ailleurs", "location": {"latitude": 33.98, "longitude": -6.85}, "regularOpeningHours": {"openNow": false}},
            {"displayName": {"text": "Définitivement fermé"}, "location": {"latitude": 33.97, "longitude": -6.85}, "businessStatus": "CLOSED_PERMANENTLY"}
        ]});
        let items = extract_places_from_google(&payload, 33.9716, -6.8498, "restaurant", 5, false);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["name"], "Chez Google");
        assert_eq!(items[0]["source"], "google_places");
        assert_eq!(items[0]["rating"], 4.6);
        assert_eq!(items[0]["reviewCount"], 123);
        assert_eq!(items[0]["openNow"], true);
        assert_eq!(items[0]["priceLabel"], "€€");
        let only_open =
            extract_places_from_google(&payload, 33.9716, -6.8498, "restaurant", 5, true);
        assert_eq!(only_open.len(), 1);
        assert_eq!(only_open[0]["name"], "Chez Google");
    }

    #[test]
    fn media_and_library_tools_are_exposed_with_safe_policies() {
        let defs = builtin_defs();
        let names: Vec<&str> = defs.iter().filter_map(|d| d["name"].as_str()).collect();
        for n in [
            "library_search",
            "generate_image",
            "generate_video",
            "media_job_status",
            "edit_image",
            "library_publish",
        ] {
            assert!(names.contains(&n), "outil manquant : {n}");
        }
        assert_eq!(default_policy("library_search"), "allow");
        assert_eq!(default_policy("edit_image"), "allow");
        assert_eq!(default_policy("media_job_status"), "allow");
        assert_eq!(default_policy("generate_image"), "ask");
        assert_eq!(default_policy("generate_video"), "ask");
        assert_eq!(default_policy("library_publish"), "ask");
        let goal = "Génère un visuel de campagne, retouche-le au format Instagram puis publie-le sur Facebook";
        let picked = select_tools_for_goal(&defs, goal);
        let picked_names: Vec<&str> = picked.iter().filter_map(|d| d["name"].as_str()).collect();
        assert!(picked_names.contains(&"generate_image"));
        assert!(picked_names.contains(&"edit_image"));
        assert!(picked_names.contains(&"library_publish"));
        assert!(picked_names.contains(&"library_search"));
        let small_talk = select_tools_for_goal(&defs, "Quelle est la capitale du Maroc ?");
        let small_names: Vec<&str> = small_talk
            .iter()
            .filter_map(|d| d["name"].as_str())
            .collect();
        assert!(!small_names.contains(&"generate_image"));
        assert!(!small_names.contains(&"library_publish"));
    }

    #[test]
    fn image_attachments_are_compressed_and_collected_for_vision() {
        use base64::Engine as _;
        let dir = std::env::temp_dir().join(format!(
            "wroom-vision-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("capture.png");
        let img = image::RgbImage::from_pixel(640, 360, image::Rgb([40, 90, 200]));
        img.save(&path).unwrap();
        let att = image_attachment_from_path(&path, "capture test").expect("pièce jointe image");
        assert_eq!(att["mime"], "image/jpeg");
        assert_eq!(att["label"], "capture test");
        let raw = base64::engine::general_purpose::STANDARD
            .decode(att["data"].as_str().unwrap())
            .unwrap();
        let decoded = image::load_from_memory(&raw).unwrap();
        assert!(
            decoded.width() <= 1280 && decoded.height() <= 1280,
            "image redimensionnée: {}x{}",
            decoded.width(),
            decoded.height()
        );

        let screen = json!({"path": path.to_string_lossy()});
        assert_eq!(result_images("browser_screenshot", &screen, &dir).len(), 1);
        assert_eq!(result_images("computer_screenshot", &screen, &dir).len(), 1);
        let generated = json!({"status": "completed", "assets": [{"id": "ast_1", "kind": "image", "path": path.to_string_lossy()}]});
        assert_eq!(result_images("generate_image", &generated, &dir).len(), 1);
        assert_eq!(result_images("media_job_status", &generated, &dir).len(), 1);
        assert_eq!(
            result_images(
                "edit_image",
                &json!({"asset": {"id": "ast_2", "kind": "image", "path": path.to_string_lossy()}}),
                &dir
            )
            .len(),
            1
        );
        assert!(result_images("library_search", &json!({"items": []}), &dir).is_empty());
        let found = json!({"items": [{"id": "ast_1", "kind": "image", "path": path.to_string_lossy()}, {"id": "ast_2", "kind": "image", "path": path.to_string_lossy()}, {"id": "ast_3", "kind": "image", "path": path.to_string_lossy()}]});
        assert_eq!(result_images("library_search", &found, &dir).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
