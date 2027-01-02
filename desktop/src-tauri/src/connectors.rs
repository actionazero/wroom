//! Connectors for the agent: Telegram, Discord, Slack, generic webhook, GitHub, Notion,
//! RSS/Atom feeds, calendar (ICS), e-mail (SMTP/IMAP via python stdlib) and WhatsApp Cloud API.
//! Secrets live in the OS keyring; non-secret configuration lives in SQLite.
use crate::agent_db::AgentStore;
use crate::sandbox::{binary_available, truncate_chars};
use base64::Engine as _;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

pub fn secret_fields(kind: &str) -> &'static [&'static str] {
    match kind {
        "telegram" | "github" | "notion" => &["token"],
        "instagram" => &["token"],
        "whatsapp" => &["token", "verifyToken", "appSecret"],
        "email" => &["password", "oauthClientSecret", "oauthRefreshToken"],
        "calendar" => &["caldavPassword", "oauthClientSecret", "oauthRefreshToken"],
        "googleDrive" => &["oauthClientSecret", "oauthRefreshToken"],
        "dropbox" => &["token"],
        "stripe" => &["apiKey"],
        "paypal" => &["clientSecret"],
        "poppy" => &["token"],
        "vm" => &["privateKey"],
        "metaAds" | "hubspot" | "customHttp" => &["token"],
        "xero" => &["clientSecret", "refreshToken"],
        "discord" => &["botToken"],
        "slack" => &["botToken", "signingSecret", "appToken"],
        "webhook" | "rss" => &[],
        _ => &["token"],
    }
}

pub fn secret_id(connector_id: &str, field: &str) -> String {
    format!("connector:{connector_id}:{field}")
}

/// Human-readable field label from the connector schema (falls back to the raw field name).
pub fn secret_field_label(kind: &str, field: &str) -> String {
    kind_schema()
        .as_array()
        .and_then(|kinds| kinds.iter().find(|k| k["kind"].as_str() == Some(kind)))
        .and_then(|k| k["fields"].as_array())
        .and_then(|fields| fields.iter().find(|f| f["name"].as_str() == Some(field)))
        .and_then(|f| f["label"].as_str())
        .unwrap_or(field)
        .to_string()
}

pub fn kind_schema() -> Value {
    json!([
        {
            "kind": "telegram", "label": "Telegram", "description": "Bot Telegram : envoi de messages et réception des messages autorisés dans l'Agent.",
            "fields": [
                {"name": "token", "label": "Jeton du bot (BotFather)", "secret": true, "required": true},
                {"name": "chatIds", "label": "Identifiants de chat autorisés (séparés par des virgules)", "required": false},
                {"name": "polling", "label": "Recevoir les messages entrants", "type": "boolean", "required": false}
            ]
        },
        {
            "kind": "discord", "label": "Discord", "description": "Envoi et lecture de messages Discord : webhook et/ou bot (jeton + salon).",
            "fields": [
                {"name": "webhookUrl", "label": "URL du webhook (optionnelle)", "required": false},
                {"name": "botToken", "label": "Jeton de bot Discord (entrant/sortant)", "secret": true, "required": false},
                {"name": "channelId", "label": "Identifiant du salon (lecture / bot)", "required": false},
                {"name": "publicKey", "label": "Clé publique Discord (interactions webhook, hex)", "required": false}
            ]
        },
        {
            "kind": "slack", "label": "Slack", "description": "Envoi et lecture de messages Slack : webhook et/ou bot (jeton + canal).",
            "fields": [
                {"name": "webhookUrl", "label": "URL du webhook (optionnelle)", "required": false},
                {"name": "botToken", "label": "Jeton de bot Slack (xoxb-…)", "secret": true, "required": false},
                {"name": "signingSecret", "label": "Signing secret Slack (événements entrants /v1/connectors/slack/events)", "secret": true, "required": false},
                {"name": "appToken", "label": "Jeton d'application Slack (xapp-…, Socket Mode persistant)", "secret": true, "required": false},
                {"name": "channel", "label": "Canal par défaut (ex. #general ou C123)", "required": false}
            ]
        },
        {
            "kind": "webhook", "label": "Webhook générique", "description": "POST JSON vers une URL (n8n, Make, Zapier, service maison…).",
            "fields": [{"name": "url", "label": "URL cible", "required": true}]
        },
        {
            "kind": "github", "label": "GitHub", "description": "Notifications, recherche de tickets et création d'issues via l'API GitHub.",
            "fields": [{"name": "token", "label": "Jeton personnel GitHub", "secret": true, "required": true}, {"name": "defaultRepo", "label": "Dépôt par défaut (owner/repo)", "required": false}]
        },
        {
            "kind": "notion", "label": "Notion", "description": "Recherche et création de pages dans Notion.",
            "fields": [{"name": "token", "label": "Jeton d'intégration Notion", "secret": true, "required": true}]
        },
        {
            "kind": "rss", "label": "Flux RSS / Atom", "description": "Lecture de flux et déclenchement d'automatisations sur les nouveaux éléments.",
            "fields": [{"name": "url", "label": "URL du flux", "required": true}]
        },
        {
            "kind": "calendar", "label": "Calendrier (Google / CalDAV / ICS)", "description": "Événements à venir, ajout et suppression : calendrier local, flux ICS, CalDAV bidirectionnel ou Google Calendar OAuth2.",
            "fields": [
                {"name": "icsUrl", "label": "URL ICS distante (lecture, optionnelle)", "required": false},
                {"name": "caldavUrl", "label": "URL CalDAV du calendrier (optionnelle, ex. https://nextcloud/.../personal/)", "required": false},
                {"name": "caldavUser", "label": "CalDAV : utilisateur", "required": false},
                {"name": "caldavPassword", "label": "CalDAV : mot de passe", "secret": true, "required": false},
                {"name": "authMode", "label": "Calendrier OAuth : mode (oauth2 = Google, microsoft = Microsoft 365)", "required": false},
                {"name": "oauthClientId", "label": "OAuth2 (Google/Microsoft) : client_id", "required": false},
                {"name": "oauthClientSecret", "label": "OAuth2 (Google/Microsoft) : client_secret", "secret": true, "required": false},
                {"name": "oauthRefreshToken", "label": "OAuth2 : refresh_token (via « Se connecter avec Google/Microsoft »)", "secret": true, "required": false},
                {"name": "calendarId", "label": "Google Calendar : calendarId (défaut primary)", "required": false}
            ]
        },
        {
            "kind": "email", "label": "E-mail (SMTP / IMAP)", "description": "Lecture des derniers messages IMAP et envoi d'e-mails via SMTP (nécessite python3).",
            "fields": [
                {"name": "address", "label": "Adresse e-mail", "required": true},
                {"name": "username", "label": "Identifiant IMAP/SMTP (défaut : adresse)", "required": false},
                {"name": "password", "label": "Mot de passe ou mot de passe d'application (mode password)", "secret": true, "required": false},
                {"name": "imapHost", "label": "Serveur IMAP", "required": true},
                {"name": "imapPort", "label": "Port IMAP (993)", "required": false},
                {"name": "smtpHost", "label": "Serveur SMTP", "required": true},
                {"name": "smtpPort", "label": "Port SMTP (465)", "required": false},
                {"name": "authMode", "label": "Mode d'authentification (password ou oauth2)", "required": false},
                {"name": "oauthClientId", "label": "OAuth2 (Google/Microsoft) : client_id", "required": false},
                {"name": "oauthClientSecret", "label": "OAuth2 (Google/Microsoft) : client_secret", "secret": true, "required": false},
                {"name": "oauthRefreshToken", "label": "OAuth2 : refresh_token (via le bouton de connexion)", "secret": true, "required": false},
                {"name": "oauthTokenEndpoint", "label": "OAuth2 : endpoint token (défaut Google)", "required": false}
            ]
        },
        {
            "kind": "whatsapp", "label": "WhatsApp Business (Cloud API)", "description": "Envoi et réception de messages via l'API Cloud de Meta (webhook : /v1/connectors/whatsapp/webhook).",
            "fields": [
                {"name": "token", "label": "Jeton d'accès Meta", "secret": true, "required": true},
                {"name": "phoneNumberId", "label": "Identifiant du numéro d'envoi", "required": true},
                {"name": "defaultTo", "label": "Destinataire par défaut (indicatif international)", "required": false},
                {"name": "verifyToken", "label": "Jeton de vérification du webhook (hub.verify_token)", "secret": true, "required": false},
                {"name": "appSecret", "label": "Secret de l'application Meta (signature X-Hub-Signature-256)", "secret": true, "required": false}
            ]
        },
        {
            "kind": "instagram", "label": "Instagram (Meta Graph API)", "description": "Profil, médias et publication d'images via l'API Instagram Graph (compte Business/Creator).",
            "fields": [
                {"name": "token", "label": "Jeton d'accès Meta", "secret": true, "required": true},
                {"name": "igUserId", "label": "Identifiant du compte Instagram Business", "required": true}
            ]
        },
        {
            "kind": "metaAds", "label": "Meta Ads (Facebook / Instagram Ads)", "description": "Performance publicitaire : insights (dépenses, impressions, clics, CTR, CPC) et campagnes via l'API Marketing de Meta.",
            "fields": [
                {"name": "token", "label": "Jeton d'accès Meta (avec accès aux ads)", "secret": true, "required": true},
                {"name": "adAccountId", "label": "Identifiant du compte publicitaire (act_… ou chiffres)", "required": true},
                {"name": "apiVersion", "label": "Version Graph API (défaut v20.0)", "required": false}
            ]
        },
        {
            "kind": "facebook", "label": "Facebook Page", "description": "Publier des messages sur une Page Facebook et lire ses statistiques via l'API Graph.",
            "fields": [
                {"name": "token", "label": "Jeton de Page Facebook", "secret": true, "required": true},
                {"name": "pageId", "label": "Identifiant de la Page", "required": true}
            ]
        },
        {
            "kind": "hubspot", "label": "HubSpot CRM", "description": "Rechercher des contacts, lister les transactions et créer des contacts via l'API CRM HubSpot.",
            "fields": [
                {"name": "token", "label": "Jeton d'application privée HubSpot (pat-…)", "secret": true, "required": true}
            ]
        },
        {
            "kind": "xero", "label": "Xero (comptabilité)", "description": "Factures et contacts Xero via l'API Accounting (OAuth2 avec refresh_token).",
            "fields": [
                {"name": "clientId", "label": "Xero OAuth2 : client_id", "required": true},
                {"name": "clientSecret", "label": "Xero OAuth2 : client_secret", "secret": true, "required": true},
                {"name": "refreshToken", "label": "Xero OAuth2 : refresh_token", "secret": true, "required": true},
                {"name": "tenantId", "label": "Xero : tenantId", "required": true},
                {"name": "tokenEndpoint", "label": "Endpoint token (défaut https://identity.xero.com/connect/token)", "required": false},
                {"name": "apiBase", "label": "Base API (défaut https://api.xero.com/api.xro/2.0)", "required": false}
            ]
        },
        {
            "kind": "customHttp", "label": "Connecteur HTTP personnalisé (API / OpenAPI simplifié)", "description": "Définissez vos propres outils HTTP vers une API tierce : URL de base, en-tête d'authentification et liste JSON d'outils (nom, méthode, chemin, paramètres). Idéal pour brancher un service sans connecteur natif.",
            "fields": [
                {"name": "baseUrl", "label": "URL de base de l'API (ex. https://api.exemple.com/v1)", "required": true},
                {"name": "authHeader", "label": "En-tête d'authentification (défaut Authorization)", "required": false},
                {"name": "authPrefix", "label": "Préfixe de la valeur du jeton (défaut « Bearer » ; vide pour X-API-Key)", "required": false},
                {"name": "token", "label": "Jeton / clé API (secret, optionnel)", "secret": true, "required": false},
                {"name": "toolsJson", "label": "Outils JSON : [{\"name\":\"lister\",\"description\":\"…\",\"method\":\"GET\",\"path\":\"/items\",\"params\":{\"q\":{\"in\":\"query\",\"description\":\"recherche\"}}}]", "required": false}
            ]
        },
        {
            "kind": "googleDrive", "label": "Google Drive", "description": "Lister, télécharger et envoyer des fichiers Google Drive via l'API Drive (OAuth2).",
            "fields": [
                {"name": "oauthClientId", "label": "OAuth2 Google : client_id", "required": true},
                {"name": "oauthClientSecret", "label": "OAuth2 Google : client_secret", "secret": true, "required": true},
                {"name": "oauthRefreshToken", "label": "OAuth2 Google : refresh_token", "secret": true, "required": true},
                {"name": "folderId", "label": "Dossier Drive par défaut (optionnel)", "required": false}
            ]
        },
        {
            "kind": "dropbox", "label": "Dropbox", "description": "Lister, télécharger et envoyer des fichiers Dropbox (jeton d'accès).",
            "fields": [
                {"name": "token", "label": "Jeton d'accès Dropbox", "secret": true, "required": true},
                {"name": "folder", "label": "Dossier par défaut (ex. /Wroom)", "required": false}
            ]
        },
        {
            "kind": "stripe", "label": "Stripe", "description": "Clients et paiements Stripe (lecture seule, clé API).",
            "fields": [{"name": "apiKey", "label": "Clé secrète Stripe (sk_…)", "secret": true, "required": true}]
        },
        {
            "kind": "paypal", "label": "PayPal", "description": "Transactions PayPal (API Reporting, OAuth2 client credentials).",
            "fields": [
                {"name": "clientId", "label": "PayPal : client_id", "required": true},
                {"name": "clientSecret", "label": "PayPal : client_secret", "secret": true, "required": true},
                {"name": "mode", "label": "Mode : live ou sandbox (défaut live)", "required": false}
            ]
        },
        {
            "kind": "poppy", "label": "Poppy (agents marchands)", "description": "Découverte du manifeste poppy.json et appels aux agents marchands compatibles Poppy.",
            "fields": [
                {"name": "baseUrl", "label": "URL de base du serveur Poppy", "required": true},
                {"name": "token", "label": "Jeton d'accès (optionnel)", "secret": true, "required": false}
            ]
        },
        {
            "kind": "vm", "label": "VM / Serveur distant (SSH)", "description": "Machine Linux persistante distante (VPS, Proxmox, cloud) pilotée en SSH : commandes, transfert de fichiers, état. Clé privée stockée dans le trousseau.",
            "fields": [
                {"name": "host", "label": "Hôte SSH", "required": true},
                {"name": "port", "label": "Port SSH (22)", "required": false},
                {"name": "user", "label": "Utilisateur SSH", "required": true},
                {"name": "remoteDir", "label": "Dossier distant de travail (ex. ~/wroom)", "required": false},
                {"name": "privateKey", "label": "Clé privée SSH (contenu PEM/OpenSSH, vide = clé/agent par défaut)", "secret": true, "required": false}
            ]
        }
    ])
}

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "telegram" => "Telegram",
        "discord" => "Discord",
        "slack" => "Slack",
        "webhook" => "Webhook",
        "github" => "GitHub",
        "notion" => "Notion",
        "rss" => "RSS / Atom",
        "calendar" => "Calendrier",
        "email" => "E-mail",
        "whatsapp" => "WhatsApp Business",
        "instagram" => "Instagram",
        "metaAds" => "Meta Ads",
        "facebook" => "Facebook Page",
        "hubspot" => "HubSpot CRM",
        "xero" => "Xero",
        "googleDrive" => "Google Drive",
        "dropbox" => "Dropbox",
        "stripe" => "Stripe",
        "paypal" => "PayPal",
        "poppy" => "Poppy",
        "customHttp" => "Connecteur HTTP personnalisé",
        "vm" => "VM / Serveur distant",
        _ => "Connecteur",
    }
}

#[cfg(test)]
fn test_secrets() -> &'static std::sync::Mutex<HashMap<String, String>> {
    static MAP: OnceLock<std::sync::Mutex<HashMap<String, String>>> = OnceLock::new();
    MAP.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

#[cfg(test)]
pub(crate) fn set_test_secret(connector_id: &str, field: &str, value: &str) {
    test_secrets()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(secret_id(connector_id, field), value.to_string());
}

pub(crate) fn secret_value_local(connector_id: &str, field: &str) -> Option<String> {
    if !crate::worker::is_worker_context() {
        return None;
    }
    #[cfg(test)]
    {
        if let Some(v) = test_secrets()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&secret_id(connector_id, field))
        {
            return Some(v.clone());
        }
    }
    let scope = format!("connector:{connector_id}");
    crate::secrets::get_secret_scoped(&secret_id(connector_id, field), &scope)
        .ok()
        .flatten()
}

fn vault_locked_error() -> String {
    "Coffre de connexions verrouillé : déverrouillez-le dans Connecteurs › Coffre.".into()
}

/// A connector tool that needs stored credentials refuses explicitly when the connections
/// vault is locked (instead of silently looking like a missing token).
fn ensure_connector_unlocked(connector_id: &str, kind: &str) -> Result<(), String> {
    if crate::secrets::vault_locked()
        && !secret_fields(kind).is_empty()
        && crate::secrets::has_secret_prefix(&format!("connector:{connector_id}:"))
    {
        return Err(vault_locked_error());
    }
    Ok(())
}

/// Adds `secretsSet` (probed through the isolated connector worker) and strips any accidental
/// secret field from the returned config. The main process never reads connector secrets.
async fn public_view(row: &Value) -> Result<Value, String> {
    let mut v = row.clone();
    let id = v
        .get("id")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let kind = v
        .get("kind")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if let Some(cfg) = v.get_mut("config").and_then(|c| c.as_object_mut()) {
        for f in secret_fields(&kind) {
            cfg.remove(*f);
        }
    }
    let ids: Vec<String> = secret_fields(&kind)
        .iter()
        .map(|f| secret_id(&id, f))
        .collect();
    let present = if ids.is_empty() {
        Vec::new()
    } else {
        crate::worker::secrets_present(&ids, &format!("connector:{id}")).await?
    };
    let set: Vec<Value> = secret_fields(&kind)
        .iter()
        .zip(present.iter())
        .filter(|(_, is_set)| **is_set)
        .map(|(f, _)| json!(f))
        .collect();
    v["secretsSet"] = json!(set);
    v["secretsLocked"] = json!(crate::secrets::vault_locked());
    Ok(v)
}

/// Returns whether a connector secret is configured (metadata only, never the value).
pub async fn secret_present(connector_id: &str, field: &str) -> Result<bool, String> {
    let ids = vec![secret_id(connector_id, field)];
    Ok(
        crate::worker::secrets_present(&ids, &format!("connector:{connector_id}"))
            .await?
            .into_iter()
            .next()
            .unwrap_or(false),
    )
}

pub async fn save_connector(store: &AgentStore, input: &Value) -> Result<Value, String> {
    let kind = input
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("webhook")
        .trim()
        .to_string();
    let known = kind_schema()
        .as_array()
        .map(|a| a.iter().any(|k| k["kind"] == kind.as_str()))
        .unwrap_or(false);
    if !known {
        return Err(format!("Type de connecteur inconnu : {kind}"));
    }
    let label = input
        .get("label")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| kind_label(&kind).to_string());
    let id_opt = input
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let enabled = input
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let mut config = input
        .get("config")
        .cloned()
        .unwrap_or_else(|| json!({}))
        .as_object()
        .cloned()
        .unwrap_or_default();
    let secrets_in = input.get("secrets").cloned().unwrap_or_else(|| json!({}));
    // Generate an id early when secrets are supplied for a new connector.
    let temp_id = id_opt
        .clone()
        .unwrap_or_else(|| format!("con_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]));
    for field in secret_fields(&kind) {
        let new_val = secrets_in
            .get(*field)
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| {
                config
                    .get(*field)
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            });
        if let Some(v) = new_val {
            if !v.is_empty() {
                crate::worker::secret_set(
                    &secret_id(&temp_id, field),
                    &v,
                    &format!("connector:{temp_id}"),
                )
                .await?;
            }
        }
        config.remove(*field);
    }
    if let Some(kdef) = kind_schema()
        .as_array()
        .and_then(|a| a.iter().find(|k| k["kind"] == kind.as_str()))
        .cloned()
    {
        if let Some(fields) = kdef["fields"].as_array() {
            for f in fields {
                if f["required"].as_bool() != Some(true) {
                    continue;
                }
                let name = f["name"].as_str().unwrap_or("");
                if f["secret"].as_bool() == Some(true) {
                    if !secret_present(&temp_id, name).await? {
                        return Err(format!(
                            "Champ requis manquant : {}",
                            f["label"].as_str().unwrap_or(name)
                        ));
                    }
                } else if config
                    .get(name)
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().is_empty())
                    .unwrap_or(true)
                {
                    return Err(format!(
                        "Champ requis manquant : {}",
                        f["label"].as_str().unwrap_or(name)
                    ));
                }
            }
        }
    }
    let (id, _) = persist_connector(
        store,
        id_opt.as_deref().or(Some(temp_id.as_str())),
        &kind,
        &label,
        &Value::Object(config),
        enabled,
    )?;
    let row = store
        .connector_get(&id)
        .ok_or("Connecteur introuvable après enregistrement")?;
    public_view(&row).await
}

fn persist_connector(
    store: &AgentStore,
    id: Option<&str>,
    kind: &str,
    label: &str,
    config: &Value,
    enabled: bool,
) -> Result<(String, bool), String> {
    let id = match id {
        Some(x) if !x.is_empty() => x.to_string(),
        _ => format!("con_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]),
    };
    let conn = store.conn()?;
    let now = crate::models::now_ms();
    conn.execute(
        "INSERT INTO connectors(id,kind,label,config,enabled,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)
         ON CONFLICT(id) DO UPDATE SET kind=excluded.kind,label=excluded.label,config=excluded.config,enabled=excluded.enabled,updated_at=excluded.updated_at",
        rusqlite::params![id, kind, label, serde_json::to_string(config).unwrap_or_else(|_| "{}".into()), if enabled { 1 } else { 0 }, now],
    )
    .map_err(|e| e.to_string())?;
    Ok((id, true))
}

pub async fn delete_connector(store: &AgentStore, id: &str) -> Result<(), String> {
    if let Some(row) = store.connector_get(id) {
        let kind = row.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        for f in secret_fields(kind) {
            let _ =
                crate::worker::secret_delete(&secret_id(id, f), &format!("connector:{id}")).await;
        }
    }
    store.connector_delete(id)
}

pub async fn list_public(store: &AgentStore) -> Result<Vec<Value>, String> {
    let rows = store.connectors_list(false).unwrap_or_default();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows.iter() {
        out.push(public_view(row).await?);
    }
    Ok(out)
}

fn client(timeout_s: u64) -> reqwest::Client {
    crate::egress::apply_proxy(
        reqwest::Client::builder()
            .timeout(Duration::from_secs(timeout_s))
            .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Wroom/0.5"),
    )
    .build()
    .unwrap_or_else(|_| reqwest::Client::new())
}

fn cfg_str(row: &Value, key: &str) -> String {
    row.pointer(&format!("/config/{key}"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn api_base(row: &Value, default: &str) -> String {
    let custom = cfg_str(row, "apiBase");
    if custom.is_empty() {
        default.to_string()
    } else {
        custom.trim_end_matches('/').to_string()
    }
}

fn cfg_bool(row: &Value, key: &str, default: bool) -> bool {
    row.pointer(&format!("/config/{key}"))
        .and_then(|v| v.as_bool())
        .unwrap_or(default)
}

fn choose<'a>(rows: &'a [Value], kind: &str, wanted: Option<&str>) -> Result<&'a Value, String> {
    let candidates: Vec<&Value> = rows
        .iter()
        .filter(|r| r.get("kind").and_then(|k| k.as_str()) == Some(kind))
        .collect();
    if let Some(w) = wanted.filter(|s| !s.trim().is_empty()) {
        if let Some(r) = candidates.iter().find(|r| {
            r.get("id").and_then(|v| v.as_str()) == Some(w)
                || r.get("label")
                    .and_then(|v| v.as_str())
                    .map(|l| l.eq_ignore_ascii_case(w))
                    .unwrap_or(false)
        }) {
            return Ok(r);
        }
        return Err(format!("Connecteur {kind} introuvable : {w}"));
    }
    candidates
        .into_iter()
        .next()
        .ok_or_else(|| format!("Aucun connecteur {kind} activé — configurez-le dans Connecteurs."))
}

// ---------------------------------------------------------------- feeds parser

pub fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    let unescaped = out
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ");
    unescaped.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cdata_clean(s: &str) -> String {
    let trimmed = s.trim();
    if let Some(inner) = trimmed
        .strip_prefix("<![CDATA[")
        .and_then(|x| x.strip_suffix("]]>"))
    {
        inner.trim().to_string()
    } else {
        strip_tags(trimmed)
    }
}

fn tag_value(block: &str, tags: &[&str]) -> String {
    let lower = block.to_lowercase();
    for tag in tags {
        let open = format!("<{}", tag);
        if let Some(start) = lower.find(&open) {
            let after = &block[start + open.len()..];
            let after = match after.find('>') {
                Some(i) if !after[..i].ends_with('/') => &after[i + 1..],
                _ => {
                    // self-closing or attributes only: try href attribute for atom links
                    if let Some(h) = after.find("href=\"") {
                        let rest = &after[h + 6..];
                        return rest.split('"').next().unwrap_or("").to_string();
                    }
                    continue;
                }
            };
            let close = format!("</{}>", tag.to_lowercase());
            if let Some(end) = after.to_lowercase().find(&close) {
                return cdata_clean(&after[..end]);
            }
        }
    }
    String::new()
}

pub fn parse_feed(xml: &str, limit: usize) -> Vec<Value> {
    let mut items = Vec::new();
    for tag in ["item", "entry"] {
        let mut rest = xml;
        loop {
            let lower = rest.to_lowercase();
            let Some(start) = lower.find(&format!("<{tag}")) else {
                break;
            };
            let after_open = &rest[start..];
            let Some(gt) = after_open.find('>') else {
                break;
            };
            let body = &after_open[gt + 1..];
            let lower_body = body.to_lowercase();
            let Some(end) = lower_body.find(&format!("</{tag}>")) else {
                break;
            };
            let block = &body[..end];
            let title = tag_value(block, &["title"]);
            let link = tag_value(block, &["link"]);
            let summary = tag_value(
                block,
                &["description", "summary", "content:encoded", "content"],
            );
            let pub_date = tag_value(block, &["pubdate", "published", "updated", "date"]);
            let guid = tag_value(block, &["guid", "id"]);
            if !title.is_empty() || !link.is_empty() {
                items.push(json!({
                    "title": title, "link": link, "summary": truncate_chars(&summary, 400), "pubDate": pub_date, "guid": guid
                }));
            }
            rest = &body[end + tag.len() + 3..];
            if items.len() >= limit {
                return items;
            }
        }
        if !items.is_empty() {
            break;
        }
    }
    items
}

// ---------------------------------------------------------------- ICS calendar

pub fn ics_parse_events(text: &str) -> Vec<Value> {
    let mut events = Vec::new();
    let mut in_event = false;
    let mut cur: Vec<(String, String)> = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim_end_matches('\r');
        let upper = line.to_uppercase();
        if upper == "BEGIN:VEVENT" {
            in_event = true;
            cur.clear();
            continue;
        }
        if upper == "END:VEVENT" {
            if in_event {
                let get = |key: &str| {
                    cur.iter()
                        .find(|(k, _)| k == key)
                        .map(|(_, v)| v.clone())
                        .unwrap_or_default()
                };
                let summary = get("SUMMARY");
                let start = get("DTSTART");
                if !summary.is_empty() || !start.is_empty() {
                    events.push(json!({
                        "summary": summary, "start": start, "end": get("DTEND"), "location": get("LOCATION"),
                        "description": truncate_chars(&get("DESCRIPTION"), 300), "uid": get("UID")
                    }));
                }
            }
            in_event = false;
            continue;
        }
        if in_event {
            if let Some((k, v)) = line.split_once(':') {
                // Handle DTSTART;TZID=...:value
                let key = k.split(';').next().unwrap_or(k).to_uppercase();
                cur.push((key, v.trim().to_string()));
            } else if line.starts_with(' ') {
                if let Some(last) = cur.last_mut() {
                    if !last.1.ends_with(' ') && !last.1.is_empty() {
                        last.1.push(' ');
                    }
                    last.1.push_str(line.trim());
                }
            }
        }
    }
    events
}

fn ics_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace(',', "\\,")
        .replace(';', "\\;")
}

fn ics_stamp(raw: &str) -> String {
    // Accept "2026-12-30T14:00" / "2026-12-30 14:00" / ISO with Z; output basic ICS UTC-ish local format.
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() && *c != 'T' && *c != 't')
        .collect();
    let cleaned = cleaned
        .trim_end_matches('Z')
        .trim_end_matches('z')
        .to_string();
    if cleaned.len() == 12 {
        format!("{}T{}00", &cleaned[0..8], &cleaned[8..12])
    } else if cleaned.len() >= 14 {
        format!("{}T{}", &cleaned[0..8], &cleaned[8..14])
    } else {
        cleaned
    }
}

fn ics_to_ms(raw: &str) -> Option<i64> {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() && *c != 'T' && *c != 't')
        .collect();
    let cleaned = cleaned
        .trim_end_matches('Z')
        .trim_end_matches('z')
        .to_string();
    if cleaned.len() >= 14 {
        let naive = chrono::NaiveDateTime::parse_from_str(&cleaned[..14], "%Y%m%d%H%M%S").ok()?;
        return Some(naive.and_utc().timestamp_millis());
    }
    if cleaned.len() >= 8 {
        let date = chrono::NaiveDate::parse_from_str(&cleaned[..8], "%Y%m%d").ok()?;
        return Some(date.and_hms_opt(0, 0, 0)?.and_utc().timestamp_millis());
    }
    None
}

fn calendar_file(data_dir: &Path, id: &str) -> std::path::PathBuf {
    let dir = data_dir.join("calendar");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{id}.ics"))
}

fn read_calendar(data_dir: &Path, row: &Value) -> String {
    let id = row.get("id").and_then(|v| v.as_str()).unwrap_or("calendar");
    let local = calendar_file(data_dir, id);
    std::fs::read_to_string(&local).unwrap_or_else(|_| {
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Wroom//FR\nEND:VCALENDAR\n".into()
    })
}

// ---------------------------------------------------------------- e-mail (Python stdlib)

const EMAIL_SCRIPT: &str = r#"
import sys, json, imaplib, smtplib, ssl, email, os, time, urllib.request, urllib.parse
from email.header import decode_header, make_header
from email.mime.text import MIMEText
from email.mime.multipart import MIMEMultipart
from email.mime.base import MIMEBase
from email import encoders
from email.utils import formatdate

req = json.load(sys.stdin)
cfg = req.get("config", {})
addr = cfg.get("address", "")
user = cfg.get("username") or addr
action = req.get("action")
mode = (cfg.get("authMode") or "password").lower()

def decode_h(v):
    if not v: return ""
    try: return str(make_header(decode_header(v)))
    except Exception: return str(v)

def get_auth():
    if mode == "oauth2":
        endpoint = cfg.get("oauthTokenEndpoint") or "https://oauth2.googleapis.com/token"
        data = urllib.parse.urlencode({
            "client_id": cfg.get("oauthClientId", ""),
            "client_secret": req.get("oauthClientSecret", ""),
            "refresh_token": req.get("oauthRefreshToken", ""),
            "grant_type": "refresh_token",
        }).encode()
        with urllib.request.urlopen(urllib.request.Request(endpoint, data=data), timeout=15) as r:
            tok = json.loads(r.read())["access_token"]
        return "oauth2", tok, None
    return "password", req.get("password", ""), None

def imap_login(host, port):
    m = imaplib.IMAP4_SSL(host, port, ssl_context=ssl.create_default_context(), timeout=20)
    kind, secret, _ = get_auth()
    if kind == "oauth2":
        token = secret
        m.authenticate("XOAUTH2", lambda x: ("user=" + user + "\x01auth=Bearer " + token + "\x01\x01").encode())
    else:
        m.login(user, secret)
    return m

def smtp_send(host, port, msg):
    kind, secret, _ = get_auth()
    ctx = ssl.create_default_context()
    if port == 465:
        s = smtplib.SMTP_SSL(host, port, context=ctx, timeout=20)
    else:
        s = smtplib.SMTP(host, port, timeout=20)
        s.ehlo(); s.starttls(context=ctx); s.ehlo()
    try:
        if kind == "oauth2":
            token = secret
            s.docmd("AUTH", "XOAUTH2 " + __import__("base64").b64encode(("user=" + user + "\x01auth=Bearer " + token + "\x01\x01").encode()).decode())
            try:
                code, resp = s.noop()
                if code != 250: raise smtplib.SMTPAuthenticationError(code, resp)
            except Exception: pass
        else:
            s.login(user, secret)
        s.send_message(msg)
    finally:
        try: s.quit()
        except Exception: pass

if action == "test":
    host = cfg.get("imapHost", ""); port = int(cfg.get("imapPort") or 993)
    M = imap_login(host, port); M.select("INBOX", readonly=True); M.logout()
    print(json.dumps({"ok": True, "message": "Connexion IMAP réussie"}))
elif action == "list":
    host = cfg.get("imapHost", ""); port = int(cfg.get("imapPort") or 993)
    limit = int(req.get("limit") or 10)
    unseen = bool(req.get("unseen")); query = (req.get("query") or "").strip()
    M = imap_login(host, port); M.select("INBOX", readonly=True)
    crit = "(UNSEEN)" if unseen else "ALL"
    if query:
        safe = query.replace("\\", "").replace('"', "")
        crit = '(TEXT "' + safe + '")'
    typ, data = M.search(None, crit)
    ids = data[0].split()[-limit:] if data and data[0] else []
    out = []
    for mid in reversed(ids):
        typ, msgdata = M.fetch(mid, "(BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE)])")
        if not msgdata: continue
        raw = msgdata[0][1] if isinstance(msgdata[0], tuple) else b""
        msg = email.message_from_bytes(raw)
        out.append({"id": mid.decode(), "from": decode_h(msg.get("From")), "subject": decode_h(msg.get("Subject")), "date": msg.get("Date","")})
    M.logout()
    print(json.dumps({"ok": True, "items": out}))
elif action == "read":
    host = cfg.get("imapHost", ""); port = int(cfg.get("imapPort") or 993)
    uid = req.get("id")
    M = imap_login(host, port); M.select("INBOX", readonly=True)
    typ, msgdata = M.fetch(str(uid), "(RFC822)")
    msg = email.message_from_bytes(msgdata[0][1])
    body = ""; atts = []
    save = bool(req.get("save_attachments"))
    base = req.get("attachments_dir") or ""
    if msg.is_multipart():
        for part in msg.walk():
            disp = part.get_content_disposition()
            filename = part.get_filename()
            if filename:
                fn = decode_h(filename)
                data = part.get_payload(decode=True) or b""
                item = {"filename": fn, "size": len(data)}
                if save and base and len(data) <= 10 * 1024 * 1024 and len(atts) < 20:
                    safe_name = os.path.basename(fn).replace("\\", "_").replace("/", "_")[:120] or "piece-jointe.bin"
                    os.makedirs(base, exist_ok=True)
                    path = os.path.join(base, safe_name)
                    with open(path, "wb") as f: f.write(data)
                    item["path"] = path
                atts.append(item)
            elif part.get_content_type() == "text/plain" and not body:
                body = (part.get_payload(decode=True) or b"").decode(part.get_content_charset() or "utf-8", "replace")
    else:
        body = (msg.get_payload(decode=True) or b"").decode(msg.get_content_charset() or "utf-8", "replace")
    M.logout()
    print(json.dumps({"ok": True, "from": decode_h(msg.get("From")), "subject": decode_h(msg.get("Subject")), "date": msg.get("Date",""), "body": body[:20000], "attachments": atts}))
elif action == "send":
    host = cfg.get("smtpHost", ""); port = int(cfg.get("smtpPort") or 465)
    attach = req.get("attach") or []
    if attach:
        msg = MIMEMultipart()
        msg.attach(MIMEText(req.get("body", ""), "plain", "utf-8"))
        import base64
        for a in attach[:10]:
            try:
                raw = base64.b64decode(a.get("content_b64", ""))
            except Exception:
                continue
            part = MIMEBase("application", "octet-stream")
            part.set_payload(raw); encoders.encode_base64(part)
            part.add_header("Content-Disposition", "attachment", filename=a.get("filename", "piece-jointe.bin"))
            msg.attach(part)
    else:
        msg = MIMEText(req.get("body", ""), "plain", "utf-8")
    msg["Subject"] = req.get("subject", "")
    msg["From"] = addr
    msg["To"] = req.get("to", "")
    msg["Date"] = formatdate(localtime=True)
    smtp_send(host, port, msg)
    print(json.dumps({"ok": True, "sent": True, "attachments": len(attach)}))
else:
    print(json.dumps({"ok": False, "error": "action inconnue"}))
"#;

async fn email_action(row: &Value, action: &str, extra: Value) -> Result<Value, String> {
    if !binary_available("python3") {
        return Err("python3 est requis pour le connecteur e-mail.".into());
    }
    let id = row.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let mut req = extra;
    req["action"] = json!(action);
    req["config"] = row.get("config").cloned().unwrap_or(json!({}));
    req["password"] = json!(secret_value_local(id, "password").unwrap_or_default());
    req["oauthClientSecret"] =
        json!(secret_value_local(id, "oauthClientSecret").unwrap_or_default());
    req["oauthRefreshToken"] =
        json!(secret_value_local(id, "oauthRefreshToken").unwrap_or_default());
    let mut cmd = tokio::process::Command::new("python3");
    cmd.args(["-c", EMAIL_SCRIPT])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Lancement de python3 impossible : {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        use tokio::io::AsyncWriteExt;
        let _ = stdin.write_all(req.to_string().as_bytes()).await;
    }
    let out = tokio::time::timeout(Duration::from_secs(45), child.wait_with_output())
        .await
        .map_err(|_| "Connecteur e-mail : délai dépassé.".to_string())?
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "Connecteur e-mail : {}",
            truncate_chars(&String::from_utf8_lossy(&out.stderr), 400)
        ));
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| {
        format!(
            "Réponse e-mail invalide : {}",
            truncate_chars(&String::from_utf8_lossy(&out.stdout), 200)
        )
    })?;
    if v.get("ok").and_then(|o| o.as_bool()) == Some(true) {
        Ok(v)
    } else {
        Err(v
            .get("error")
            .and_then(|e| e.as_str())
            .unwrap_or("Erreur e-mail inconnue")
            .to_string())
    }
}

/// Removes sensitive lines (OTP, password reset, magic login links) from an email body before giving it to the agent.
pub fn filter_sensitive_email_body(body: &str) -> (String, bool) {
    let sensitive = [
        "code de vérification",
        "code de confirmation",
        "code de sécurité",
        "code à usage unique",
        "one-time code",
        "one time code",
        "verification code",
        "security code",
        "mot de passe",
        "password reset",
        "reset your password",
        "réinitialiser votre mot de passe",
        "réinitialisation de mot de passe",
        "magic link",
        "lien magique",
        "lien de connexion",
        "login link",
        "sign-in link",
        "verify your email",
        "vérifiez votre adresse",
        "vérifiez votre e-mail",
        "otp",
    ];
    let mut kept = Vec::new();
    let mut filtered = false;
    for line in body.lines() {
        let l = line.to_lowercase();
        let hit = sensitive.iter().any(|needle| l.contains(needle))
            || ((l.contains("http://") || l.contains("https://") || l.contains("www."))
                && (l.contains("reset")
                    || l.contains("verify")
                    || l.contains("token=")
                    || l.contains("code=")
                    || l.contains("magic")
                    || l.contains("login")));
        if hit {
            filtered = true;
            continue;
        }
        kept.push(line);
    }
    if filtered {
        kept.push("");
        kept.push("[Contenu sensible filtré par Wroom : code OTP, mot de passe ou lien de connexion/réinitialisation retiré.]");
    }
    (kept.join("\n"), filtered)
}

// ---------------------------------------------------------------- tools

fn custom_tool_slug(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else if c == '-' || c == ' ' || c == '.' || c == '/' {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "outil".into()
    } else {
        out.chars().take(48).collect()
    }
}

fn custom_tools(row: &Value) -> Vec<Value> {
    let raw = cfg_str(row, "toolsJson");
    if raw.trim().is_empty() {
        return Vec::new();
    }
    serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(|t| {
            t.get("name")
                .and_then(|n| n.as_str())
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
        })
        .collect()
}

/// Converts a simplified OpenAPI 3 JSON document into (baseUrl, toolsJson, count) for the customHttp connector.
pub fn openapi_to_custom_tools(spec: &Value) -> Result<(String, String, usize), String> {
    let base = spec
        .pointer("/servers/0/url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim_end_matches('/')
        .to_string();
    let Some(paths) = spec.get("paths").and_then(|v| v.as_object()) else {
        return Err("Spécification OpenAPI sans objet « paths ».".into());
    };
    let path_level_params = |item: &Value| -> Vec<Value> {
        item.get("parameters")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
    };
    let mut tools: Vec<Value> = Vec::new();
    for (path, item) in paths {
        let Some(item_obj) = item.as_object() else {
            continue;
        };
        let shared_params = path_level_params(item);
        for method in ["get", "post", "put", "patch", "delete"] {
            let Some(op) = item_obj.get(method) else {
                continue;
            };
            let op_id = op
                .get("operationId")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("{}_{}", method, custom_tool_slug(path)));
            let desc = op
                .get("summary")
                .or_else(|| op.get("description"))
                .and_then(|v| v.as_str())
                .unwrap_or("Outil importé depuis OpenAPI")
                .to_string();
            let mut params = serde_json::Map::new();
            let mut add_param = |p: &Value| {
                let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let location = p.get("in").and_then(|v| v.as_str()).unwrap_or("query");
                if name.is_empty() || location == "header" || location == "cookie" {
                    return;
                }
                let ty = p
                    .pointer("/schema/type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("string");
                let mut def = serde_json::Map::new();
                def.insert(
                    "in".into(),
                    json!(if location == "path" { "path" } else { "query" }),
                );
                def.insert("type".into(), json!(ty));
                if let Some(d) = p.get("description").and_then(|v| v.as_str()) {
                    def.insert("description".into(), json!(d));
                }
                if p.get("required").and_then(|v| v.as_bool()) == Some(true) || location == "path" {
                    def.insert("required".into(), json!(true));
                }
                params.insert(name.to_string(), Value::Object(def));
            };
            for p in &shared_params {
                add_param(p);
            }
            if let Some(arr) = op.get("parameters").and_then(|v| v.as_array()) {
                for p in arr {
                    add_param(p);
                }
            }
            if let Some(props) = op
                .pointer("/requestBody/content/application~1json/schema/properties")
                .and_then(|v| v.as_object())
            {
                let required: Vec<String> = op
                    .pointer("/requestBody/content/application~1json/schema/required")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                for (name, schema) in props {
                    let ty = schema
                        .get("type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("string");
                    let mut def = serde_json::Map::new();
                    def.insert("in".into(), json!("body"));
                    def.insert(
                        "type".into(),
                        json!(if ty == "array" || ty == "object" {
                            ty
                        } else {
                            ty
                        }),
                    );
                    if let Some(d) = schema.get("description").and_then(|v| v.as_str()) {
                        def.insert("description".into(), json!(d));
                    }
                    if required.iter().any(|r| r == name) {
                        def.insert("required".into(), json!(true));
                    }
                    params.insert(name.clone(), Value::Object(def));
                }
            }
            tools.push(json!({
                "name": op_id,
                "description": desc,
                "method": method.to_uppercase(),
                "path": path,
                "params": Value::Object(params)
            }));
            if tools.len() >= 40 {
                break;
            }
        }
        if tools.len() >= 40 {
            break;
        }
    }
    if tools.is_empty() {
        return Err(
            "Aucune opération HTTP exploitable trouvée dans la spécification OpenAPI.".into(),
        );
    }
    let json = serde_json::to_string(&tools).map_err(|e| e.to_string())?;
    Ok((base, json, tools.len()))
}

fn custom_tool_defs(row: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for tool in custom_tools(row) {
        let raw_name = tool.get("name").and_then(|v| v.as_str()).unwrap_or("outil");
        let slug = custom_tool_slug(raw_name);
        let full = format!("custom_{slug}");
        let desc = tool
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("Outil HTTP personnalisé.");
        let method = tool
            .get("method")
            .and_then(|v| v.as_str())
            .unwrap_or("GET")
            .to_uppercase();
        let path = tool.get("path").and_then(|v| v.as_str()).unwrap_or("/");
        let mut properties = serde_json::Map::new();
        let mut required: Vec<String> = Vec::new();
        if let Some(params) = tool.get("params").and_then(|v| v.as_object()) {
            for (k, def) in params {
                if let Some(d) = def.as_object() {
                    let mut prop = serde_json::Map::new();
                    if let Some(t) = d.get("type") {
                        prop.insert("type".into(), t.clone());
                    } else if d.contains_key("in")
                        && d.get("in").and_then(|v| v.as_str()) == Some("body")
                    {
                        prop.insert("type".into(), json!("object"));
                    } else {
                        prop.insert("type".into(), json!("string"));
                    }
                    if let Some(desc) = d.get("description") {
                        prop.insert("description".into(), desc.clone());
                    }
                    if d.get("required").and_then(|v| v.as_bool()) == Some(true) {
                        required.push(k.clone());
                    }
                    properties.insert(k.clone(), Value::Object(prop));
                } else if let Some(s) = def.as_str() {
                    let (ty, is_req) = if let Some(rest) = s.strip_suffix('!') {
                        (rest, true)
                    } else {
                        (s, false)
                    };
                    let ty = if ty == "string" || ty.is_empty() {
                        "string"
                    } else {
                        ty
                    };
                    properties.insert(k.clone(), json!({"type": ty}));
                    if is_req {
                        required.push(k.clone());
                    }
                } else {
                    properties.insert(k.clone(), json!({"type": "string"}));
                }
            }
        }
        out.push(json!({
            "name": full,
            "description": format!("{desc} ({method} {path})"),
            "inputSchema": {"type": "object", "properties": Value::Object(properties), "required": required}
        }));
    }
    out
}

pub fn tool_defs(store: &AgentStore) -> Vec<Value> {
    let rows = store.connectors_list(true).unwrap_or_default();
    let has = |k: &str| {
        rows.iter()
            .any(|r| r.get("kind").and_then(|x| x.as_str()) == Some(k))
    };
    let mut defs = Vec::new();
    for row in rows
        .iter()
        .filter(|r| r.get("kind").and_then(|x| x.as_str()) == Some("customHttp"))
    {
        defs.extend(custom_tool_defs(row));
    }
    if has("telegram") {
        defs.push(json!({"name": "telegram_send_message", "description": "Envoyer un message Telegram (connecteur configuré).", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}, "chat_id": {"type": "string"}, "connector": {"type": "string"}}, "required": ["text"]}}));
    }
    if has("discord") {
        defs.push(json!({"name": "discord_send_message", "description": "Envoyer un message sur un webhook Discord.", "inputSchema": {"type": "object", "properties": {"content": {"type": "string"}, "connector": {"type": "string"}}, "required": ["content"]}}));
    }
    if has("slack") {
        defs.push(json!({"name": "slack_send_message", "description": "Envoyer un message sur un webhook Slack.", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}, "connector": {"type": "string"}}, "required": ["text"]}}));
    }
    if has("webhook") {
        defs.push(json!({"name": "webhook_post", "description": "Envoyer un JSON à un webhook sortant (n8n, Make, Zapier…).", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}, "payload": {"type": "object"}, "connector": {"type": "string"}}, "required": []}}));
    }
    if has("github") {
        defs.push(json!({"name": "github_notifications", "description": "Lister les notifications GitHub non lues.", "inputSchema": {"type": "object", "properties": {"all": {"type": "boolean"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "github_search_issues", "description": "Rechercher des issues/PR GitHub.", "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}, "connector": {"type": "string"}}, "required": ["query"]}}));
        defs.push(json!({"name": "github_create_issue", "description": "Créer une issue GitHub.", "inputSchema": {"type": "object", "properties": {"repo": {"type": "string"}, "title": {"type": "string"}, "body": {"type": "string"}, "connector": {"type": "string"}}, "required": ["title"]}}));
    }
    if has("notion") {
        defs.push(json!({"name": "notion_search", "description": "Rechercher dans Notion.", "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}, "connector": {"type": "string"}}, "required": ["query"]}}));
        defs.push(json!({"name": "notion_create_page", "description": "Créer une page Notion sous une page parente.", "inputSchema": {"type": "object", "properties": {"parent_id": {"type": "string"}, "title": {"type": "string"}, "content": {"type": "string"}, "connector": {"type": "string"}}, "required": ["parent_id", "title"]}}));
    }
    if has("rss") {
        defs.push(json!({"name": "rss_latest", "description": "Lire les derniers éléments d'un flux RSS/Atom.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "url": {"type": "string"}, "connector": {"type": "string"}}}}));
    }
    if has("calendar") {
        defs.push(json!({"name": "calendar_upcoming", "description": "Lister les événements à venir du calendrier.", "inputSchema": {"type": "object", "properties": {"days": {"type": "number"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "calendar_add_event", "description": "Ajouter un événement au calendrier (local, CalDAV ou Google Calendar).", "inputSchema": {"type": "object", "properties": {"title": {"type": "string"}, "start": {"type": "string", "description": "ISO ex. 2026-12-30T14:00"}, "end": {"type": "string"}, "notes": {"type": "string"}, "connector": {"type": "string"}}, "required": ["title", "start"]}}));
        defs.push(json!({"name": "calendar_delete_event", "description": "Supprimer un événement du calendrier par son UID/identifiant (local, CalDAV ou Google Calendar). Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"uid": {"type": "string"}, "connector": {"type": "string"}}, "required": ["uid"]}}));
    }
    if has("discord") {
        defs.push(json!({"name": "discord_read_messages", "description": "Lire les derniers messages d'un salon Discord (bot).", "inputSchema": {"type": "object", "properties": {"channel_id": {"type": "string"}, "limit": {"type": "number"}, "connector": {"type": "string"}}}}));
    }
    if has("slack") {
        defs.push(json!({"name": "slack_read_messages", "description": "Lire les derniers messages d'un canal Slack (bot).", "inputSchema": {"type": "object", "properties": {"channel": {"type": "string"}, "limit": {"type": "number"}, "connector": {"type": "string"}}}}));
    }
    if has("email") {
        defs.push(json!({"name": "gmail_list", "description": "Lister les e-mails Gmail via l'API Google (OAuth2 du connecteur e-mail).", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "query": {"type": "string"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "gmail_read", "description": "Lire un e-mail Gmail par son identifiant (API Google).", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "connector": {"type": "string"}}, "required": ["id"]}}));
        defs.push(json!({"name": "gmail_send", "description": "Envoyer un e-mail via l'API Gmail. Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"to": {"type": "string"}, "subject": {"type": "string"}, "body": {"type": "string"}, "connector": {"type": "string"}}, "required": ["to", "subject", "body"]}}));
        defs.push(json!({"name": "outlook_list", "description": "Lister les e-mails Outlook/Microsoft 365 via Microsoft Graph.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "outlook_read", "description": "Lire un e-mail Outlook via Microsoft Graph.", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "connector": {"type": "string"}}, "required": ["id"]}}));
        defs.push(json!({"name": "outlook_send", "description": "Envoyer un e-mail via Microsoft Graph. Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"to": {"type": "string"}, "subject": {"type": "string"}, "body": {"type": "string"}, "connector": {"type": "string"}}, "required": ["to", "subject", "body"]}}));
        defs.push(json!({"name": "gmail_labels", "description": "Lister les libellés Gmail.", "inputSchema": {"type": "object", "properties": {"connector": {"type": "string"}}}}));
        defs.push(json!({"name": "gmail_thread", "description": "Lire une conversation (thread) Gmail.", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "connector": {"type": "string"}}, "required": ["id"]}}));
        defs.push(json!({"name": "gmail_drafts", "description": "Lister les brouillons Gmail.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "gmail_draft_create", "description": "Créer un brouillon Gmail. Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"to": {"type": "string"}, "subject": {"type": "string"}, "body": {"type": "string"}, "connector": {"type": "string"}}, "required": ["to", "subject", "body"]}}));
        defs.push(json!({"name": "gmail_draft_send", "description": "Envoyer un brouillon Gmail. Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "connector": {"type": "string"}}, "required": ["id"]}}));
        defs.push(json!({"name": "outlook_folders", "description": "Lister les dossiers Outlook.", "inputSchema": {"type": "object", "properties": {"connector": {"type": "string"}}}}));
        defs.push(json!({"name": "outlook_thread", "description": "Lister les messages d'une conversation Outlook.", "inputSchema": {"type": "object", "properties": {"conversation_id": {"type": "string"}, "connector": {"type": "string"}}, "required": ["conversation_id"]}}));
        defs.push(json!({"name": "outlook_drafts", "description": "Lister les brouillons Outlook.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "outlook_draft_create", "description": "Créer un brouillon Outlook. Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"to": {"type": "string"}, "subject": {"type": "string"}, "body": {"type": "string"}, "connector": {"type": "string"}}, "required": ["to", "subject", "body"]}}));
        defs.push(json!({"name": "outlook_draft_send", "description": "Envoyer un brouillon Outlook. Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "connector": {"type": "string"}}, "required": ["id"]}}));
    }
    if has("googleDrive") {
        defs.push(json!({"name": "drive_list", "description": "Lister les fichiers Google Drive.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "query": {"type": "string"}, "folder_id": {"type": "string"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "drive_download", "description": "Télécharger un fichier Google Drive dans le workspace.", "inputSchema": {"type": "object", "properties": {"file_id": {"type": "string"}, "local_path": {"type": "string"}, "connector": {"type": "string"}}, "required": ["file_id"]}}));
        defs.push(json!({"name": "drive_upload", "description": "Envoyer un fichier du workspace vers Google Drive. Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"local_path": {"type": "string"}, "name": {"type": "string"}, "folder_id": {"type": "string"}, "connector": {"type": "string"}}, "required": ["local_path"]}}));
    }
    if has("dropbox") {
        defs.push(json!({"name": "dropbox_list", "description": "Lister les fichiers Dropbox.", "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "dropbox_download", "description": "Télécharger un fichier Dropbox dans le workspace.", "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}, "local_path": {"type": "string"}, "connector": {"type": "string"}}, "required": ["path"]}}));
        defs.push(json!({"name": "dropbox_upload", "description": "Envoyer un fichier du workspace vers Dropbox. Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"local_path": {"type": "string"}, "remote_path": {"type": "string"}, "connector": {"type": "string"}}, "required": ["local_path", "remote_path"]}}));
    }
    if has("stripe") {
        defs.push(json!({"name": "stripe_list_customers", "description": "Lister les clients Stripe.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "email": {"type": "string"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "stripe_list_payments", "description": "Lister les paiements/charges Stripe.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "connector": {"type": "string"}}}}));
    }
    if has("paypal") {
        defs.push(json!({"name": "paypal_transactions", "description": "Lister les transactions PayPal des 30 derniers jours (ou dates fournies).", "inputSchema": {"type": "object", "properties": {"start_date": {"type": "string"}, "end_date": {"type": "string"}, "connector": {"type": "string"}}}}));
    }
    if has("poppy") {
        defs.push(json!({"name": "poppy_manifest", "description": "Découvrir le manifeste poppy.json d'un serveur d'agents marchands compatible Poppy.", "inputSchema": {"type": "object", "properties": {"connector": {"type": "string"}}}}));
        defs.push(json!({"name": "poppy_call", "description": "Appeler un agent/tool Poppy via son endpoint JSON (manifeste).", "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}, "payload": {"type": "object"}, "connector": {"type": "string"}}, "required": ["path"]}}));
    }
    if has("email") {
        defs.push(json!({"name": "email_list", "description": "Lister les derniers e-mails (IMAP), avec recherche texte optionnelle.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "unseen": {"type": "boolean"}, "query": {"type": "string"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "email_read", "description": "Lire le contenu d'un e-mail par son identifiant IMAP et enregistrer ses pièces jointes dans le workspace si demandé.", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}, "save_attachments": {"type": "boolean"}, "connector": {"type": "string"}}, "required": ["id"]}}));
        defs.push(json!({"name": "email_send", "description": "Envoyer un e-mail (SMTP) avec pièces jointes optionnelles du workspace. Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"to": {"type": "string"}, "subject": {"type": "string"}, "body": {"type": "string"}, "attachments": {"type": "array", "items": {"type": "string"}, "description": "Chemins de fichiers dans le workspace"}, "connector": {"type": "string"}}, "required": ["to", "subject", "body"]}}));
    }
    if has("whatsapp") {
        defs.push(json!({"name": "whatsapp_send_message", "description": "Envoyer un message WhatsApp via Meta Cloud API.", "inputSchema": {"type": "object", "properties": {"to": {"type": "string"}, "text": {"type": "string"}, "connector": {"type": "string"}}, "required": ["text"]}}));
    }
    if has("metaAds") {
        defs.push(json!({"name": "meta_ads_insights", "description": "Lire les performances publicitaires Meta Ads (dépenses, impressions, clics, CTR, CPC, CPM, actions).", "inputSchema": {"type": "object", "properties": {"date_preset": {"type": "string", "description": "today, yesterday, last_7d, last_30d, this_month…"}, "level": {"type": "string", "description": "account, campaign, adset ou ad"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "meta_ads_campaigns", "description": "Lister les campagnes publicitaires Meta Ads avec leur statut et budget.", "inputSchema": {"type": "object", "properties": {"connector": {"type": "string"}}}}));
    }
    if has("facebook") {
        defs.push(json!({"name": "facebook_page_info", "description": "Lire les informations de la Page Facebook (nom, abonnés, catégorie).", "inputSchema": {"type": "object", "properties": {"connector": {"type": "string"}}}}));
        defs.push(json!({"name": "facebook_page_post", "description": "Publier un message sur la Page Facebook. Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"message": {"type": "string"}, "connector": {"type": "string"}}, "required": ["message"]}}));
    }
    if has("hubspot") {
        defs.push(json!({"name": "hubspot_contacts_search", "description": "Rechercher ou lister les contacts HubSpot CRM.", "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}, "limit": {"type": "number"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "hubspot_deals_list", "description": "Lister les transactions (deals) HubSpot CRM.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "hubspot_create_contact", "description": "Créer un contact HubSpot CRM. Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"email": {"type": "string"}, "firstname": {"type": "string"}, "lastname": {"type": "string"}, "phone": {"type": "string"}, "company": {"type": "string"}, "connector": {"type": "string"}}, "required": ["email"]}}));
    }
    if has("xero") {
        defs.push(json!({"name": "xero_invoices_list", "description": "Lister les factures Xero (numéro, contact, total, reste dû, statut, échéance).", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "xero_contacts_list", "description": "Lister les contacts Xero.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "connector": {"type": "string"}}}}));
    }
    if has("vm") {
        defs.push(json!({"name": "vm_status", "description": "État de la VM/serveur distant (OS, uptime, disque, CPU/RAM).", "inputSchema": {"type": "object", "properties": {"connector": {"type": "string"}}}}));
        defs.push(json!({"name": "vm_exec", "description": "Exécuter une commande shell sur la VM/serveur distant en SSH. Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"command": {"type": "string"}, "timeout_s": {"type": "number"}, "connector": {"type": "string"}}, "required": ["command"]}}));
        defs.push(json!({"name": "vm_upload", "description": "Envoyer un fichier du workspace vers la VM/serveur distant (max 20 Mo). Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"local_path": {"type": "string"}, "remote_path": {"type": "string"}, "connector": {"type": "string"}}, "required": ["local_path", "remote_path"]}}));
        defs.push(json!({"name": "vm_download", "description": "Récupérer un fichier de la VM/serveur distant dans le workspace (max 20 Mo).", "inputSchema": {"type": "object", "properties": {"remote_path": {"type": "string"}, "local_path": {"type": "string"}, "connector": {"type": "string"}}, "required": ["remote_path", "local_path"]}}));
    }
    if has("instagram") {
        defs.push(json!({"name": "instagram_profile", "description": "Lire le profil Instagram (nom, abonnés, nombre de médias).", "inputSchema": {"type": "object", "properties": {"connector": {"type": "string"}}}}));
        defs.push(json!({"name": "instagram_list_media", "description": "Lister les derniers médias Instagram.", "inputSchema": {"type": "object", "properties": {"limit": {"type": "number"}, "connector": {"type": "string"}}}}));
        defs.push(json!({"name": "instagram_publish_image", "description": "Publier une image sur Instagram (URL publique requise). Action sensible soumise à approbation.", "inputSchema": {"type": "object", "properties": {"image_url": {"type": "string"}, "caption": {"type": "string"}, "connector": {"type": "string"}}, "required": ["image_url"]}}));
    }
    defs
}

pub fn is_connector_tool(name: &str) -> bool {
    if name.starts_with("custom_") {
        return true;
    }
    matches!(
        name,
        "telegram_send_message"
            | "discord_send_message"
            | "slack_send_message"
            | "discord_read_messages"
            | "slack_read_messages"
            | "webhook_post"
            | "github_notifications"
            | "github_search_issues"
            | "github_create_issue"
            | "notion_search"
            | "notion_create_page"
            | "rss_latest"
            | "calendar_upcoming"
            | "calendar_add_event"
            | "calendar_delete_event"
            | "meta_ads_insights"
            | "meta_ads_campaigns"
            | "facebook_page_info"
            | "facebook_page_post"
            | "hubspot_contacts_search"
            | "hubspot_deals_list"
            | "hubspot_create_contact"
            | "xero_invoices_list"
            | "xero_contacts_list"
            | "vm_status"
            | "vm_exec"
            | "vm_upload"
            | "vm_download"
            | "email_list"
            | "email_read"
            | "email_send"
            | "gmail_list"
            | "gmail_read"
            | "gmail_send"
            | "outlook_list"
            | "outlook_read"
            | "outlook_send"
            | "gmail_labels"
            | "gmail_thread"
            | "gmail_drafts"
            | "gmail_draft_create"
            | "gmail_draft_send"
            | "outlook_folders"
            | "outlook_thread"
            | "outlook_drafts"
            | "outlook_draft_create"
            | "outlook_draft_send"
            | "drive_list"
            | "drive_download"
            | "drive_upload"
            | "dropbox_list"
            | "dropbox_download"
            | "dropbox_upload"
            | "stripe_list_customers"
            | "stripe_list_payments"
            | "paypal_transactions"
            | "poppy_manifest"
            | "poppy_call"
            | "whatsapp_send_message"
            | "instagram_profile"
            | "instagram_list_media"
            | "instagram_publish_image"
    )
}

pub fn urlencoding_public(s: &str) -> String {
    urlencoding_simple(s)
}

fn urlencoding_simple(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn to_rfc3339_local(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return dt.to_rfc3339();
    }
    for fmt in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(trimmed, fmt) {
            if let Some(local) = naive.and_local_timezone(chrono::Local).single() {
                return local.to_rfc3339();
            }
        }
    }
    if trimmed.len() == 10 {
        if let Ok(date) = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
            if let Some(dt) = date
                .and_hms_opt(9, 0, 0)
                .and_then(|n| n.and_local_timezone(chrono::Local).single())
            {
                return dt.to_rfc3339();
            }
        }
    }
    format!("{trimmed}Z")
}

fn google_tokens() -> &'static tokio::sync::Mutex<HashMap<String, (String, i64)>> {
    static CACHE: OnceLock<tokio::sync::Mutex<HashMap<String, (String, i64)>>> = OnceLock::new();
    CACHE.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()))
}

/// Returns a Google OAuth access token from the stored refresh token (cached ~50 min).
async fn google_access_token(row: &Value) -> Option<String> {
    let id = row
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if let Some((tok, exp)) = google_tokens().lock().await.get(&id).cloned() {
        if exp > crate::models::now_ms() {
            return Some(tok);
        }
    }
    let refresh = secret_value_local(&id, "oauthRefreshToken").filter(|s| !s.is_empty())?;
    let client_id = cfg_str(row, "oauthClientId");
    let client_secret = secret_value_local(&id, "oauthClientSecret").unwrap_or_default();
    if client_id.is_empty() {
        return None;
    }
    let endpoint = {
        let c = cfg_str(row, "oauthTokenEndpoint");
        if c.is_empty() {
            "https://oauth2.googleapis.com/token".to_string()
        } else {
            c
        }
    };
    let client =
        crate::egress::apply_proxy(reqwest::Client::builder().timeout(Duration::from_secs(20)))
            .build()
            .ok()?;
    let resp = client
        .post(&endpoint)
        .form(&[
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.as_str()),
            ("refresh_token", refresh.as_str()),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
    let token = v.get("access_token")?.as_str()?.to_string();
    let expires = v
        .get("expires_in")
        .and_then(|e| e.as_i64())
        .unwrap_or(3600)
        .clamp(60, 7200);
    google_tokens().lock().await.insert(
        id,
        (
            token.clone(),
            crate::models::now_ms() + (expires - 120) * 1000,
        ),
    );
    Some(token)
}

const CALDAV_REPORT_BODY: &str = r#"<?xml version="1.0" encoding="utf-8" ?><C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><C:calendar-data/></D:prop><C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"><C:time-range start="__START__" end="__END__"/></C:comp-filter></C:comp-filter></C:filter></C:calendar-query>"#;

pub fn ics_remove_event(ics: &str, uid: &str) -> (String, bool) {
    let mut out = String::new();
    let mut in_event = false;
    let mut block = String::new();
    let mut removed = false;
    for raw in ics.lines() {
        let line = raw.trim_end_matches('\r');
        let upper = line.to_uppercase();
        if upper == "BEGIN:VEVENT" {
            in_event = true;
            block.clear();
            block.push_str(line);
            block.push_str("\r\n");
            continue;
        }
        if in_event {
            block.push_str(line);
            block.push_str("\r\n");
            if upper == "END:VEVENT" {
                in_event = false;
                let target = format!("UID:{uid}");
                if uid.is_empty() || block.lines().any(|l| l.trim() == target) {
                    removed = true;
                } else {
                    out.push_str(&block);
                }
                block.clear();
            }
            continue;
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    if !block.is_empty() {
        out.push_str(&block);
    }
    (out, removed)
}

fn ssh_key_file(data_dir: &Path, row: &Value) -> Result<Option<std::path::PathBuf>, String> {
    let id = row.get("id").and_then(|v| v.as_str()).unwrap_or("vm");
    let Some(key) = secret_value_local(id, "privateKey").filter(|s| !s.trim().is_empty()) else {
        return Ok(None);
    };
    let dir = data_dir.join("keys");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let path = dir.join(format!("vm-{id}.key"));
    std::fs::write(&path, key).map_err(|e| format!("Clé SSH : {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(Some(path))
}

async fn run_ssh(
    data_dir: &Path,
    row: &Value,
    remote_cmd: &str,
    stdin: Option<Vec<u8>>,
    timeout_s: u64,
) -> Result<String, String> {
    let host = cfg_str(row, "host");
    let user = cfg_str(row, "user");
    if host.is_empty() || user.is_empty() {
        return Err("Hôte et utilisateur SSH requis.".into());
    }
    let port = cfg_str(row, "port");
    let port = if port.is_empty() {
        "22".to_string()
    } else {
        port
    };
    let key = ssh_key_file(data_dir, row)?;
    let mut cmd = tokio::process::Command::new("ssh");
    cmd.args([
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-o",
        "ConnectTimeout=15",
        "-p",
        port.as_str(),
    ]);
    if let Some(k) = &key {
        cmd.arg("-i").arg(k);
    }
    cmd.arg(format!("{user}@{host}")).arg(remote_cmd);
    cmd.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| format!("ssh : {e}"))?;
    if let Some(bytes) = stdin {
        if let Some(mut si) = child.stdin.take() {
            use tokio::io::AsyncWriteExt;
            let _ = si.write_all(&bytes).await;
        }
    }
    let out = tokio::time::timeout(
        Duration::from_secs(timeout_s.clamp(5, 300)),
        child.wait_with_output(),
    )
    .await
    .map_err(|_| "VM SSH : délai dépassé.".to_string())?
    .map_err(|e| format!("ssh : {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "VM SSH ({}) : {}",
            out.status.code().unwrap_or(-1),
            truncate_chars(&String::from_utf8_lossy(&out.stderr), 400)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn ms_graph_naive(raw: &str) -> String {
    let rfc = to_rfc3339_local(raw);
    chrono::DateTime::parse_from_rfc3339(&rfc)
        .map(|d| {
            d.with_timezone(&chrono::Utc)
                .format("%Y-%m-%dT%H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|_| raw.trim().trim_end_matches('Z').to_string())
}

async fn xero_access_token(row: &Value) -> Option<String> {
    let id = row
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let key = format!("xero:{id}");
    if let Some((tok, exp)) = google_tokens().lock().await.get(&key).cloned() {
        if exp > crate::models::now_ms() {
            return Some(tok);
        }
    }
    let client_id = cfg_str(row, "clientId");
    let client_secret = secret_value_local(&id, "clientSecret")?;
    let refresh = secret_value_local(&id, "refreshToken")?;
    if client_id.is_empty() || refresh.is_empty() {
        return None;
    }
    let mut endpoint = cfg_str(row, "tokenEndpoint");
    if endpoint.is_empty() {
        endpoint = "https://identity.xero.com/connect/token".to_string();
    }
    let client =
        crate::egress::apply_proxy(reqwest::Client::builder().timeout(Duration::from_secs(20)))
            .build()
            .ok()?;
    let resp = client
        .post(&endpoint)
        .basic_auth(&client_id, Some(&client_secret))
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
        ])
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
    let token = v.get("access_token")?.as_str()?.to_string();
    if let Some(rotated) = v
        .get("refresh_token")
        .and_then(|r| r.as_str())
        .filter(|s| !s.is_empty())
    {
        let _ = crate::secrets::set_secret_scoped(
            &format!("connector:{id}:refreshToken"),
            rotated,
            &format!("connector:{id}"),
        );
    }
    let expires = v
        .get("expires_in")
        .and_then(|e| e.as_i64())
        .unwrap_or(1800)
        .clamp(60, 3600);
    google_tokens().lock().await.insert(
        key,
        (
            token.clone(),
            crate::models::now_ms() + (expires - 60) * 1000,
        ),
    );
    Some(token)
}

fn facebook_base(row: &Value) -> String {
    let v = cfg_str(row, "apiVersion");
    if v.is_empty() {
        "v20.0".to_string()
    } else {
        v
    }
}

fn graph_base(row: &Value) -> String {
    let custom = cfg_str(row, "apiBase");
    if custom.is_empty() {
        "https://graph.facebook.com".to_string()
    } else {
        custom.trim_end_matches('/').to_string()
    }
}

fn custom_auth_header(row: &Value) -> Option<(String, String)> {
    let id = row.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let token = secret_value_local(id, "token").filter(|s| !s.is_empty())?;
    let header = {
        let h = cfg_str(row, "authHeader");
        if h.is_empty() {
            "Authorization".to_string()
        } else {
            h
        }
    };
    let prefix = match row.pointer("/config/authPrefix").and_then(|v| v.as_str()) {
        Some(p) => p.to_string(),
        None => {
            if header.eq_ignore_ascii_case("authorization") {
                "Bearer ".to_string()
            } else {
                String::new()
            }
        }
    };
    Some((header, format!("{prefix}{token}")))
}

fn custom_tool_execute_prepare(
    row: &Value,
    tool: &Value,
    args: &Value,
) -> Result<(String, String, Vec<(String, String)>, Value), String> {
    let base = cfg_str(row, "baseUrl").trim_end_matches('/').to_string();
    if base.is_empty() {
        return Err("URL de base manquante pour le connecteur HTTP personnalisé.".into());
    }
    let method = tool
        .get("method")
        .and_then(|v| v.as_str())
        .unwrap_or("GET")
        .trim()
        .to_uppercase();
    if !matches!(method.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE") {
        return Err(format!("Méthode HTTP non autorisée : {method}"));
    }
    let mut path = tool
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("/")
        .to_string();
    let params_def = tool.get("params").and_then(|v| v.as_object());
    let mut query: Vec<(String, String)> = Vec::new();
    let mut body = serde_json::Map::new();
    if let Some(obj) = args.as_object() {
        for (k, v) in obj {
            if k == "connector" {
                continue;
            }
            let def = params_def.and_then(|p| p.get(k));
            let location = def
                .and_then(|d| {
                    if let Some(s) = d.as_str() {
                        Some(s.trim_end_matches('!').to_string())
                    } else {
                        d.get("in").and_then(|x| x.as_str()).map(|s| s.to_string())
                    }
                })
                .filter(|s| matches!(s.as_str(), "query" | "body" | "path"))
                .unwrap_or_else(|| {
                    if method == "GET" || method == "DELETE" {
                        "query".into()
                    } else {
                        "body".into()
                    }
                });
            let val_str = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            match location.as_str() {
                "path" => {
                    path = path
                        .replace(&format!("{{{{{k}}}}}"), &urlencoding_simple(&val_str))
                        .replace(&format!("{{{k}}}"), &urlencoding_simple(&val_str));
                }
                "query" => {
                    if !val_str.is_empty() {
                        query.push((k.clone(), val_str));
                    }
                }
                _ => {
                    body.insert(k.clone(), v.clone());
                }
            }
        }
    }
    if path.contains("{{") {
        return Err("Paramètre de chemin manquant dans l'outil HTTP personnalisé.".into());
    }
    let url = format!(
        "{base}{}",
        if path.starts_with('/') {
            path
        } else {
            format!("/{path}")
        }
    );
    query.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((method, url, query, Value::Object(body)))
}

fn meta_ad_account(row: &Value) -> String {
    let raw = cfg_str(row, "adAccountId");
    let raw = raw.trim();
    if raw.starts_with("act_") {
        raw.to_string()
    } else {
        format!("act_{raw}")
    }
}

fn safe_upload_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(100)
        .collect();
    if cleaned.trim().is_empty() || cleaned.starts_with('.') {
        "fichier".to_string()
    } else {
        cleaned
    }
}

async fn save_workspace_file(
    data_dir: &Path,
    sub: &str,
    name: &str,
    bytes: &[u8],
) -> Result<String, String> {
    let ws = crate::sandbox::workspace_dir(data_dir);
    let dir = ws.join(sub);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Dossier téléchargement : {e}"))?;
    let path = dir.join(safe_upload_name(name));
    std::fs::write(&path, bytes).map_err(|e| format!("Écriture fichier : {e}"))?;
    let rel = path
        .strip_prefix(&ws)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| path.to_string_lossy().to_string());
    Ok(rel)
}

fn json_text(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| v.to_string())
}

async fn response_json(resp: reqwest::Response, label: &str) -> Result<Value, String> {
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "{label} HTTP {} : {}",
            status.as_u16(),
            truncate_chars(&text, 250)
        ));
    }
    serde_json::from_str(&text).map_err(|_| {
        format!(
            "{label} : réponse invalide ({})",
            truncate_chars(&text, 200)
        )
    })
}

fn gmail_extract_body(payload: &Value) -> String {
    if let Some(data) = payload.pointer("/body/data").and_then(|v| v.as_str()) {
        let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        if let Ok(bytes) = engine.decode(data.trim_end_matches('=')) {
            return String::from_utf8_lossy(&bytes).to_string();
        }
    }
    if let Some(parts) = payload.get("parts").and_then(|v| v.as_array()) {
        for part in parts {
            let mime = part.get("mimeType").and_then(|v| v.as_str()).unwrap_or("");
            if mime == "text/plain" || mime == "text/html" {
                let body = gmail_extract_body(part);
                if !body.trim().is_empty() {
                    return body;
                }
            }
        }
        for part in parts {
            let body = gmail_extract_body(part);
            if !body.trim().is_empty() {
                return body;
            }
        }
    }
    String::new()
}

fn gmail_header(payload: &Value, name: &str) -> String {
    payload
        .get("headers")
        .and_then(|v| v.as_array())
        .and_then(|a| {
            a.iter().find(|h| {
                h["name"]
                    .as_str()
                    .map(|n| n.eq_ignore_ascii_case(name))
                    .unwrap_or(false)
            })
        })
        .and_then(|h| h["value"].as_str())
        .unwrap_or("")
        .to_string()
}

pub(crate) async fn call_tool_local(
    store: &AgentStore,
    data_dir: &Path,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    if !crate::worker::is_worker_context() {
        return Err("Exécution des connecteurs réservée au worker isolé.".into());
    }
    let rows = store.connectors_list(true)?;
    if crate::secrets::vault_locked()
        && rows.iter().any(|r| {
            let kind = r["kind"].as_str().unwrap_or("");
            let id = r["id"].as_str().unwrap_or("");
            !secret_fields(kind).is_empty()
                && crate::secrets::has_secret_prefix(&format!("connector:{id}:"))
        })
    {
        return Err(vault_locked_error());
    }
    let wanted = args.get("connector").and_then(|v| v.as_str());
    let allow_private = crate::net_guard::allow_private(store);
    let http = crate::net_guard::client(25, allow_private);
    if name.starts_with("custom_") {
        let mut found: Option<(Value, Value)> = None;
        for row in rows
            .iter()
            .filter(|r| r.get("kind").and_then(|k| k.as_str()) == Some("customHttp"))
        {
            for tool in custom_tools(row) {
                let raw = tool.get("name").and_then(|v| v.as_str()).unwrap_or("");
                if format!("custom_{}", custom_tool_slug(raw)) == name {
                    found = Some((row.clone(), tool));
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        let Some((row, tool)) = found else {
            return Err(format!("Outil HTTP personnalisé introuvable : {name}"));
        };
        let id = row.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let _ = id;
        let (method, url, query, body) = custom_tool_execute_prepare(&row, &tool, args)?;
        let safe = crate::net_guard::check_url(&url, allow_private).await?;
        let m = reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
        let mut req = http.request(m.clone(), safe);
        if !query.is_empty() {
            req = req.query(&query);
        }
        if !body.as_object().map(|o| o.is_empty()).unwrap_or(true)
            && m != reqwest::Method::GET
            && m != reqwest::Method::DELETE
        {
            req = req.json(&body);
        }
        if let Some((header, value)) = custom_auth_header(&row) {
            let hname = reqwest::header::HeaderName::from_bytes(header.as_bytes())
                .map_err(|_| format!("En-tête d'authentification invalide : {header}"))?;
            req = req.header(hname, value);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("HTTP personnalisé : {e}"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!(
                "HTTP personnalisé {} : {}",
                status.as_u16(),
                truncate_chars(&text, 300)
            ));
        }
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            return Ok(json!({"status": status.as_u16(), "data": v}));
        }
        return Ok(json!({"status": status.as_u16(), "data": truncate_chars(&text, 20000)}));
    }
    match name {
        "telegram_send_message" => {
            let row = choose(&rows, "telegram", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton Telegram manquant.")?;
            let chat = args
                .get("chat_id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| {
                    cfg_str(row, "chatIds")
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .find(|s| !s.is_empty())
                })
                .ok_or("Destinataire Telegram manquant (chat_id ou chatIds configuré).")?;
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let resp = http
                .post(format!("https://api.telegram.org/bot{token}/sendMessage"))
                .json(&json!({"chat_id": chat, "text": text}))
                .send()
                .await
                .map_err(|e| format!("Telegram : {e}"))?;
            let status = resp.status();
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() || body.get("ok").and_then(|o| o.as_bool()) != Some(true) {
                return Err(format!(
                    "Telegram a refusé le message : {}",
                    truncate_chars(&body.to_string(), 200)
                ));
            }
            Ok(json!({"sent": true, "chatId": chat}))
        }
        "discord_send_message" => {
            let row = choose(&rows, "discord", wanted)?;
            let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
            let webhook = cfg_str(row, "webhookUrl");
            if !webhook.is_empty() {
                let url = crate::net_guard::check_url(&webhook, allow_private)
                    .await?
                    .to_string();
                let resp = http
                    .post(&url)
                    .json(&json!({"content": content}))
                    .send()
                    .await
                    .map_err(|e| format!("Discord : {e}"))?;
                if !resp.status().is_success() {
                    return Err(format!(
                        "Discord a refusé le message (HTTP {}).",
                        resp.status().as_u16()
                    ));
                }
                return Ok(json!({"sent": true}));
            }
            let id = row["id"].as_str().unwrap_or("");
            let token =
                secret_value_local(id, "botToken").ok_or("Jeton de bot Discord manquant.")?;
            let channel = args
                .get("channel_id")
                .and_then(|v| v.as_str())
                .map(String::from)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| cfg_str(row, "channelId"));
            if channel.is_empty() {
                return Err("Salon Discord (channelId) manquant.".into());
            }
            let resp = http
                .post(format!(
                    "{}/channels/{channel}/messages",
                    api_base(row, "https://discord.com/api/v10")
                ))
                .header("Authorization", format!("Bot {token}"))
                .json(&json!({"content": content}))
                .send()
                .await
                .map_err(|e| format!("Discord : {e}"))?;
            if !resp.status().is_success() {
                return Err(format!(
                    "Discord a refusé le message (HTTP {}).",
                    resp.status().as_u16()
                ));
            }
            Ok(json!({"sent": true}))
        }
        "discord_read_messages" => {
            let row = choose(&rows, "discord", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token =
                secret_value_local(id, "botToken").ok_or("Jeton de bot Discord manquant.")?;
            let channel = args
                .get("channel_id")
                .and_then(|v| v.as_str())
                .map(String::from)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| cfg_str(row, "channelId"));
            if channel.is_empty() {
                return Err("Salon Discord (channelId) manquant.".into());
            }
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(20)
                .clamp(1, 100);
            let resp = http
                .get(format!(
                    "{}/channels/{channel}/messages",
                    api_base(row, "https://discord.com/api/v10")
                ))
                .query(&[("limit", limit.to_string())])
                .header("Authorization", format!("Bot {token}"))
                .send()
                .await
                .map_err(|e| format!("Discord : {e}"))?;
            let v = response_json(resp, "Discord").await?;
            let items: Vec<Value> = v.as_array().map(|a| a.iter().map(|m| json!({
                "id": m["id"], "author": m["author"]["username"], "content": m["content"], "timestamp": m["timestamp"]
            })).collect()).unwrap_or_default();
            Ok(json!({"channelId": channel, "items": items}))
        }
        "slack_send_message" => {
            let row = choose(&rows, "slack", wanted)?;
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let webhook = cfg_str(row, "webhookUrl");
            if !webhook.is_empty() {
                let url = crate::net_guard::check_url(&webhook, allow_private)
                    .await?
                    .to_string();
                let resp = http
                    .post(&url)
                    .json(&json!({"text": text}))
                    .send()
                    .await
                    .map_err(|e| format!("Slack : {e}"))?;
                if !resp.status().is_success() {
                    return Err(format!(
                        "Slack a refusé le message (HTTP {}).",
                        resp.status().as_u16()
                    ));
                }
                return Ok(json!({"sent": true}));
            }
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "botToken").ok_or("Jeton de bot Slack manquant.")?;
            let channel = args
                .get("channel")
                .and_then(|v| v.as_str())
                .map(String::from)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| cfg_str(row, "channel"));
            if channel.is_empty() {
                return Err("Canal Slack manquant.".into());
            }
            let resp = http
                .post(format!(
                    "{}/api/chat.postMessage",
                    api_base(row, "https://slack.com")
                ))
                .bearer_auth(&token)
                .json(&json!({"channel": channel, "text": text}))
                .send()
                .await
                .map_err(|e| format!("Slack : {e}"))?;
            let v = response_json(resp, "Slack").await?;
            if v["ok"].as_bool() != Some(true) {
                return Err(format!(
                    "Slack a refusé le message : {}",
                    v["error"].as_str().unwrap_or("erreur")
                ));
            }
            Ok(json!({"sent": true, "ts": v["ts"]}))
        }
        "slack_read_messages" => {
            let row = choose(&rows, "slack", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "botToken").ok_or("Jeton de bot Slack manquant.")?;
            let channel = args
                .get("channel")
                .and_then(|v| v.as_str())
                .map(String::from)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| cfg_str(row, "channel"));
            if channel.is_empty() {
                return Err("Canal Slack manquant.".into());
            }
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(20)
                .clamp(1, 100);
            let resp = http
                .get(format!(
                    "{}/api/conversations.history",
                    api_base(row, "https://slack.com")
                ))
                .query(&[("channel", channel.as_str()), ("limit", &limit.to_string())])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Slack : {e}"))?;
            let v = response_json(resp, "Slack").await?;
            if v["ok"].as_bool() != Some(true) {
                return Err(format!(
                    "Slack : {}",
                    v["error"].as_str().unwrap_or("erreur")
                ));
            }
            let items: Vec<Value> =
                v["messages"]
                    .as_array()
                    .map(|a| {
                        a.iter().map(|m| json!({
                "id": m["ts"], "user": m["user"], "text": m["text"], "ts": m["ts"]
            })).collect()
                    })
                    .unwrap_or_default();
            Ok(json!({"channel": channel, "items": items}))
        }
        "webhook_post" => {
            let row = choose(&rows, "webhook", wanted)?;
            let url = crate::net_guard::check_url(&cfg_str(row, "url"), allow_private)
                .await?
                .to_string();
            let payload = args
                .get("payload")
                .cloned()
                .unwrap_or_else(|| json!({"text": args.get("text").cloned().unwrap_or(json!(""))}));
            let resp = http
                .post(&url)
                .json(&payload)
                .send()
                .await
                .map_err(|e| format!("Webhook : {e}"))?;
            Ok(json!({"sent": true, "status": resp.status().as_u16()}))
        }
        "github_notifications" => {
            let row = choose(&rows, "github", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton GitHub manquant.")?;
            let all = args.get("all").and_then(|v| v.as_bool()).unwrap_or(false);
            let resp = http
                .get("https://api.github.com/notifications")
                .query(&[("all", if all { "true" } else { "false" })])
                .header("User-Agent", "Wroom")
                .header("Accept", "application/vnd.github+json")
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("GitHub : {e}"))?;
            let status = resp.status();
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "GitHub HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&body.to_string(), 200)
                ));
            }
            let items: Vec<Value> = body.as_array().map(|a| a.iter().take(20).map(|n| json!({"id": n["id"], "repo": n["repository"]["full_name"], "title": n["subject"]["title"], "type": n["subject"]["type"], "reason": n["reason"], "url": n["subject"]["url"]})).collect()).unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "github_search_issues" => {
            let row = choose(&rows, "github", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton GitHub manquant.")?;
            let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let resp = http
                .get("https://api.github.com/search/issues")
                .query(&[("q", q), ("per_page", "10")])
                .header("User-Agent", "Wroom")
                .header("Accept", "application/vnd.github+json")
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("GitHub : {e}"))?;
            let status = resp.status();
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "GitHub HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&body.to_string(), 200)
                ));
            }
            let items: Vec<Value> = body["items"].as_array().map(|a| a.iter().take(10).map(|i| json!({"title": i["title"], "url": i["html_url"], "state": i["state"], "repo": i["repository_url"]})).collect()).unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "github_create_issue" => {
            let row = choose(&rows, "github", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton GitHub manquant.")?;
            let repo = args
                .get("repo")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| cfg_str(row, "defaultRepo"));
            if repo.is_empty() || !repo.contains('/') {
                return Err("Dépôt GitHub manquant (format owner/repo).".into());
            }
            let title = args.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let body_txt = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
            let resp = http
                .post(format!("https://api.github.com/repos/{repo}/issues"))
                .header("User-Agent", "Wroom")
                .header("Accept", "application/vnd.github+json")
                .bearer_auth(&token)
                .json(&json!({"title": title, "body": body_txt}))
                .send()
                .await
                .map_err(|e| format!("GitHub : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "GitHub HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 200)
                ));
            }
            Ok(json!({"created": true, "url": v["html_url"], "number": v["number"]}))
        }
        "notion_search" => {
            let row = choose(&rows, "notion", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton Notion manquant.")?;
            let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let resp = http
                .post("https://api.notion.com/v1/search")
                .header("Authorization", format!("Bearer {token}"))
                .header("Notion-Version", "2022-06-28")
                .json(&json!({"query": q, "page_size": 10}))
                .send()
                .await
                .map_err(|e| format!("Notion : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "Notion HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 200)
                ));
            }
            let mut out = Vec::new();
            if let Some(results) = v["results"].as_array() {
                for r in results.iter().take(10) {
                    let title = r["properties"]["title"]["title"]
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(|t| t["plain_text"].as_str())
                        .or_else(|| {
                            r["properties"]["Name"]["title"]
                                .as_array()
                                .and_then(|a| a.first())
                                .and_then(|t| t["plain_text"].as_str())
                        })
                        .unwrap_or("")
                        .to_string();
                    let title = if title.is_empty() {
                        r["child_page"]["title"].as_str().unwrap_or("").to_string()
                    } else {
                        title
                    };
                    out.push(json!({"id": r["id"], "title": title, "url": r["url"], "type": r["object"]}));
                }
            }
            Ok(json!({"items": out}))
        }
        "notion_create_page" => {
            let row = choose(&rows, "notion", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton Notion manquant.")?;
            let parent = args.get("parent_id").and_then(|v| v.as_str()).unwrap_or("");
            let title = args.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
            let children: Vec<Value> = content.lines().filter(|l| !l.trim().is_empty()).take(80).map(|line| json!({"object": "block", "type": "paragraph", "paragraph": {"rich_text": [{"type": "text", "text": {"content": line.chars().take(1900).collect::<String>()}}]}})).collect();
            let body = json!({"parent": {"page_id": parent}, "properties": {"title": {"title": [{"text": {"content": title}}]}}, "children": children});
            let resp = http
                .post("https://api.notion.com/v1/pages")
                .header("Authorization", format!("Bearer {token}"))
                .header("Notion-Version", "2022-06-28")
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Notion : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "Notion HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 200)
                ));
            }
            Ok(json!({"created": true, "id": v["id"], "url": v["url"]}))
        }
        "rss_latest" => {
            let row = choose(&rows, "rss", wanted)?;
            let url = args
                .get("url")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| cfg_str(row, "url"));
            let safe = crate::net_guard::check_url(&url, allow_private).await?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(10)
                .clamp(1, 50) as usize;
            let resp = http
                .get(safe)
                .send()
                .await
                .map_err(|e| format!("Flux RSS : {e}"))?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(format!(
                    "Flux RSS HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&text, 150)
                ));
            }
            Ok(json!({"url": url, "items": parse_feed(&text, limit)}))
        }
        "calendar_upcoming" => {
            let row = choose(&rows, "calendar", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let days = args
                .get("days")
                .and_then(|v| v.as_i64())
                .unwrap_or(30)
                .clamp(1, 365);
            let now = chrono::Utc::now();
            let start = now.to_rfc3339();
            let end = (now + chrono::Duration::days(days)).to_rfc3339();
            let ms_cal = cfg_str(row, "authMode").eq_ignore_ascii_case("microsoft")
                || cfg_str(row, "oauthProvider").eq_ignore_ascii_case("microsoft");
            if ms_cal {
                let token = google_access_token(row)
                    .await
                    .ok_or("Jeton Microsoft Calendar indisponible (reconnectez le connecteur).")?;
                let resp = http
                    .get("https://graph.microsoft.com/v1.0/me/calendarView")
                    .query(&[
                        ("startDateTime", start.as_str()),
                        ("endDateTime", end.as_str()),
                        ("$select", "id,subject,start,end,location,bodyPreview"),
                        ("$orderby", "start/dateTime"),
                        ("$top", "50"),
                    ])
                    .bearer_auth(&token)
                    .send()
                    .await
                    .map_err(|e| format!("Microsoft Calendar : {e}"))?;
                let status = resp.status();
                let v: Value = resp.json().await.unwrap_or(Value::Null);
                if !status.is_success() {
                    return Err(format!(
                        "Microsoft Calendar HTTP {} : {}",
                        status.as_u16(),
                        truncate_chars(&v.to_string(), 200)
                    ));
                }
                let items: Vec<Value> = v["value"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|e| {
                                json!({
                                    "summary": e["subject"],
                                    "start": e["start"]["dateTime"],
                                    "end": e["end"]["dateTime"],
                                    "location": e["location"]["displayName"],
                                    "description": truncate_chars(e["bodyPreview"].as_str().unwrap_or(""), 300),
                                    "uid": e["id"]
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                return Ok(json!({"items": items, "days": days, "source": "microsoft"}));
            }
            if cfg_str(row, "authMode").eq_ignore_ascii_case("oauth2")
                || secret_value_local(id, "oauthRefreshToken").is_some()
            {
                let token = google_access_token(row)
                    .await
                    .ok_or("Jeton Google Calendar indisponible (reconnectez le connecteur).")?;
                let cal = {
                    let c = cfg_str(row, "calendarId");
                    if c.is_empty() {
                        "primary".to_string()
                    } else {
                        c
                    }
                };
                let resp = http
                    .get(format!(
                        "https://www.googleapis.com/calendar/v3/calendars/{}/events",
                        urlencoding_simple(&cal)
                    ))
                    .query(&[
                        ("timeMin", start.as_str()),
                        ("timeMax", end.as_str()),
                        ("singleEvents", "true"),
                        ("orderBy", "startTime"),
                        ("maxResults", "50"),
                    ])
                    .bearer_auth(&token)
                    .send()
                    .await
                    .map_err(|e| format!("Google Calendar : {e}"))?;
                let status = resp.status();
                let v: Value = resp.json().await.unwrap_or(Value::Null);
                if !status.is_success() {
                    return Err(format!(
                        "Google Calendar HTTP {} : {}",
                        status.as_u16(),
                        truncate_chars(&v.to_string(), 200)
                    ));
                }
                let items: Vec<Value> = v["items"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|e| {
                                let start_v = e["start"]["dateTime"].as_str().or_else(|| e["start"]["date"].as_str()).unwrap_or("");
                                let end_v = e["end"]["dateTime"].as_str().or_else(|| e["end"]["date"].as_str()).unwrap_or("");
                                json!({"summary": e["summary"], "start": start_v, "end": end_v, "location": e["location"], "description": truncate_chars(e["description"].as_str().unwrap_or(""), 300), "uid": e["id"]})
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                return Ok(json!({"items": items, "days": days, "source": "google"}));
            }
            let mut events = ics_parse_events(&read_calendar(data_dir, row));
            let url = cfg_str(row, "icsUrl");
            if !url.is_empty() {
                if let Ok(safe) = crate::net_guard::check_url(&url, allow_private).await {
                    if let Ok(resp) = http.get(safe).send().await {
                        if resp.status().is_success() {
                            if let Ok(text) = resp.text().await {
                                events.extend(ics_parse_events(&text));
                            }
                        }
                    }
                }
            }
            let caldav = cfg_str(row, "caldavUrl");
            if !caldav.is_empty() && events.is_empty() {
                if let Ok(u) = crate::net_guard::check_url(&caldav, allow_private).await {
                    let body = CALDAV_REPORT_BODY
                        .replace("__START__", &now.format("%Y%m%dT%H%M%SZ").to_string())
                        .replace(
                            "__END__",
                            &(now + chrono::Duration::days(days))
                                .format("%Y%m%dT%H%M%SZ")
                                .to_string(),
                        );
                    let user = cfg_str(row, "caldavUser");
                    let pass = secret_value_local(id, "caldavPassword").unwrap_or_default();
                    let method =
                        reqwest::Method::from_bytes(b"REPORT").unwrap_or(reqwest::Method::GET);
                    if let Ok(resp) = http
                        .request(method, u)
                        .header("Depth", "1")
                        .header("Content-Type", "application/xml; charset=utf-8")
                        .basic_auth(user, Some(pass))
                        .body(body)
                        .send()
                        .await
                    {
                        if resp.status().is_success() {
                            let text = resp.text().await.unwrap_or_default();
                            events.extend(ics_parse_events(
                                &text.replace("&lt;", "<").replace("&gt;", ">"),
                            ));
                        }
                    }
                }
            }
            let now_ms = crate::models::now_ms();
            let horizon = now_ms + days * 86_400_000;
            events.retain(|ev| match ev["start"].as_str().and_then(ics_to_ms) {
                Some(ts) => ts >= now_ms - 86_400_000 && ts <= horizon,
                None => true,
            });
            events.sort_by_key(|ev| ev["start"].as_str().and_then(ics_to_ms).unwrap_or(i64::MAX));
            events.truncate(50);
            Ok(json!({"items": events, "days": days}))
        }
        "calendar_add_event" => {
            let row = choose(&rows, "calendar", wanted)?;
            let id = row["id"].as_str().unwrap_or("calendar");
            let title = args.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let start_raw = args.get("start").and_then(|v| v.as_str()).unwrap_or("");
            if start_raw.trim().is_empty() {
                return Err("Date de début manquante (ISO).".into());
            }
            let end_raw = args.get("end").and_then(|v| v.as_str()).unwrap_or("");
            let notes = args.get("notes").and_then(|v| v.as_str()).unwrap_or("");
            let ms_cal = cfg_str(row, "authMode").eq_ignore_ascii_case("microsoft")
                || cfg_str(row, "oauthProvider").eq_ignore_ascii_case("microsoft");
            if ms_cal {
                let token = google_access_token(row)
                    .await
                    .ok_or("Jeton Microsoft Calendar indisponible (reconnectez le connecteur).")?;
                let start_dt = ms_graph_naive(start_raw);
                let end_dt = if end_raw.trim().is_empty() {
                    chrono::NaiveDateTime::parse_from_str(&start_dt, "%Y-%m-%dT%H:%M:%S")
                        .map(|n| {
                            (n + chrono::Duration::hours(1))
                                .format("%Y-%m-%dT%H:%M:%S")
                                .to_string()
                        })
                        .unwrap_or_else(|_| start_dt.clone())
                } else {
                    ms_graph_naive(end_raw)
                };
                let resp = http
                    .post("https://graph.microsoft.com/v1.0/me/events")
                    .bearer_auth(&token)
                    .json(&json!({
                        "subject": title,
                        "body": {"contentType": "text", "content": notes},
                        "start": {"dateTime": start_dt, "timeZone": "UTC"},
                        "end": {"dateTime": end_dt, "timeZone": "UTC"}
                    }))
                    .send()
                    .await
                    .map_err(|e| format!("Microsoft Calendar : {e}"))?;
                let status = resp.status();
                let v: Value = resp.json().await.unwrap_or(Value::Null);
                if !status.is_success() {
                    return Err(format!(
                        "Microsoft Calendar HTTP {} : {}",
                        status.as_u16(),
                        truncate_chars(&v.to_string(), 200)
                    ));
                }
                return Ok(
                    json!({"added": true, "title": title, "start": start_dt, "uid": v["id"], "url": v["webLink"], "source": "microsoft"}),
                );
            }
            if cfg_str(row, "authMode").eq_ignore_ascii_case("oauth2")
                || secret_value_local(id, "oauthRefreshToken").is_some()
            {
                let token = google_access_token(row)
                    .await
                    .ok_or("Jeton Google Calendar indisponible (reconnectez le connecteur).")?;
                let cal = {
                    let c = cfg_str(row, "calendarId");
                    if c.is_empty() {
                        "primary".to_string()
                    } else {
                        c
                    }
                };
                let start_dt = to_rfc3339_local(start_raw);
                let end_dt = if end_raw.trim().is_empty() {
                    chrono::DateTime::parse_from_rfc3339(&start_dt)
                        .map(|d| d + chrono::Duration::hours(1))
                        .map(|d| d.to_rfc3339())
                        .unwrap_or_else(|_| start_dt.clone())
                } else {
                    to_rfc3339_local(end_raw)
                };
                let resp = http
                    .post(format!("https://www.googleapis.com/calendar/v3/calendars/{}/events", urlencoding_simple(&cal)))
                    .bearer_auth(&token)
                    .json(&json!({"summary": title, "description": notes, "start": {"dateTime": start_dt}, "end": {"dateTime": end_dt}}))
                    .send()
                    .await
                    .map_err(|e| format!("Google Calendar : {e}"))?;
                let status = resp.status();
                let v: Value = resp.json().await.unwrap_or(Value::Null);
                if !status.is_success() {
                    return Err(format!(
                        "Google Calendar HTTP {} : {}",
                        status.as_u16(),
                        truncate_chars(&v.to_string(), 200)
                    ));
                }
                return Ok(
                    json!({"added": true, "title": title, "start": start_dt, "uid": v["id"], "url": v["htmlLink"], "source": "google"}),
                );
            }
            let uid = format!("wroom-{}@localhost", uuid::Uuid::new_v4().simple());
            let vevent = format!(
                "BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:{}\r\nDTSTART:{}\r\n{}\r\nSUMMARY:{}\r\n{}\r\nEND:VEVENT\r\n",
                ics_stamp(&chrono::Utc::now().format("%Y%m%dT%H%M%S").to_string()),
                ics_stamp(start_raw),
                if end_raw.trim().is_empty() { String::new() } else { format!("DTEND:{}", ics_stamp(end_raw)) },
                ics_escape(title),
                if notes.is_empty() { String::new() } else { format!("DESCRIPTION:{}", ics_escape(notes)) }
            );
            let caldav = cfg_str(row, "caldavUrl");
            if !caldav.is_empty() {
                let base = caldav.trim_end_matches('/');
                let target = format!("{base}/{uid}.ics");
                let safe = crate::net_guard::check_url(&target, allow_private).await?;
                let ics_body = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Wroom//FR\r\n{vevent}END:VCALENDAR\r\n");
                let user = cfg_str(row, "caldavUser");
                let pass = secret_value_local(id, "caldavPassword").unwrap_or_default();
                let resp = http
                    .put(safe)
                    .header("Content-Type", "text/calendar; charset=utf-8")
                    .basic_auth(user, Some(pass))
                    .body(ics_body)
                    .send()
                    .await
                    .map_err(|e| format!("CalDAV : {e}"))?;
                if !resp.status().is_success() {
                    return Err(format!("CalDAV HTTP {}", resp.status().as_u16()));
                }
                return Ok(
                    json!({"added": true, "title": title, "start": start_raw, "uid": uid, "url": target, "source": "caldav"}),
                );
            }
            let mut ics = read_calendar(data_dir, row);
            if let Some(pos) = ics.to_uppercase().rfind("END:VCALENDAR") {
                ics.insert_str(pos, &vevent);
            } else {
                ics.push_str(&vevent);
                ics.push_str("END:VCALENDAR\r\n");
            }
            let path = calendar_file(data_dir, id);
            std::fs::write(&path, ics).map_err(|e| format!("Écriture calendrier : {e}"))?;
            Ok(
                json!({"added": true, "title": title, "start": start_raw, "uid": uid, "file": path.to_string_lossy()}),
            )
        }
        "calendar_delete_event" => {
            let row = choose(&rows, "calendar", wanted)?;
            let id = row["id"].as_str().unwrap_or("calendar");
            let uid = args
                .get("uid")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if uid.is_empty() {
                return Err("UID d'événement manquant.".into());
            }
            let ms_cal = cfg_str(row, "authMode").eq_ignore_ascii_case("microsoft")
                || cfg_str(row, "oauthProvider").eq_ignore_ascii_case("microsoft");
            if ms_cal {
                let token = google_access_token(row)
                    .await
                    .ok_or("Jeton Microsoft Calendar indisponible.")?;
                let resp = http
                    .delete(format!(
                        "https://graph.microsoft.com/v1.0/me/events/{}",
                        urlencoding_simple(uid)
                    ))
                    .bearer_auth(&token)
                    .send()
                    .await
                    .map_err(|e| format!("Microsoft Calendar : {e}"))?;
                if !resp.status().is_success() && resp.status().as_u16() != 404 {
                    return Err(format!(
                        "Microsoft Calendar HTTP {}",
                        resp.status().as_u16()
                    ));
                }
                return Ok(json!({"deleted": true, "uid": uid, "source": "microsoft"}));
            }
            if cfg_str(row, "authMode").eq_ignore_ascii_case("oauth2")
                || secret_value_local(id, "oauthRefreshToken").is_some()
            {
                let token = google_access_token(row)
                    .await
                    .ok_or("Jeton Google Calendar indisponible.")?;
                let cal = {
                    let c = cfg_str(row, "calendarId");
                    if c.is_empty() {
                        "primary".to_string()
                    } else {
                        c
                    }
                };
                let resp = http
                    .delete(format!(
                        "https://www.googleapis.com/calendar/v3/calendars/{}/events/{}",
                        urlencoding_simple(&cal),
                        urlencoding_simple(uid)
                    ))
                    .bearer_auth(&token)
                    .send()
                    .await
                    .map_err(|e| format!("Google Calendar : {e}"))?;
                if !resp.status().is_success() && resp.status().as_u16() != 410 {
                    return Err(format!("Google Calendar HTTP {}", resp.status().as_u16()));
                }
                return Ok(json!({"deleted": true, "uid": uid, "source": "google"}));
            }
            let caldav = cfg_str(row, "caldavUrl");
            if !caldav.is_empty() {
                let target = format!("{}/{}.ics", caldav.trim_end_matches('/'), uid);
                let safe = crate::net_guard::check_url(&target, allow_private).await?;
                let user = cfg_str(row, "caldavUser");
                let pass = secret_value_local(id, "caldavPassword").unwrap_or_default();
                let resp = http
                    .delete(safe)
                    .basic_auth(user, Some(pass))
                    .send()
                    .await
                    .map_err(|e| format!("CalDAV : {e}"))?;
                if !resp.status().is_success() && resp.status().as_u16() != 404 {
                    return Err(format!("CalDAV HTTP {}", resp.status().as_u16()));
                }
            }
            let ics = read_calendar(data_dir, row);
            let (updated, removed) = ics_remove_event(&ics, uid);
            if !caldav.is_empty() || removed {
                let path = calendar_file(data_dir, id);
                std::fs::write(&path, updated).map_err(|e| format!("Écriture calendrier : {e}"))?;
            }
            Ok(json!({"deleted": removed || !caldav.is_empty(), "uid": uid, "local": removed}))
        }
        "email_list" => {
            let row = choose(&rows, "email", wanted)?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(10)
                .clamp(1, 50);
            let unseen = args
                .get("unseen")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            email_action(
                row,
                "list",
                json!({"limit": limit, "unseen": unseen, "query": query}),
            )
            .await
        }
        "email_read" => {
            let row = choose(&rows, "email", wanted)?;
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let save = args
                .get("save_attachments")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let att_dir = crate::sandbox::workspace_dir(data_dir)
                .join("email-attachments")
                .join(format!("msg-{id}"));
            let mut v = email_action(row, "read", json!({"id": id, "save_attachments": save, "attachments_dir": att_dir.to_string_lossy()})).await?;
            if let Some(body) = v.get("body").and_then(|b| b.as_str()).map(String::from) {
                let (filtered, changed) = filter_sensitive_email_body(&body);
                if changed {
                    v["body"] = json!(filtered);
                    v["sensitiveFiltered"] = json!(true);
                }
            }
            Ok(v)
        }
        "email_send" => {
            let row = choose(&rows, "email", wanted)?;
            let to = args.get("to").and_then(|v| v.as_str()).unwrap_or("");
            let subject = args.get("subject").and_then(|v| v.as_str()).unwrap_or("");
            let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
            if to.trim().is_empty() {
                return Err("Destinataire e-mail manquant.".into());
            }
            let mut attach_json = Vec::new();
            if let Some(arr) = args.get("attachments").and_then(|v| v.as_array()) {
                let ws = crate::sandbox::workspace_dir(data_dir);
                for item in arr.iter().take(10) {
                    let rel = item.as_str().unwrap_or("").trim();
                    if rel.is_empty() {
                        continue;
                    }
                    let path = crate::sandbox::safe_join(&ws, rel)?;
                    let meta = std::fs::metadata(&path)
                        .map_err(|e| format!("Pièce jointe {rel} : {e}"))?;
                    if meta.len() > 10 * 1024 * 1024 {
                        return Err(format!("Pièce jointe trop volumineuse (> 10 Mo) : {rel}"));
                    }
                    let bytes = std::fs::read(&path)
                        .map_err(|e| format!("Lecture pièce jointe {rel} : {e}"))?;
                    use base64::Engine;
                    let filename = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("piece-jointe.bin")
                        .to_string();
                    attach_json.push(json!({"filename": filename, "content_b64": base64::engine::general_purpose::STANDARD.encode(bytes)}));
                }
            }
            email_action(
                row,
                "send",
                json!({"to": to, "subject": subject, "body": body, "attach": attach_json}),
            )
            .await
        }
        "whatsapp_send_message" => {
            let row = choose(&rows, "whatsapp", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton WhatsApp manquant.")?;
            let phone_id = cfg_str(row, "phoneNumberId");
            let to = args
                .get("to")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| cfg_str(row, "defaultTo"));
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let resp = http.post(format!("https://graph.facebook.com/v20.0/{phone_id}/messages")).bearer_auth(&token)
                .json(&json!({"messaging_product": "whatsapp", "to": to, "type": "text", "text": {"body": text}})).send().await.map_err(|e| format!("WhatsApp : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "WhatsApp HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 200)
                ));
            }
            Ok(json!({"sent": true, "to": to}))
        }
        "instagram_profile" => {
            let row = choose(&rows, "instagram", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton Instagram manquant.")?;
            let ig_user = cfg_str(row, "igUserId");
            let resp = http
                .get(format!("https://graph.facebook.com/v20.0/{ig_user}"))
                .query(&[
                    (
                        "fields",
                        "id,username,name,followers_count,follows_count,media_count",
                    ),
                    ("access_token", token.as_str()),
                ])
                .send()
                .await
                .map_err(|e| format!("Instagram : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "Instagram HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 200)
                ));
            }
            Ok(v)
        }
        "instagram_list_media" => {
            let row = choose(&rows, "instagram", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton Instagram manquant.")?;
            let ig_user = cfg_str(row, "igUserId");
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(10)
                .clamp(1, 50)
                .to_string();
            let resp = http
                .get(format!("https://graph.facebook.com/v20.0/{ig_user}/media"))
                .query(&[("fields", "id,caption,media_type,media_url,permalink,timestamp,like_count,comments_count"), ("limit", limit.as_str()), ("access_token", token.as_str())])
                .send()
                .await
                .map_err(|e| format!("Instagram : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "Instagram HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 200)
                ));
            }
            let items: Vec<Value> = v["data"].as_array().map(|a| a.iter().take(limit.parse::<usize>().unwrap_or(10)).map(|m| json!({"id": m["id"], "caption": m["caption"], "mediaType": m["media_type"], "mediaUrl": m["media_url"], "permalink": m["permalink"], "timestamp": m["timestamp"], "likes": m["like_count"], "comments": m["comments_count"]})).collect()).unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "instagram_publish_image" => {
            let row = choose(&rows, "instagram", wanted)?;
            let image_url = args.get("image_url").and_then(|v| v.as_str()).unwrap_or("");
            let caption = args.get("caption").and_then(|v| v.as_str()).unwrap_or("");
            instagram_publish_media_local(&http, row, "image", image_url, caption).await
        }
        "meta_ads_insights" => {
            let row = choose(&rows, "metaAds", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton Meta Ads manquant.")?;
            let acct = meta_ad_account(row);
            let ver = facebook_base(row);
            let preset = args
                .get("date_preset")
                .and_then(|v| v.as_str())
                .unwrap_or("last_7d");
            let preset = match preset {
                "today" | "yesterday" | "last_7d" | "last_14d" | "last_30d" | "this_month"
                | "last_month" | "maximum" => preset,
                _ => "last_7d",
            };
            let level = args
                .get("level")
                .and_then(|v| v.as_str())
                .unwrap_or("account");
            let level = match level {
                "account" | "campaign" | "adset" | "ad" => level,
                _ => "account",
            };
            let resp = http
                .get(format!("https://graph.facebook.com/{ver}/{acct}/insights"))
                .query(&[
                    (
                        "fields",
                        "spend,impressions,clicks,ctr,cpc,cpm,reach,actions",
                    ),
                    ("date_preset", preset),
                    ("level", level),
                    ("limit", "50"),
                    ("access_token", token.as_str()),
                ])
                .send()
                .await
                .map_err(|e| format!("Meta Ads : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() || v.get("error").is_some() {
                return Err(format!(
                    "Meta Ads HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 250)
                ));
            }
            Ok(
                json!({"items": v["data"], "datePreset": preset, "level": level, "account": acct, "paging": v["paging"]}),
            )
        }
        "meta_ads_campaigns" => {
            let row = choose(&rows, "metaAds", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton Meta Ads manquant.")?;
            let acct = meta_ad_account(row);
            let ver = facebook_base(row);
            let resp = http
                .get(format!("https://graph.facebook.com/{ver}/{acct}/campaigns"))
                .query(&[
                    ("fields", "id,name,status,effective_status,objective,daily_budget,lifetime_budget,start_time,stop_time"),
                    ("limit", "100"),
                    ("access_token", token.as_str()),
                ])
                .send()
                .await
                .map_err(|e| format!("Meta Ads : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() || v.get("error").is_some() {
                return Err(format!(
                    "Meta Ads HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 250)
                ));
            }
            Ok(json!({"items": v["data"], "account": acct}))
        }
        "facebook_page_info" => {
            let row = choose(&rows, "facebook", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton Facebook manquant.")?;
            let page = cfg_str(row, "pageId");
            let ver = facebook_base(row);
            let resp = http
                .get(format!("https://graph.facebook.com/{ver}/{page}"))
                .query(&[
                    ("fields", "id,name,category,fan_count,followers_count,link"),
                    ("access_token", token.as_str()),
                ])
                .send()
                .await
                .map_err(|e| format!("Facebook : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() || v.get("error").is_some() {
                return Err(format!(
                    "Facebook HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 250)
                ));
            }
            Ok(v)
        }
        "facebook_page_post" => {
            let row = choose(&rows, "facebook", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton Facebook manquant.")?;
            let page = cfg_str(row, "pageId");
            let ver = facebook_base(row);
            let message = args.get("message").and_then(|v| v.as_str()).unwrap_or("");
            if message.trim().is_empty() {
                return Err("Message manquant.".into());
            }
            let resp = http
                .post(format!("https://graph.facebook.com/{ver}/{page}/feed"))
                .form(&[("message", message), ("access_token", token.as_str())])
                .send()
                .await
                .map_err(|e| format!("Facebook : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() || v.get("error").is_some() {
                return Err(format!(
                    "Facebook HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 250)
                ));
            }
            Ok(json!({"published": true, "id": v["id"]}))
        }
        "hubspot_contacts_search" => {
            let row = choose(&rows, "hubspot", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton HubSpot manquant.")?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(20)
                .clamp(1, 100);
            let mut body = json!({
                "limit": limit,
                "properties": ["firstname", "lastname", "email", "phone", "company", "lifecyclestage", "hs_lead_status"]
            });
            if let Some(q) = args
                .get("query")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                body["query"] = json!(q);
            }
            let resp = http
                .post("https://api.hubapi.com/crm/v3/objects/contacts/search")
                .bearer_auth(&token)
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("HubSpot : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "HubSpot HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 250)
                ));
            }
            let items: Vec<Value> = v["results"]
                .as_array()
                .map(|arr| arr.iter().map(|c| json!({"id": c["id"], "properties": c["properties"], "url": format!("https://app.hubspot.com/contacts/0/contact/{}", c["id"].as_str().unwrap_or(""))})).collect())
                .unwrap_or_default();
            Ok(json!({"items": items, "total": v["total"]}))
        }
        "hubspot_deals_list" => {
            let row = choose(&rows, "hubspot", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton HubSpot manquant.")?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(20)
                .clamp(1, 100)
                .to_string();
            let resp = http
                .get("https://api.hubapi.com/crm/v3/objects/deals")
                .query(&[
                    ("limit", limit.as_str()),
                    (
                        "properties",
                        "dealname,amount,dealstage,pipeline,closedate,dealtype,hs_priority",
                    ),
                ])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("HubSpot : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "HubSpot HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 250)
                ));
            }
            let items: Vec<Value> = v["results"]
                .as_array()
                .map(|arr| arr.iter().map(|d| json!({"id": d["id"], "properties": d["properties"], "createdAt": d["createdAt"], "updatedAt": d["updatedAt"]})).collect())
                .unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "hubspot_create_contact" => {
            let row = choose(&rows, "hubspot", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton HubSpot manquant.")?;
            let email = args
                .get("email")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if email.is_empty() {
                return Err("E-mail du contact requis.".into());
            }
            let mut props = serde_json::Map::new();
            props.insert("email".into(), json!(email));
            for key in ["firstname", "lastname", "phone", "company"] {
                if let Some(v) = args
                    .get(key)
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    props.insert(key.into(), json!(v));
                }
            }
            let resp = http
                .post("https://api.hubapi.com/crm/v3/objects/contacts")
                .bearer_auth(&token)
                .json(&json!({"properties": Value::Object(props)}))
                .send()
                .await
                .map_err(|e| format!("HubSpot : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "HubSpot HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 250)
                ));
            }
            Ok(json!({"created": true, "id": v["id"], "properties": v["properties"]}))
        }
        "xero_invoices_list" => {
            let row = choose(&rows, "xero", wanted)?;
            let token = xero_access_token(row).await.ok_or(
                "Jeton Xero indisponible (vérifiez client_id, client_secret, refresh_token).",
            )?;
            let tenant = cfg_str(row, "tenantId");
            let base = {
                let b = cfg_str(row, "apiBase");
                if b.is_empty() {
                    "https://api.xero.com/api.xro/2.0".to_string()
                } else {
                    b
                }
            };
            let resp = http
                .get(format!("{}/Invoices", base.trim_end_matches('/')))
                .header("Xero-tenant-id", &tenant)
                .header("Accept", "application/json")
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Xero : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "Xero HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 250)
                ));
            }
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(20)
                .clamp(1, 100) as usize;
            let items: Vec<Value> = v["Invoices"]
                .as_array()
                .map(|arr| arr.iter().take(limit).map(|inv| json!({
                    "id": inv["InvoiceID"], "number": inv["InvoiceNumber"], "type": inv["Type"],
                    "contact": inv["Contact"]["Name"], "status": inv["Status"],
                    "total": inv["Total"], "amountDue": inv["AmountDue"], "currency": inv["CurrencyCode"],
                    "date": inv["Date"], "dueDate": inv["DueDate"], "reference": inv["Reference"]
                })).collect())
                .unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "xero_contacts_list" => {
            let row = choose(&rows, "xero", wanted)?;
            let token = xero_access_token(row)
                .await
                .ok_or("Jeton Xero indisponible.")?;
            let tenant = cfg_str(row, "tenantId");
            let base = {
                let b = cfg_str(row, "apiBase");
                if b.is_empty() {
                    "https://api.xero.com/api.xro/2.0".to_string()
                } else {
                    b
                }
            };
            let resp = http
                .get(format!("{}/Contacts", base.trim_end_matches('/')))
                .header("Xero-tenant-id", &tenant)
                .header("Accept", "application/json")
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Xero : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                return Err(format!(
                    "Xero HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 250)
                ));
            }
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(50)
                .clamp(1, 100) as usize;
            let items: Vec<Value> = v["Contacts"]
                .as_array()
                .map(|arr| arr.iter().take(limit).map(|c| json!({
                    "id": c["ContactID"], "name": c["Name"], "email": c["EmailAddress"],
                    "status": c["ContactStatus"], "phones": c["Phones"], "isCustomer": c["IsCustomer"]
                })).collect())
                .unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "vm_status" => {
            let row = choose(&rows, "vm", wanted)?;
            let remote_dir = cfg_str(row, "remoteDir");
            let dir = if remote_dir.is_empty() {
                ".".to_string()
            } else {
                remote_dir
            };
            let cmd = format!("cd {} 2>/dev/null || cd ~; echo \"== OS ==\"; uname -a; echo \"== Uptime ==\"; uptime; echo \"== Disk ==\"; df -h .; echo \"== CPU/RAM ==\"; nproc; free -h 2>/dev/null || true", shell_quote(&dir));
            let out = run_ssh(data_dir, row, &cmd, None, 30).await?;
            Ok(json!({"status": truncate_chars(&out, 4000)}))
        }
        "vm_exec" => {
            let row = choose(&rows, "vm", wanted)?;
            let command = args
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if command.is_empty() {
                return Err("Commande manquante.".into());
            }
            let timeout = args.get("timeout_s").and_then(|v| v.as_i64()).unwrap_or(60) as u64;
            let remote_dir = cfg_str(row, "remoteDir");
            let dir = if remote_dir.is_empty() {
                "~".to_string()
            } else {
                remote_dir
            };
            let remote = format!(
                "mkdir -p {} && cd {} && {}",
                shell_quote(&dir),
                shell_quote(&dir),
                command
            );
            let out = run_ssh(data_dir, row, &remote, None, timeout).await?;
            Ok(json!({"stdout": truncate_chars(&out, 30000)}))
        }
        "vm_upload" => {
            let row = choose(&rows, "vm", wanted)?;
            let local = args
                .get("local_path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let remote = args
                .get("remote_path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if local.is_empty() || remote.is_empty() {
                return Err("local_path et remote_path requis.".into());
            }
            let ws = crate::sandbox::workspace_dir(data_dir);
            let path = crate::sandbox::safe_join(&ws, local)?;
            let meta = std::fs::metadata(&path).map_err(|e| format!("Fichier local : {e}"))?;
            if meta.len() > 20 * 1024 * 1024 {
                return Err("Fichier trop volumineux (> 20 Mo).".into());
            }
            let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
            use base64::Engine;
            let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
            let cmd = format!(
                "mkdir -p \"$(dirname {})\" && base64 -d > {}",
                shell_quote(remote),
                shell_quote(remote)
            );
            let out = run_ssh(data_dir, row, &cmd, Some(b64.into_bytes()), 120).await?;
            let _ = out;
            Ok(json!({"uploaded": true, "remotePath": remote, "bytes": bytes.len()}))
        }
        "vm_download" => {
            let row = choose(&rows, "vm", wanted)?;
            let remote = args
                .get("remote_path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let local = args
                .get("local_path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if local.is_empty() || remote.is_empty() {
                return Err("remote_path et local_path requis.".into());
            }
            let cmd = format!("base64 {}", shell_quote(remote));
            let out = run_ssh(data_dir, row, &cmd, None, 120).await?;
            use base64::Engine;
            let cleaned: String = out.chars().filter(|c| !c.is_whitespace()).collect();
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(cleaned)
                .map_err(|e| format!("Décodage fichier distant : {e}"))?;
            if bytes.len() > 20 * 1024 * 1024 {
                return Err("Fichier distant trop volumineux (> 20 Mo).".into());
            }
            let ws = crate::sandbox::workspace_dir(data_dir);
            let path = crate::sandbox::safe_join(&ws, local)?;
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(&path, &bytes).map_err(|e| format!("Écriture locale : {e}"))?;
            Ok(json!({"downloaded": true, "localPath": local, "bytes": bytes.len()}))
        }
        "gmail_list" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row).await.ok_or(
                "Jeton Google indisponible (connectez le connecteur e-mail avec Google OAuth2).",
            )?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(10)
                .clamp(1, 25);
            let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let mut params = vec![("maxResults", limit.to_string())];
            if !query.trim().is_empty() {
                params.push(("q", query.trim().to_string()));
            }
            let resp = http
                .get(format!(
                    "{}/gmail/v1/users/me/messages",
                    api_base(row, "https://gmail.googleapis.com")
                ))
                .query(&params)
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Gmail : {e}"))?;
            let v = response_json(resp, "Gmail").await?;
            let mut items = Vec::new();
            for id in v["messages"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .take(limit as usize)
            {
                let mid = id["id"].as_str().unwrap_or("");
                if mid.is_empty() {
                    continue;
                }
                let r = http
                    .get(format!(
                        "https://gmail.googleapis.com/gmail/v1/users/me/messages/{mid}"
                    ))
                    .query(&[
                        ("format", "metadata"),
                        ("metadataHeaders", "From"),
                        ("metadataHeaders", "Subject"),
                        ("metadataHeaders", "Date"),
                    ])
                    .bearer_auth(&token)
                    .send()
                    .await;
                if let Ok(r) = r {
                    if let Ok(m) = response_json(r, "Gmail").await {
                        items.push(json!({"id": mid, "from": gmail_header(&m["payload"], "From"), "subject": gmail_header(&m["payload"], "Subject"), "date": gmail_header(&m["payload"], "Date"), "snippet": m["snippet"]}));
                    }
                }
            }
            Ok(json!({"items": items}))
        }
        "gmail_read" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Google indisponible.")?;
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if id.is_empty() {
                return Err("Identifiant Gmail manquant.".into());
            }
            let resp = http
                .get(format!(
                    "https://gmail.googleapis.com/gmail/v1/users/me/messages/{id}"
                ))
                .query(&[("format", "full")])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Gmail : {e}"))?;
            let v = response_json(resp, "Gmail").await?;
            let payload = &v["payload"];
            let body = gmail_extract_body(payload);
            Ok(
                json!({"id": id, "from": gmail_header(payload, "From"), "to": gmail_header(payload, "To"), "subject": gmail_header(payload, "Subject"), "date": gmail_header(payload, "Date"), "body": truncate_chars(&body, 20_000), "snippet": v["snippet"]}),
            )
        }
        "gmail_send" => {
            use base64::Engine as _;
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Google indisponible.")?;
            let to = args.get("to").and_then(|v| v.as_str()).unwrap_or("");
            let subject = args.get("subject").and_then(|v| v.as_str()).unwrap_or("");
            let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
            if to.trim().is_empty() {
                return Err("Destinataire manquant.".into());
            }
            let from = cfg_str(row, "address");
            let raw_msg = format!("From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\n\r\n{body}");
            let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw_msg.as_bytes());
            let resp = http
                .post("https://gmail.googleapis.com/gmail/v1/users/me/messages/send")
                .bearer_auth(&token)
                .json(&json!({"raw": raw}))
                .send()
                .await
                .map_err(|e| format!("Gmail : {e}"))?;
            let v = response_json(resp, "Gmail").await?;
            Ok(json!({"sent": true, "id": v["id"]}))
        }
        "outlook_list" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row).await.ok_or(
                "Jeton Microsoft indisponible (connectez le connecteur avec Microsoft OAuth2).",
            )?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(10)
                .clamp(1, 50);
            let resp = http
                .get(format!(
                    "{}/v1.0/me/mailFolders/inbox/messages",
                    api_base(row, "https://graph.microsoft.com")
                ))
                .query(&[
                    ("$top", limit.to_string()),
                    (
                        "$select",
                        "id,subject,from,receivedDateTime,bodyPreview,isRead".to_string(),
                    ),
                    ("$orderby", "receivedDateTime desc".to_string()),
                ])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Outlook : {e}"))?;
            let v = response_json(resp, "Outlook").await?;
            let items: Vec<Value> = v["value"].as_array().map(|a| a.iter().map(|m| json!({
                "id": m["id"], "subject": m["subject"], "from": m["from"]["emailAddress"]["address"], "date": m["receivedDateTime"], "snippet": m["bodyPreview"], "unread": m["isRead"] == false
            })).collect()).unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "outlook_read" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Microsoft indisponible.")?;
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if id.is_empty() {
                return Err("Identifiant Outlook manquant.".into());
            }
            let resp = http
                .get(format!("https://graph.microsoft.com/v1.0/me/messages/{id}"))
                .query(&[(
                    "$select",
                    "id,subject,from,toRecipients,receivedDateTime,body",
                )])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Outlook : {e}"))?;
            let v = response_json(resp, "Outlook").await?;
            let body = v["body"]["content"].as_str().unwrap_or("");
            Ok(
                json!({"id": id, "subject": v["subject"], "from": v["from"]["emailAddress"]["address"], "to": v["toRecipients"], "date": v["receivedDateTime"], "body": truncate_chars(body, 20_000)}),
            )
        }
        "outlook_send" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Microsoft indisponible.")?;
            let to = args.get("to").and_then(|v| v.as_str()).unwrap_or("");
            let subject = args.get("subject").and_then(|v| v.as_str()).unwrap_or("");
            let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
            if to.trim().is_empty() {
                return Err("Destinataire manquant.".into());
            }
            let resp = http.post("https://graph.microsoft.com/v1.0/me/sendMail")
                .bearer_auth(&token)
                .json(&json!({"message": {"subject": subject, "body": {"contentType": "Text", "content": body}, "toRecipients": [{"emailAddress": {"address": to}}]}}))
                .send().await.map_err(|e| format!("Outlook : {e}"))?;
            let status = resp.status();
            if !status.is_success() {
                let txt = resp.text().await.unwrap_or_default();
                return Err(format!(
                    "Outlook HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&txt, 200)
                ));
            }
            Ok(json!({"sent": true}))
        }
        "gmail_labels" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Google indisponible.")?;
            let resp = http
                .get(format!(
                    "{}/gmail/v1/users/me/labels",
                    api_base(row, "https://gmail.googleapis.com")
                ))
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Gmail : {e}"))?;
            let v = response_json(resp, "Gmail").await?;
            let items: Vec<Value> = v["labels"].as_array().map(|a| a.iter().map(|l| json!({"id": l["id"], "name": l["name"], "type": l["type"], "messagesTotal": l["messagesTotal"], "messagesUnread": l["messagesUnread"]})).collect()).unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "gmail_thread" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Google indisponible.")?;
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if id.is_empty() {
                return Err("Identifiant de thread Gmail manquant.".into());
            }
            let resp = http
                .get(format!(
                    "https://gmail.googleapis.com/gmail/v1/users/me/threads/{id}"
                ))
                .query(&[
                    ("format", "metadata"),
                    ("metadataHeaders", "From"),
                    ("metadataHeaders", "Subject"),
                    ("metadataHeaders", "Date"),
                ])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Gmail : {e}"))?;
            let v = response_json(resp, "Gmail").await?;
            let items: Vec<Value> = v["messages"].as_array().map(|a| a.iter().map(|m| {
                let payload = &m["payload"];
                json!({"id": m["id"], "from": gmail_header(payload, "From"), "to": gmail_header(payload, "To"), "subject": gmail_header(payload, "Subject"), "date": gmail_header(payload, "Date"), "snippet": m["snippet"]})
            }).collect()).unwrap_or_default();
            Ok(json!({"id": id, "items": items}))
        }
        "gmail_drafts" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Google indisponible.")?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(10)
                .clamp(1, 50);
            let resp = http
                .get("https://gmail.googleapis.com/gmail/v1/users/me/drafts")
                .query(&[("maxResults", limit.to_string())])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Gmail : {e}"))?;
            let v = response_json(resp, "Gmail").await?;
            let mut items = Vec::new();
            for d in v["drafts"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .take(limit as usize)
            {
                let did = d["id"].as_str().unwrap_or("");
                let mut item = json!({"id": did, "threadId": d["message"]["threadId"]});
                if let Ok(r) = http
                    .get(format!(
                        "https://gmail.googleapis.com/gmail/v1/users/me/drafts/{did}"
                    ))
                    .query(&[
                        ("format", "metadata"),
                        ("metadataHeaders", "To"),
                        ("metadataHeaders", "Subject"),
                    ])
                    .bearer_auth(&token)
                    .send()
                    .await
                {
                    if let Ok(full) = response_json(r, "Gmail").await {
                        let payload = &full["message"]["payload"];
                        item["to"] = json!(gmail_header(payload, "To"));
                        item["subject"] = json!(gmail_header(payload, "Subject"));
                        item["snippet"] = full["message"]["snippet"].clone();
                    }
                }
                items.push(item);
            }
            Ok(json!({"items": items}))
        }
        "gmail_draft_create" => {
            use base64::Engine as _;
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Google indisponible.")?;
            let to = args.get("to").and_then(|v| v.as_str()).unwrap_or("");
            let subject = args.get("subject").and_then(|v| v.as_str()).unwrap_or("");
            let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
            let from = cfg_str(row, "address");
            let raw_msg = format!("From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\n\r\n{body}");
            let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw_msg.as_bytes());
            let resp = http
                .post("https://gmail.googleapis.com/gmail/v1/users/me/drafts")
                .bearer_auth(&token)
                .json(&json!({"message": {"raw": raw}}))
                .send()
                .await
                .map_err(|e| format!("Gmail : {e}"))?;
            let v = response_json(resp, "Gmail").await?;
            Ok(json!({"created": true, "id": v["id"], "threadId": v["message"]["threadId"]}))
        }
        "gmail_draft_send" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Google indisponible.")?;
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if id.is_empty() {
                return Err("Identifiant de brouillon Gmail manquant.".into());
            }
            let resp = http
                .post("https://gmail.googleapis.com/gmail/v1/users/me/drafts/send")
                .bearer_auth(&token)
                .json(&json!({"id": id}))
                .send()
                .await
                .map_err(|e| format!("Gmail : {e}"))?;
            let v = response_json(resp, "Gmail").await?;
            Ok(json!({"sent": true, "id": v["id"]}))
        }
        "outlook_folders" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Microsoft indisponible.")?;
            let resp = http
                .get(format!(
                    "{}/v1.0/me/mailFolders",
                    api_base(row, "https://graph.microsoft.com")
                ))
                .query(&[("$top", "100")])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Outlook : {e}"))?;
            let v = response_json(resp, "Outlook").await?;
            let items: Vec<Value> = v["value"].as_array().map(|a| a.iter().map(|f| json!({"id": f["id"], "name": f["displayName"], "totalItemCount": f["totalItemCount"], "unreadItemCount": f["unreadItemCount"]})).collect()).unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "outlook_thread" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Microsoft indisponible.")?;
            let cid = args
                .get("conversation_id")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if cid.is_empty() {
                return Err("conversation_id manquant.".into());
            }
            let filter = format!("conversationId eq '{}'", cid.replace('\'', "''"));
            let resp = http
                .get("https://graph.microsoft.com/v1.0/me/messages")
                .query(&[
                    ("$filter", filter),
                    (
                        "$select",
                        "id,subject,from,receivedDateTime,bodyPreview".to_string(),
                    ),
                    ("$orderby", "receivedDateTime asc".to_string()),
                    ("$top", "50".to_string()),
                ])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Outlook : {e}"))?;
            let v = response_json(resp, "Outlook").await?;
            let items: Vec<Value> = v["value"].as_array().map(|a| a.iter().map(|m| json!({"id": m["id"], "subject": m["subject"], "from": m["from"]["emailAddress"]["address"], "date": m["receivedDateTime"], "snippet": m["bodyPreview"]})).collect()).unwrap_or_default();
            Ok(json!({"conversationId": cid, "items": items}))
        }
        "outlook_drafts" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Microsoft indisponible.")?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(10)
                .clamp(1, 50);
            let resp = http
                .get("https://graph.microsoft.com/v1.0/me/mailFolders/drafts/messages")
                .query(&[
                    ("$top", limit.to_string()),
                    (
                        "$select",
                        "id,subject,toRecipients,bodyPreview,lastModifiedDateTime".to_string(),
                    ),
                ])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Outlook : {e}"))?;
            let v = response_json(resp, "Outlook").await?;
            let items: Vec<Value> = v["value"].as_array().map(|a| a.iter().map(|m| json!({"id": m["id"], "subject": m["subject"], "to": m["toRecipients"], "snippet": m["bodyPreview"], "modified": m["lastModifiedDateTime"]})).collect()).unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "outlook_draft_create" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Microsoft indisponible.")?;
            let to = args.get("to").and_then(|v| v.as_str()).unwrap_or("");
            let subject = args.get("subject").and_then(|v| v.as_str()).unwrap_or("");
            let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
            let resp = http
                .post("https://graph.microsoft.com/v1.0/me/messages")
                .bearer_auth(&token)
                .json(&json!({
                    "subject": subject, "body": {"contentType": "Text", "content": body},
                    "toRecipients": [{"emailAddress": {"address": to}}]
                }))
                .send()
                .await
                .map_err(|e| format!("Outlook : {e}"))?;
            let v = response_json(resp, "Outlook").await?;
            Ok(json!({"created": true, "id": v["id"]}))
        }
        "outlook_draft_send" => {
            let row = choose(&rows, "email", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Microsoft indisponible.")?;
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if id.is_empty() {
                return Err("Identifiant de brouillon Outlook manquant.".into());
            }
            let resp = http
                .post(format!(
                    "https://graph.microsoft.com/v1.0/me/messages/{id}/send"
                ))
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Outlook : {e}"))?;
            let status = resp.status();
            if !status.is_success() {
                return Err(format!(
                    "Outlook HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&resp.text().await.unwrap_or_default(), 200)
                ));
            }
            Ok(json!({"sent": true}))
        }
        "drive_list" => {
            let row = choose(&rows, "googleDrive", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Google Drive indisponible.")?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(20)
                .clamp(1, 100);
            let mut q = "trashed=false".to_string();
            if let Some(folder) = args
                .get("folder_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                q.push_str(&format!(" and '{folder}' in parents"));
            } else if !cfg_str(row, "folderId").is_empty() {
                q.push_str(&format!(" and '{}' in parents", cfg_str(row, "folderId")));
            }
            if let Some(term) = args
                .get("query")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            {
                q.push_str(&format!(" and name contains '{}'", term.replace('\'', "")));
            }
            let resp = http
                .get("https://www.googleapis.com/drive/v3/files")
                .query(&[
                    ("pageSize", limit.to_string()),
                    ("q", q),
                    (
                        "fields",
                        "files(id,name,mimeType,size,modifiedTime)".to_string(),
                    ),
                ])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Google Drive : {e}"))?;
            let v = response_json(resp, "Google Drive").await?;
            Ok(json!({"items": v["files"].as_array().cloned().unwrap_or_default()}))
        }
        "drive_download" => {
            let row = choose(&rows, "googleDrive", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Google Drive indisponible.")?;
            let file_id = args.get("file_id").and_then(|v| v.as_str()).unwrap_or("");
            if file_id.is_empty() {
                return Err("file_id manquant.".into());
            }
            let meta = response_json(
                http.get(format!(
                    "https://www.googleapis.com/drive/v3/files/{file_id}"
                ))
                .query(&[("fields", "name")])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Google Drive : {e}"))?,
                "Google Drive",
            )
            .await?;
            let name = meta["name"].as_str().unwrap_or("fichier-drive");
            let resp = http
                .get(format!(
                    "https://www.googleapis.com/drive/v3/files/{file_id}"
                ))
                .query(&[("alt", "media")])
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Google Drive : {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("Google Drive HTTP {}", resp.status().as_u16()));
            }
            let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
            if bytes.len() > 20 * 1024 * 1024 {
                return Err("Fichier Drive trop volumineux (> 20 Mo).".into());
            }
            let local = if let Some(lp) = args
                .get("local_path")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            {
                let ws = crate::sandbox::workspace_dir(data_dir);
                let path = crate::sandbox::safe_join(&ws, lp)?;
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
                lp.trim().to_string()
            } else {
                save_workspace_file(data_dir, "drive", name, &bytes).await?
            };
            Ok(json!({"downloaded": true, "localPath": local, "bytes": bytes.len()}))
        }
        "drive_upload" => {
            let row = choose(&rows, "googleDrive", wanted)?;
            let token = google_access_token(row)
                .await
                .ok_or("Jeton Google Drive indisponible.")?;
            let ws = crate::sandbox::workspace_dir(data_dir);
            let local = args
                .get("local_path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let path = crate::sandbox::safe_join(&ws, local)?;
            let bytes = std::fs::read(&path).map_err(|e| format!("Fichier à envoyer : {e}"))?;
            if bytes.len() > 20 * 1024 * 1024 {
                return Err("Fichier trop volumineux (> 20 Mo).".into());
            }
            let name = args
                .get("name")
                .and_then(|v| v.as_str())
                .map(String::from)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("fichier")
                        .to_string()
                });
            let mut meta = json!({"name": name});
            let folder = args
                .get("folder_id")
                .and_then(|v| v.as_str())
                .map(String::from)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| cfg_str(row, "folderId"));
            if !folder.is_empty() {
                meta["parents"] = json!([folder]);
            }
            let boundary = format!("wroom{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
            let mut body: Vec<u8> = Vec::new();
            body.extend_from_slice(format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n", json_text(&meta)).as_bytes());
            body.extend_from_slice(&bytes);
            body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
            let resp = http
                .post("https://www.googleapis.com/upload/drive/v3/files")
                .query(&[("uploadType", "multipart")])
                .bearer_auth(&token)
                .header(
                    "Content-Type",
                    format!("multipart/related; boundary={boundary}"),
                )
                .body(body)
                .send()
                .await
                .map_err(|e| format!("Google Drive : {e}"))?;
            let v = response_json(resp, "Google Drive").await?;
            Ok(json!({"uploaded": true, "id": v["id"], "name": v["name"]}))
        }
        "dropbox_list" => {
            let row = choose(&rows, "dropbox", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton Dropbox manquant.")?;
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .map(String::from)
                .unwrap_or_else(|| cfg_str(row, "folder"));
            let resp = http
                .post(format!(
                    "{}/2/files/list_folder",
                    api_base(row, "https://api.dropboxapi.com")
                ))
                .bearer_auth(&token)
                .json(&json!({"path": path, "limit": 100}))
                .send()
                .await
                .map_err(|e| format!("Dropbox : {e}"))?;
            let v = response_json(resp, "Dropbox").await?;
            let items: Vec<Value> = v["entries"].as_array().map(|a| a.iter().map(|e| json!({
                "name": e["name"], "tag": e[".tag"], "path": e["path_display"], "size": e["size"], "modified": e["server_modified"], "id": e["id"]
            })).collect()).unwrap_or_default();
            Ok(json!({"items": items, "cursor": v["cursor"]}))
        }
        "dropbox_download" => {
            let row = choose(&rows, "dropbox", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton Dropbox manquant.")?;
            let remote = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            if remote.is_empty() {
                return Err("Chemin Dropbox manquant.".into());
            }
            let arg = serde_json::to_string(&json!({"path": remote})).map_err(|e| e.to_string())?;
            let resp = http
                .post("https://content.dropboxapi.com/2/files/download")
                .bearer_auth(&token)
                .header("Dropbox-API-Arg", arg)
                .send()
                .await
                .map_err(|e| format!("Dropbox : {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("Dropbox HTTP {}", resp.status().as_u16()));
            }
            let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
            if bytes.len() > 20 * 1024 * 1024 {
                return Err("Fichier Dropbox trop volumineux (> 20 Mo).".into());
            }
            let name = remote.rsplit('/').next().unwrap_or("fichier-dropbox");
            let local = if let Some(lp) = args
                .get("local_path")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            {
                let ws = crate::sandbox::workspace_dir(data_dir);
                let path = crate::sandbox::safe_join(&ws, lp)?;
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
                lp.trim().to_string()
            } else {
                save_workspace_file(data_dir, "dropbox", name, &bytes).await?
            };
            Ok(json!({"downloaded": true, "localPath": local, "bytes": bytes.len()}))
        }
        "dropbox_upload" => {
            let row = choose(&rows, "dropbox", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let token = secret_value_local(id, "token").ok_or("Jeton Dropbox manquant.")?;
            let ws = crate::sandbox::workspace_dir(data_dir);
            let local = args
                .get("local_path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let path = crate::sandbox::safe_join(&ws, local)?;
            let bytes = std::fs::read(&path).map_err(|e| format!("Fichier à envoyer : {e}"))?;
            if bytes.len() > 20 * 1024 * 1024 {
                return Err("Fichier trop volumineux (> 20 Mo).".into());
            }
            let mut remote = args
                .get("remote_path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if remote.is_empty() {
                remote = format!(
                    "/{}/{}",
                    cfg_str(row, "folder").trim_matches('/'),
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("fichier")
                );
            }
            if !remote.starts_with('/') {
                remote.insert(0, '/');
            }
            let arg = serde_json::to_string(
                &json!({"path": remote, "mode": "overwrite", "autorename": true, "mute": false}),
            )
            .map_err(|e| e.to_string())?;
            let resp = http
                .post("https://content.dropboxapi.com/2/files/upload")
                .bearer_auth(&token)
                .header("Dropbox-API-Arg", arg)
                .header("Content-Type", "application/octet-stream")
                .body(bytes)
                .send()
                .await
                .map_err(|e| format!("Dropbox : {e}"))?;
            let v = response_json(resp, "Dropbox").await?;
            Ok(json!({"uploaded": true, "path": v["path_display"], "id": v["id"]}))
        }
        "stripe_list_customers" => {
            let row = choose(&rows, "stripe", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let key = secret_value_local(id, "apiKey").ok_or("Clé API Stripe manquante.")?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(10)
                .clamp(1, 100);
            let mut params = vec![("limit", limit.to_string())];
            if let Some(email) = args
                .get("email")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                params.push(("email", email.to_string()));
            }
            let resp = http
                .get(format!(
                    "{}/v1/customers",
                    api_base(row, "https://api.stripe.com")
                ))
                .query(&params)
                .bearer_auth(&key)
                .send()
                .await
                .map_err(|e| format!("Stripe : {e}"))?;
            let v = response_json(resp, "Stripe").await?;
            let items: Vec<Value> = v["data"].as_array().map(|a| a.iter().map(|c| json!({"id": c["id"], "name": c["name"], "email": c["email"], "created": c["created"]})).collect()).unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "stripe_list_payments" => {
            let row = choose(&rows, "stripe", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let key = secret_value_local(id, "apiKey").ok_or("Clé API Stripe manquante.")?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(10)
                .clamp(1, 100);
            let resp = http
                .get(format!(
                    "{}/v1/charges",
                    api_base(row, "https://api.stripe.com")
                ))
                .query(&[("limit", limit.to_string())])
                .bearer_auth(&key)
                .send()
                .await
                .map_err(|e| format!("Stripe : {e}"))?;
            let v = response_json(resp, "Stripe").await?;
            let items: Vec<Value> = v["data"].as_array().map(|a| a.iter().map(|c| json!({"id": c["id"], "amount": c["amount"], "currency": c["currency"], "status": c["status"], "paid": c["paid"], "created": c["created"], "description": c["description"], "customer": c["customer"]})).collect()).unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "paypal_transactions" => {
            let row = choose(&rows, "paypal", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let client_id = cfg_str(row, "clientId");
            let secret =
                secret_value_local(id, "clientSecret").ok_or("Client secret PayPal manquant.")?;
            let custom = cfg_str(row, "apiBase");
            let base = if !custom.is_empty() {
                custom.trim_end_matches('/').to_string()
            } else if cfg_str(row, "mode").eq_ignore_ascii_case("sandbox") {
                "https://api-m.sandbox.paypal.com".to_string()
            } else {
                "https://api-m.paypal.com".to_string()
            };
            let base = base.as_str();
            let token_resp = http
                .post(format!("{base}/v1/oauth2/token"))
                .basic_auth(&client_id, Some(&secret))
                .form(&[("grant_type", "client_credentials")])
                .send()
                .await
                .map_err(|e| format!("PayPal : {e}"))?;
            let tv = response_json(token_resp, "PayPal").await?;
            let access = tv["access_token"]
                .as_str()
                .ok_or("Jeton PayPal absent de la réponse.")?;
            let end = args
                .get("end_date")
                .and_then(|v| v.as_str())
                .map(String::from)
                .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string());
            let start = args
                .get("start_date")
                .and_then(|v| v.as_str())
                .map(String::from)
                .unwrap_or_else(|| {
                    (chrono::Utc::now() - chrono::Duration::days(30))
                        .format("%Y-%m-%dT%H:%M:%SZ")
                        .to_string()
                });
            let resp = http
                .get(format!("{base}/v1/reporting/transactions"))
                .query(&[
                    ("start_date", start.as_str()),
                    ("end_date", end.as_str()),
                    ("fields", "transaction_info"),
                ])
                .bearer_auth(access)
                .send()
                .await
                .map_err(|e| format!("PayPal : {e}"))?;
            let v = response_json(resp, "PayPal").await?;
            let items: Vec<Value> = v["transaction_details"].as_array().map(|a| a.iter().map(|t| json!({
                "id": t["transaction_info"]["transaction_id"], "status": t["transaction_info"]["transaction_status"], "amount": t["transaction_info"]["transaction_amount"], "date": t["transaction_info"]["transaction_initiation_date"], "subject": t["transaction_info"]["transaction_subject"]
            })).collect()).unwrap_or_default();
            Ok(json!({"items": items}))
        }
        "poppy_manifest" => {
            let row = choose(&rows, "poppy", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let base = cfg_str(row, "baseUrl").trim_end_matches('/').to_string();
            if base.is_empty() {
                return Err("URL Poppy manquante.".into());
            }
            let token = secret_value_local(id, "token");
            let mut last_err = String::new();
            for path in ["/.well-known/poppy.json", "/poppy.json"] {
                let url = format!("{base}{path}");
                let safe = match crate::net_guard::check_url(&url, allow_private).await {
                    Ok(u) => u,
                    Err(e) => {
                        last_err = e;
                        continue;
                    }
                };
                let mut req = http.get(safe);
                if let Some(tok) = token.as_deref() {
                    req = req.bearer_auth(tok);
                }
                if let Ok(resp) = req.send().await {
                    let status = resp.status();
                    let text = resp.text().await.unwrap_or_default();
                    if status.is_success() {
                        let manifest = serde_json::from_str::<Value>(&text)
                            .unwrap_or_else(|_| json!({"raw": truncate_chars(&text, 20_000)}));
                        return Ok(json!({"url": url, "manifest": manifest}));
                    }
                    last_err = format!("HTTP {}", status.as_u16());
                }
            }
            Err(format!("Manifeste Poppy introuvable : {last_err}"))
        }
        "poppy_call" => {
            let row = choose(&rows, "poppy", wanted)?;
            let id = row["id"].as_str().unwrap_or("");
            let base = cfg_str(row, "baseUrl").trim_end_matches('/').to_string();
            if base.is_empty() {
                return Err("URL Poppy manquante.".into());
            }
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if path.is_empty() {
                return Err("path Poppy manquant.".into());
            }
            let url = format!("{base}/{}", path.trim_start_matches('/'));
            let safe = crate::net_guard::check_url(&url, allow_private).await?;
            let token = secret_value_local(id, "token");
            let payload = args.get("payload").cloned().unwrap_or_else(|| json!({}));
            let mut req = http.post(safe).json(&payload);
            if let Some(tok) = token.as_deref() {
                req = req.bearer_auth(tok);
            }
            let resp = req.send().await.map_err(|e| format!("Poppy : {e}"))?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(format!(
                    "Poppy HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&text, 250)
                ));
            }
            let data = serde_json::from_str::<Value>(&text)
                .unwrap_or_else(|_| json!(truncate_chars(&text, 20_000)));
            Ok(json!({"status": status.as_u16(), "data": data}))
        }
        other => Err(format!("Outil de connecteur inconnu : {other}")),
    }
}

/// Parses a Meta WhatsApp Cloud webhook payload into (phoneNumberId, from, text) tuples.
pub fn parse_whatsapp_webhook(body: &Value) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    if let Some(entries) = body.get("entry").and_then(|e| e.as_array()) {
        for entry in entries {
            if let Some(changes) = entry.get("changes").and_then(|c| c.as_array()) {
                for change in changes {
                    let value = change.get("value").cloned().unwrap_or(Value::Null);
                    let phone_id = value
                        .pointer("/metadata/phone_number_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if phone_id.is_empty() {
                        continue;
                    }
                    if let Some(msgs) = value.get("messages").and_then(|m| m.as_array()) {
                        for m in msgs {
                            let from = m
                                .get("from")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            let text = m
                                .pointer("/text/body")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            if !from.is_empty() && !text.is_empty() {
                                out.push((phone_id.clone(), from, text));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// Extrait les notes vocales (audio) d'un webhook WhatsApp Cloud : (phoneNumberId, from, mediaId, mime).
pub fn parse_whatsapp_audio_webhook(body: &Value) -> Vec<(String, String, String, String)> {
    let mut out = Vec::new();
    if let Some(entries) = body.get("entry").and_then(|e| e.as_array()) {
        for entry in entries {
            if let Some(changes) = entry.get("changes").and_then(|c| c.as_array()) {
                for change in changes {
                    let value = change.get("value").cloned().unwrap_or(Value::Null);
                    let phone_id = value
                        .pointer("/metadata/phone_number_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if phone_id.is_empty() {
                        continue;
                    }
                    if let Some(msgs) = value.get("messages").and_then(|m| m.as_array()) {
                        for m in msgs {
                            let kind = m.get("type").and_then(|v| v.as_str()).unwrap_or("");
                            let from = m
                                .get("from")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            if from.is_empty() {
                                continue;
                            }
                            let audio = if kind == "audio" {
                                m.get("audio")
                            } else if kind == "voice" {
                                m.get("voice")
                            } else {
                                None
                            };
                            if let Some(a) = audio {
                                let media_id = a
                                    .get("id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let mime = a
                                    .get("mime_type")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("audio/ogg")
                                    .to_string();
                                if !media_id.is_empty() {
                                    out.push((phone_id.clone(), from.clone(), media_id, mime));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// Télécharge un média audio (chemin ou URL) et le transcrit localement avec whisper.cpp.
pub(crate) async fn transcribe_audio_bytes_local(
    store: &AgentStore,
    bytes: &[u8],
    ext: &str,
) -> Option<String> {
    let data_dir = store.path.parent()?;
    let dir = data_dir.join("voice");
    let _ = std::fs::create_dir_all(&dir);
    let token = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
    let clean_ext: String = ext
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect();
    let ext = if clean_ext.is_empty() {
        "ogg".to_string()
    } else {
        clean_ext
    };
    let raw = dir.join(format!("remote-{token}.{ext}"));
    let wav = dir.join(format!("remote-{token}.wav"));
    if std::fs::write(&raw, bytes).is_err() {
        return None;
    }
    let converted = tokio::process::Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(&raw)
        .args(["-ar", "16000", "-ac", "1"])
        .arg(&wav)
        .output()
        .await
        .map(|o| o.status.success())
        .unwrap_or(false)
        && wav.is_file();
    let target = if converted { &wav } else { &raw };
    let model = store.kv_get("voiceModelPath");
    let text = crate::voice::transcribe_file(target, data_dir, model.as_deref())
        .await
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let _ = std::fs::remove_file(&raw);
    let _ = std::fs::remove_file(&wav);
    text
}

/// Télécharge une note vocale WhatsApp via l'API Graph (worker isolé) et la transcrit localement.
pub async fn whatsapp_audio_transcribe_local(
    store: &AgentStore,
    connector_id: &str,
    media_id: &str,
) -> Result<String, String> {
    if !crate::worker::is_worker_context() {
        return Err("Transcription audio réservée au worker isolé.".into());
    }
    ensure_connector_unlocked(connector_id, "whatsapp")?;
    let token = secret_value_local(connector_id, "token")
        .filter(|s| !s.is_empty())
        .ok_or("Jeton WhatsApp manquant.")?;
    let http = client(60);
    let meta: Value = http
        .get(format!("https://graph.facebook.com/v20.0/{media_id}"))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("WhatsApp média : {e}"))?
        .json()
        .await
        .map_err(|e| format!("WhatsApp média JSON : {e}"))?;
    let url = meta
        .get("url")
        .and_then(|v| v.as_str())
        .ok_or("URL du média WhatsApp absente.")?;
    let resp = http
        .get(url)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("Téléchargement audio WhatsApp : {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Téléchargement audio WhatsApp HTTP {}",
            resp.status().as_u16()
        ));
    }
    let mime = meta
        .get("mime_type")
        .and_then(|v| v.as_str())
        .unwrap_or("audio/ogg");
    let ext = if mime.contains("mpeg") || mime.contains("mp3") {
        "mp3"
    } else if mime.contains("mp4") || mime.contains("m4a") {
        "m4a"
    } else if mime.contains("wav") {
        "wav"
    } else {
        "ogg"
    };
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Lecture audio WhatsApp : {e}"))?;
    if bytes.len() > 20_000_000 {
        return Err("Note vocale trop volumineuse.".into());
    }
    transcribe_audio_bytes_local(store, &bytes, ext)
        .await
        .ok_or_else(|| {
            "Transcription de la note vocale impossible (whisper/ffmpeg ou modèle manquant).".into()
        })
}

/// Builds a multipart/form-data body with text fields and one binary file part.
pub(crate) fn build_multipart_body(
    fields: &[(&str, &str)],
    file_field: &str,
    filename: &str,
    mime: &str,
    file_bytes: &[u8],
) -> (String, Vec<u8>) {
    let mut boundary = format!("----WroomBoundary{}", uuid::Uuid::new_v4().simple());
    while file_bytes
        .windows(boundary.len())
        .any(|w| w == boundary.as_bytes())
    {
        boundary = format!("----WroomBoundary{}", uuid::Uuid::new_v4().simple());
    }
    let clean_name: String = filename
        .chars()
        .map(|c| {
            if c == '"' || c == '\r' || c == '\n' {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut body: Vec<u8> = Vec::with_capacity(file_bytes.len() + 512);
    for (name, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{file_field}\"; filename=\"{clean_name}\"\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {mime}\r\n\r\n").as_bytes());
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (boundary, body)
}

/// Instagram Graph API: image post or Reels video (container + status polling + publish).
async fn instagram_publish_media_local(
    http: &reqwest::Client,
    row: &Value,
    media_kind: &str,
    media_url: &str,
    caption: &str,
) -> Result<Value, String> {
    let id = row.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let token = secret_value_local(id, "token").ok_or("Jeton Instagram manquant.")?;
    let ig_user = cfg_str(row, "igUserId");
    if !media_url.starts_with("http://") && !media_url.starts_with("https://") {
        return Err(if media_kind == "video" {
            "URL de vidéo publique http(s) requise pour publier sur Instagram.".into()
        } else {
            "URL d'image publique http(s) requise pour publier sur Instagram.".into()
        });
    }
    let ver = facebook_base(row);
    let base = graph_base(row);
    let mut form: Vec<(&str, &str)> = Vec::new();
    if media_kind == "video" {
        form.push(("media_type", "REELS"));
        form.push(("video_url", media_url));
    } else {
        form.push(("image_url", media_url));
    }
    form.push(("caption", caption));
    form.push(("access_token", token.as_str()));
    let resp = http
        .post(format!("{base}/{ver}/{ig_user}/media"))
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("Instagram : {e}"))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() || v.get("error").is_some() {
        return Err(format!(
            "Instagram HTTP {} : {}",
            status.as_u16(),
            truncate_chars(&v.to_string(), 250)
        ));
    }
    let creation_id = v["id"].as_str().unwrap_or("").to_string();
    if creation_id.is_empty() {
        return Err("Instagram n'a pas renvoyé d'identifiant de conteneur.".into());
    }
    if media_kind == "video" {
        let mut ready = false;
        for attempt in 0..60 {
            let resp = http
                .get(format!("{base}/{ver}/{creation_id}"))
                .query(&[
                    ("fields", "status_code,status"),
                    ("access_token", token.as_str()),
                ])
                .send()
                .await
                .map_err(|e| format!("Instagram : {e}"))?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() || v.get("error").is_some() {
                return Err(format!(
                    "Instagram HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 200)
                ));
            }
            match v["status_code"].as_str().unwrap_or("") {
                "FINISHED" => {
                    ready = true;
                    break;
                }
                "ERROR" | "EXPIRED" => {
                    let detail = v["status"].as_str().unwrap_or("");
                    return Err(format!(
                        "Instagram : traitement de la vidéo impossible ({detail})."
                    ));
                }
                _ => {
                    if attempt < 59 {
                        tokio::time::sleep(Duration::from_secs(3)).await;
                    }
                }
            }
        }
        if !ready {
            return Err("Instagram : délai dépassé pendant le traitement de la vidéo.".into());
        }
    }
    let resp2 = http
        .post(format!("{base}/{ver}/{ig_user}/media_publish"))
        .form(&[
            ("creation_id", creation_id.as_str()),
            ("access_token", token.as_str()),
        ])
        .send()
        .await
        .map_err(|e| format!("Instagram : {e}"))?;
    let status2 = resp2.status();
    let v2: Value = resp2.json().await.unwrap_or(Value::Null);
    if !status2.is_success() || v2.get("error").is_some() {
        return Err(format!(
            "Instagram HTTP {} : {}",
            status2.as_u16(),
            truncate_chars(&v2.to_string(), 250)
        ));
    }
    Ok(json!({"published": true, "mediaId": v2["id"], "creationId": creation_id}))
}

/// Facebook Page: uploads the local photo (`/photos`) or video (`/videos`) as multipart.
async fn facebook_publish_media_local(
    http: &reqwest::Client,
    row: &Value,
    media_kind: &str,
    path: &Path,
    filename: &str,
    mime: &str,
    caption: &str,
) -> Result<Value, String> {
    let id = row.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let token = secret_value_local(id, "token").ok_or("Jeton Facebook manquant.")?;
    let page = cfg_str(row, "pageId");
    if page.is_empty() {
        return Err("pageId manquant pour le connecteur Facebook.".into());
    }
    let ver = facebook_base(row);
    let base = graph_base(row);
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|e| format!("Lecture du média impossible : {e}"))?;
    let mut fields: Vec<(&str, &str)> = Vec::new();
    let caption_field = if media_kind == "video" {
        "description"
    } else {
        "message"
    };
    if !caption.is_empty() {
        fields.push((caption_field, caption));
    }
    fields.push(("access_token", token.as_str()));
    let (boundary, body) = build_multipart_body(&fields, "source", filename, mime, &bytes);
    let edge = if media_kind == "video" {
        "videos"
    } else {
        "photos"
    };
    let resp = http
        .post(format!("{base}/{ver}/{page}/{edge}"))
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Facebook : {e}"))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() || v.get("error").is_some() {
        return Err(format!(
            "Facebook HTTP {} : {}",
            status.as_u16(),
            truncate_chars(&v.to_string(), 250)
        ));
    }
    let media_id = v["id"].as_str().unwrap_or("").to_string();
    if media_id.is_empty() {
        return Err("Facebook n'a pas renvoyé d'identifiant de média.".into());
    }
    let post_id = v["post_id"].as_str().unwrap_or("").to_string();
    let permalink = if media_kind == "video" {
        format!("https://www.facebook.com/{page}/videos/{media_id}")
    } else if !post_id.is_empty() {
        format!("https://www.facebook.com/{post_id}")
    } else {
        String::new()
    };
    Ok(json!({
        "published": true,
        "mediaId": media_id,
        "postId": if post_id.is_empty() { Value::Null } else { json!(post_id) },
        "permalink": if permalink.is_empty() { Value::Null } else { json!(permalink) }
    }))
}

/// Worker RPC entry: publishes a Library asset (`network` = instagram | facebook).
pub(crate) async fn publish_asset_local(store: &AgentStore, req: &Value) -> Result<Value, String> {
    if crate::secrets::vault_locked() && crate::secrets::has_secret_prefix("connector:") {
        return Err(vault_locked_error());
    }
    if !crate::worker::is_worker_context() {
        return Err("Publication réservée au worker isolé.".into());
    }
    let network = req.get("network").and_then(|v| v.as_str()).unwrap_or("");
    let connector_id = req
        .get("connectorId")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let media_kind = req
        .get("mediaKind")
        .and_then(|v| v.as_str())
        .unwrap_or("image");
    let caption = req.get("caption").and_then(|v| v.as_str()).unwrap_or("");
    let rows = store.connectors_list(true)?;
    let allow_private = crate::net_guard::allow_private(store);
    let http = crate::net_guard::client(180, allow_private);
    match network {
        "instagram" => {
            let row = choose(
                &rows,
                "instagram",
                Some(connector_id).filter(|s| !s.is_empty()),
            )?;
            let media_url = req.get("mediaUrl").and_then(|v| v.as_str()).unwrap_or("");
            instagram_publish_media_local(&http, row, media_kind, media_url, caption).await
        }
        "facebook" => {
            let row = choose(
                &rows,
                "facebook",
                Some(connector_id).filter(|s| !s.is_empty()),
            )?;
            let path = req.get("path").and_then(|v| v.as_str()).unwrap_or("");
            if path.is_empty() {
                return Err("Chemin du média manquant.".into());
            }
            let file_name = req
                .get("fileName")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("media");
            let mime = req
                .get("mime")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("application/octet-stream");
            facebook_publish_media_local(
                &http,
                row,
                media_kind,
                Path::new(path),
                file_name,
                mime,
                caption,
            )
            .await
        }
        other => Err(format!("Réseau de publication inconnu : {other}")),
    }
}

/// Executes a connector tool in the isolated worker process.
pub async fn call_tool(
    store: &AgentStore,
    data_dir: &Path,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    let _ = store;
    crate::worker::call_tool(data_dir, name, args).await
}

/// Polls Telegram connectors inside the isolated worker process.
pub async fn telegram_poll(store: &AgentStore) -> Vec<(String, String, String)> {
    let data_dir = store.path.parent().unwrap_or_else(|| Path::new("."));
    crate::worker::telegram_poll(data_dir)
        .await
        .unwrap_or_default()
}

// ---------------------------------------------------------------- test

pub(crate) async fn test_local(id: &str, store: &AgentStore) -> Result<Value, String> {
    if !crate::worker::is_worker_context() {
        return Err("Test de connecteur réservé au worker isolé.".into());
    }
    let row = store.connector_get(id).ok_or("Connecteur introuvable")?;
    let kind = row["kind"].as_str().unwrap_or("").to_string();
    ensure_connector_unlocked(id, &kind)?;
    let allow_private = crate::net_guard::allow_private(store);
    let http = crate::net_guard::client(15, allow_private);
    let result: Result<String, String> = match kind.as_str() {
        "telegram" => {
            let token = secret_value_local(id, "token").ok_or("Jeton manquant")?;
            let resp = http
                .get(format!("https://api.telegram.org/bot{token}/getMe"))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if v["ok"].as_bool() == Some(true) {
                Ok(format!(
                    "Bot @{}",
                    v["result"]["username"].as_str().unwrap_or("telegram")
                ))
            } else {
                Err(truncate_chars(&v.to_string(), 160))
            }
        }
        "discord" | "slack" | "webhook" => {
            let url = cfg_str(&row, "webhookUrl");
            let url = if url.is_empty() {
                cfg_str(&row, "url")
            } else {
                url
            };
            crate::net_guard::check_url(&url, allow_private)
                .await
                .map(|_| "URL de webhook valide".to_string())
        }
        "github" => {
            let token = secret_value_local(id, "token").ok_or("Jeton manquant")?;
            let resp = http
                .get("https://api.github.com/user")
                .header("User-Agent", "Wroom")
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if status.is_success() {
                Ok(format!(
                    "Connecté : {}",
                    v["login"].as_str().unwrap_or("GitHub")
                ))
            } else {
                Err(format!("GitHub HTTP {}", status.as_u16()))
            }
        }
        "notion" => {
            let token = secret_value_local(id, "token").ok_or("Jeton manquant")?;
            let resp = http
                .get("https://api.notion.com/v1/users/me")
                .header("Authorization", format!("Bearer {token}"))
                .header("Notion-Version", "2022-06-28")
                .send()
                .await
                .map_err(|e| e.to_string())?;
            let status = resp.status();
            if status.is_success() {
                Ok("Intégration Notion connectée".into())
            } else {
                Err(format!("Notion HTTP {}", status.as_u16()))
            }
        }
        "rss" => {
            let url = crate::net_guard::check_url(&cfg_str(&row, "url"), allow_private).await?;
            let resp = http.get(url).send().await.map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("Flux HTTP {}", resp.status().as_u16()));
            }
            let text = resp.text().await.unwrap_or_default();
            let items = parse_feed(&text, 50);
            Ok(format!("{} élément(s) détecté(s)", items.len()))
        }
        "metaAds" => {
            let token = secret_value_local(id, "token").ok_or("Jeton manquant")?;
            let acct = meta_ad_account(&row);
            let ver = facebook_base(&row);
            let resp = http
                .get(format!("https://graph.facebook.com/{ver}/{acct}"))
                .query(&[
                    ("fields", "id,name,account_status,currency"),
                    ("access_token", token.as_str()),
                ])
                .send()
                .await
                .map_err(|e| e.to_string())?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if status.is_success() && v.get("name").is_some() {
                Ok(format!(
                    "Compte Meta Ads connecté : {}",
                    v["name"].as_str().unwrap_or(&acct)
                ))
            } else {
                Err(format!(
                    "Meta Ads HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 160)
                ))
            }
        }
        "facebook" => {
            let token = secret_value_local(id, "token").ok_or("Jeton manquant")?;
            let page = cfg_str(&row, "pageId");
            let ver = facebook_base(&row);
            let resp = http
                .get(format!("https://graph.facebook.com/{ver}/{page}"))
                .query(&[("fields", "id,name"), ("access_token", token.as_str())])
                .send()
                .await
                .map_err(|e| e.to_string())?;
            let status = resp.status();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if status.is_success() && v.get("name").is_some() {
                Ok(format!(
                    "Page Facebook connectée : {}",
                    v["name"].as_str().unwrap_or("")
                ))
            } else {
                Err(format!(
                    "Facebook HTTP {} : {}",
                    status.as_u16(),
                    truncate_chars(&v.to_string(), 160)
                ))
            }
        }
        "hubspot" => {
            let token = secret_value_local(id, "token").ok_or("Jeton manquant")?;
            let resp = http
                .get("https://api.hubapi.com/crm/v3/objects/contacts?limit=1")
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if resp.status().is_success() {
                Ok("HubSpot CRM connecté".into())
            } else {
                Err(format!("HubSpot HTTP {}", resp.status().as_u16()))
            }
        }
        "xero" => {
            let token = xero_access_token(&row)
                .await
                .ok_or("Jeton Xero indisponible")?;
            let tenant = cfg_str(&row, "tenantId");
            let base = {
                let b = cfg_str(&row, "apiBase");
                if b.is_empty() {
                    "https://api.xero.com/api.xro/2.0".to_string()
                } else {
                    b
                }
            };
            let resp = http
                .get(format!("{}/Organisation", base.trim_end_matches('/')))
                .header("Xero-tenant-id", &tenant)
                .header("Accept", "application/json")
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if resp.status().is_success() {
                Ok("Xero connecté".into())
            } else {
                Err(format!("Xero HTTP {}", resp.status().as_u16()))
            }
        }
        "vm" => {
            let out = run_ssh(
                store.path.parent().unwrap_or(Path::new(".")),
                &row,
                "echo ok",
                None,
                20,
            )
            .await?;
            if out.trim() == "ok" {
                Ok("Connexion SSH réussie".into())
            } else {
                Err("Réponse SSH inattendue".into())
            }
        }
        "calendar" => {
            let id = row["id"].as_str().unwrap_or("");
            if cfg_str(&row, "authMode").eq_ignore_ascii_case("microsoft")
                || cfg_str(&row, "oauthProvider").eq_ignore_ascii_case("microsoft")
            {
                return match google_access_token(&row).await {
                    Some(_) => Ok("Microsoft Calendar OAuth2 connecté".into()),
                    None => Err("Jeton Microsoft Calendar indisponible".into()),
                };
            }
            if cfg_str(&row, "authMode").eq_ignore_ascii_case("oauth2")
                || secret_value_local(id, "oauthRefreshToken").is_some()
            {
                return match google_access_token(&row).await {
                    Some(_) => Ok("Google Calendar OAuth2 connecté".into()),
                    None => Err("Jeton Google Calendar indisponible".into()),
                };
            }
            if !cfg_str(&row, "caldavUrl").is_empty() {
                return Ok("Calendrier CalDAV configuré".into());
            }
            let url = cfg_str(&row, "icsUrl");
            if url.is_empty() {
                Ok("Calendrier local prêt".into())
            } else {
                let safe = crate::net_guard::check_url(&url, allow_private).await?;
                let resp = http.get(safe).send().await.map_err(|e| e.to_string())?;
                if !resp.status().is_success() {
                    return Err(format!("Flux ICS HTTP {}", resp.status().as_u16()));
                }
                let text = resp.text().await.unwrap_or_default();
                Ok(format!(
                    "{} événement(s) dans le flux ICS",
                    ics_parse_events(&text).len()
                ))
            }
        }
        "email" => {
            if !binary_available("python3") {
                Err("python3 manquant".into())
            } else if cfg_str(&row, "imapHost").is_empty() || cfg_str(&row, "smtpHost").is_empty() {
                Err("Serveurs IMAP et SMTP requis".into())
            } else if cfg_str(&row, "authMode").eq_ignore_ascii_case("oauth2") {
                if secret_value_local(id, "oauthRefreshToken").is_none()
                    || secret_value_local(id, "oauthClientSecret").is_none()
                    || cfg_str(&row, "oauthClientId").is_empty()
                {
                    Err(
                        "Paramètres OAuth2 incomplets (client_id, client_secret, refresh_token)"
                            .into(),
                    )
                } else {
                    match email_action(&row, "test", json!({})).await {
                        Ok(_) => Ok("Connexion IMAP OAuth2 réussie".into()),
                        Err(e) => Err(e),
                    }
                }
            } else if secret_value_local(id, "password").is_none() {
                Err("Mot de passe manquant".into())
            } else {
                match email_action(&row, "test", json!({})).await {
                    Ok(_) => Ok("Connexion IMAP réussie".into()),
                    Err(e) => Err(e),
                }
            }
        }
        "whatsapp" => {
            let _ = secret_value_local(id, "token").ok_or("Jeton manquant")?;
            if cfg_str(&row, "phoneNumberId").is_empty() {
                Err("phoneNumberId manquant".into())
            } else {
                Ok("Configuration WhatsApp Cloud complète".into())
            }
        }
        "instagram" => {
            let token = secret_value_local(id, "token").ok_or("Jeton manquant")?;
            let ig_user = cfg_str(&row, "igUserId");
            if ig_user.is_empty() {
                Err("igUserId manquant".into())
            } else {
                let resp = http
                    .get(format!("https://graph.facebook.com/v20.0/{ig_user}"))
                    .query(&[("fields", "username"), ("access_token", token.as_str())])
                    .send()
                    .await
                    .map_err(|e| e.to_string())?;
                let status = resp.status();
                let v: Value = resp.json().await.unwrap_or(Value::Null);
                if status.is_success() && v.get("username").is_some() {
                    Ok(format!(
                        "Connecté : @{}",
                        v["username"].as_str().unwrap_or("instagram")
                    ))
                } else {
                    Err(format!(
                        "Instagram HTTP {} : {}",
                        status.as_u16(),
                        truncate_chars(&v.to_string(), 160)
                    ))
                }
            }
        }
        "customHttp" => {
            let raw = cfg_str(&row, "toolsJson");
            if !raw.trim().is_empty() && serde_json::from_str::<Value>(&raw).is_err() {
                Err("toolsJson invalide : un tableau JSON d'outils est attendu.".into())
            } else {
                let tools = custom_tools(&row);
                let base = cfg_str(&row, "baseUrl");
                if base.is_empty() {
                    Err("URL de base manquante".into())
                } else {
                    let safe = crate::net_guard::check_url(&base, allow_private).await?;
                    let mut req = http.get(safe);
                    if let Some((header, value)) = custom_auth_header(&row) {
                        let hname = reqwest::header::HeaderName::from_bytes(header.as_bytes())
                            .map_err(|_| "En-tête d'authentification invalide".to_string())?;
                        req = req.header(hname, value);
                    }
                    let resp = req
                        .send()
                        .await
                        .map_err(|e| format!("Connexion impossible : {e}"))?;
                    let status = resp.status();
                    if status.as_u16() == 401 || status.as_u16() == 403 {
                        Err(format!(
                            "Authentification refusée (HTTP {})",
                            status.as_u16()
                        ))
                    } else if status.is_server_error() {
                        Err(format!("API en erreur (HTTP {})", status.as_u16()))
                    } else {
                        Ok(format!(
                            "API joignable (HTTP {}, {} outil(s) défini(s))",
                            status.as_u16(),
                            tools.len()
                        ))
                    }
                }
            }
        }
        other => Err(format!("Type inconnu : {other}")),
    };
    store.connector_set_check(id, result.as_ref().err().map(|s| s.as_str()));
    result.map(|msg| json!({"ok": true, "message": msg}))
}

/// Tests a connector in the isolated worker process.
pub async fn test(id: &str, store: &AgentStore) -> Result<Value, String> {
    let data_dir = store.path.parent().unwrap_or_else(|| Path::new("."));
    crate::worker::test_connector(data_dir, id).await
}

// ---------------------------------------------------------------- telegram polling

pub(crate) async fn telegram_poll_local(store: &AgentStore) -> Vec<(String, String, String)> {
    if !crate::worker::is_worker_context() {
        return Vec::new();
    }
    // Returns (connector_id, chat_id, text) for new allowed messages.
    let rows = store.connectors_list(true).unwrap_or_default();
    let mut out = Vec::new();
    let http = client(10);
    for row in rows
        .iter()
        .filter(|r| r.get("kind").and_then(|k| k.as_str()) == Some("telegram"))
    {
        if !cfg_bool(row, "polling", true) {
            continue;
        }
        let id = row["id"].as_str().unwrap_or("").to_string();
        let Some(token) = secret_value_local(&id, "token") else {
            continue;
        };
        let key = format!("telegramOffset:{id}");
        let offset: i64 = store.kv_get(&key).and_then(|v| v.parse().ok()).unwrap_or(0);
        let url = format!("https://api.telegram.org/bot{token}/getUpdates");
        let Ok(resp) = http
            .get(&url)
            .query(&[("offset", offset.to_string()), ("timeout", "0".to_string())])
            .send()
            .await
        else {
            continue;
        };
        let Ok(v) = resp.json::<Value>().await else {
            continue;
        };
        if v["ok"].as_bool() != Some(true) {
            continue;
        }
        let allowed: Vec<String> = cfg_str(row, "chatIds")
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let mut next_offset = offset;
        if let Some(updates) = v["result"].as_array() {
            for u in updates {
                if let Some(uid) = u["update_id"].as_i64() {
                    next_offset = next_offset.max(uid + 1);
                }
                let Some(msg) = u.get("message") else {
                    continue;
                };
                let chat = msg["chat"]["id"]
                    .as_i64()
                    .map(|n| n.to_string())
                    .unwrap_or_default();
                let mut text = msg
                    .get("text")
                    .and_then(|t| t.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if chat.is_empty() {
                    continue;
                }
                if !allowed.is_empty() && !allowed.iter().any(|a| a == &chat || a == "*") {
                    continue;
                }
                if text.is_empty() {
                    let audio = msg.get("voice").or_else(|| msg.get("audio")).cloned();
                    if let Some(a) = audio {
                        if let Some(file_id) = a.get("file_id").and_then(|v| v.as_str()) {
                            let get_file = format!("https://api.telegram.org/bot{token}/getFile");
                            if let Ok(fr) = http
                                .get(&get_file)
                                .query(&[("file_id", file_id)])
                                .send()
                                .await
                            {
                                if let Ok(fv) = fr.json::<Value>().await {
                                    if let Some(fp) =
                                        fv.pointer("/result/file_path").and_then(|v| v.as_str())
                                    {
                                        let file_url = format!(
                                            "https://api.telegram.org/file/bot{token}/{fp}"
                                        );
                                        if let Ok(ar) = http.get(&file_url).send().await {
                                            let status_ok = ar.status().is_success();
                                            if status_ok {
                                                if let Ok(bytes) = ar.bytes().await {
                                                    if bytes.len() <= 20_000_000 {
                                                        let ext =
                                                            fp.rsplit('.').next().unwrap_or("ogg");
                                                        if let Some(tr) =
                                                            transcribe_audio_bytes_local(
                                                                store, &bytes, ext,
                                                            )
                                                            .await
                                                        {
                                                            text = tr;
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if text.is_empty() {
                    continue;
                }
                out.push((id.clone(), chat, text));
            }
        }
        if next_offset != offset {
            let _ = store.kv_set(&key, &next_offset.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rss_and_atom_feeds() {
        let rss = r#"<rss><channel><item><title>Bonjour</title><link>https://example.com/1</link><description><![CDATA[<p>Résumé &amp; plus</p>]]></description><pubDate>Mon, 29 Dec 2026</pubDate><guid>g1</guid></item><item><title>Deux</title><link>https://example.com/2</link></item></channel></rss>"#;
        let items = parse_feed(rss, 10);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["title"], "Bonjour");
        assert_eq!(items[0]["link"], "https://example.com/1");
        assert!(items[0]["summary"].as_str().unwrap().contains("Résumé"));
        let atom = r#"<feed><entry><title>Atom titre</title><link href="https://example.org/a"/><summary>Texte</summary><id>tag:a</id></entry></feed>"#;
        let items = parse_feed(atom, 10);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["title"], "Atom titre");
        assert_eq!(items[0]["link"], "https://example.org/a");
    }

    #[test]
    fn parses_ics_events() {
        let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:1\r\nDTSTART:20261230T140000\r\nDTEND:20261230T150000\r\nSUMMARY:Réunion\r\nDESCRIPTION:Point \r\n équipe\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let ev = ics_parse_events(ics);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0]["summary"], "Réunion");
        assert_eq!(ev[0]["start"], "20261230T140000");
        assert_eq!(ev[0]["description"], "Point équipe");
    }

    #[test]
    fn parses_ics_dates_and_rejects_invalid() {
        assert_eq!(ics_to_ms("20261230T140000Z"), ics_to_ms("20261230T140000"));
        assert!(ics_to_ms("20261230T140000Z").is_some());
        assert!(ics_to_ms("20261230").is_some());
        assert!(ics_to_ms("n/a").is_none());
    }

    #[tokio::test]
    async fn required_connector_fields_are_validated() {
        let base = std::env::temp_dir().join(format!(
            "wroom-con-test-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let store = AgentStore::new(&base);
        store.init().unwrap();
        let err = save_connector(
            &store,
            &serde_json::json!({"kind": "webhook", "label": "Test", "config": {}}),
        )
        .await
        .unwrap_err();
        assert!(err.contains("Champ requis manquant"), "{err}");
        let err = save_connector(
            &store,
            &serde_json::json!({"kind": "rss", "label": "Flux", "config": {}}),
        )
        .await
        .unwrap_err();
        assert!(err.contains("Champ requis manquant"), "{err}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parses_whatsapp_audio_webhook() {
        let body = json!({
            "entry": [{"changes": [{"value": {
                "metadata": {"phone_number_id": "123"},
                "messages": [
                    {"from": "33600", "type": "audio", "audio": {"id": "m1", "mime_type": "audio/ogg; codecs=opus"}},
                    {"from": "33601", "type": "text", "text": {"body": "bonjour"}}
                ]
            }}]}]
        });
        let audio = parse_whatsapp_audio_webhook(&body);
        assert_eq!(audio.len(), 1);
        assert_eq!(audio[0].0, "123");
        assert_eq!(audio[0].1, "33600");
        assert_eq!(audio[0].2, "m1");
        assert!(audio[0].3.contains("ogg"));
        let texts = parse_whatsapp_webhook(&body);
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0].2, "bonjour");
    }

    #[test]
    fn parses_whatsapp_cloud_webhook() {
        let body = json!({"entry":[{"changes":[{"value":{"metadata":{"phone_number_id":"123456"},"messages":[{"from":"33612345678","text":{"body":"Bonjour Wroom"}}]}}]}]});
        let msgs = parse_whatsapp_webhook(&body);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].0, "123456");
        assert_eq!(msgs[0].1, "33612345678");
        assert_eq!(msgs[0].2, "Bonjour Wroom");
        assert!(parse_whatsapp_webhook(&json!({})).is_empty());
    }

    #[test]
    fn removes_ics_event_by_uid() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Un\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Deux\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let (out, removed) = ics_remove_event(ics, "a");
        assert!(removed);
        assert!(!out.contains("SUMMARY:Un"));
        assert!(out.contains("SUMMARY:Deux"));
        let (_, removed2) = ics_remove_event(&out, "zzz");
        assert!(!removed2);
    }

    #[tokio::test]
    async fn webhook_post_reaches_local_server() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let base = std::env::temp_dir().join(format!(
            "wroom-con-webhook-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let store = AgentStore::new(&base);
        store.init().unwrap();
        store.kv_set("allowPrivateNetwork", "true").unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            if let Ok((mut s, _)) = listener.accept().await {
                let mut buf = vec![0u8; 4096];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&buf[..n]).to_string());
                let _ = s
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                    )
                    .await;
            }
        });
        let conn = save_connector(&store, &json!({"kind": "webhook", "label": "Mock", "config": {"url": format!("http://127.0.0.1:{port}/hook")}, "enabled": true})).await.unwrap();
        let id = conn["id"].as_str().unwrap();
        let res = call_tool(
            &store,
            &base,
            "webhook_post",
            &json!({"connector": id, "text": "bonjour"}),
        )
        .await
        .unwrap();
        assert_eq!(res["sent"], true);
        let req = tokio::time::timeout(std::time::Duration::from_secs(3), rx)
            .await
            .unwrap()
            .unwrap();
        assert!(req.contains("POST /hook"));
        assert!(req.to_lowercase().contains("bonjour"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn filters_sensitive_codes_and_reset_links_in_email_body() {
        let body = "Bonjour,\nVotre code de vérification est 482913.\nCliquez ici: https://example.com/reset?token=abc\nBonne journée.";
        let (filtered, changed) = filter_sensitive_email_body(body);
        assert!(changed);
        assert!(!filtered.contains("482913"));
        assert!(!filtered.contains("https://example.com/reset"));
        assert!(filtered.contains("Bonne journée."));
        assert!(filtered.contains("Contenu sensible filtré"));
        let (normal, changed2) = filter_sensitive_email_body("Résumé de réunion : budget validé.");
        assert!(!changed2);
        assert_eq!(normal, "Résumé de réunion : budget validé.");
    }

    #[test]
    fn imports_openapi_operations_to_custom_tools() {
        let spec = json!({
            "openapi": "3.0.0",
            "servers": [{"url": "https://api.example.test/v1/"}],
            "paths": {
                "/tickets/{id}": {
                    "get": {
                        "operationId": "getTicket",
                        "summary": "Lire un ticket",
                        "parameters": [
                            {"name": "id", "in": "path", "required": true, "schema": {"type": "string"}},
                            {"name": "expand", "in": "query", "schema": {"type": "string"}}
                        ]
                    },
                    "post": {
                        "operationId": "updateTicket",
                        "summary": "Mettre à jour un ticket",
                        "parameters": [{"name": "id", "in": "path", "required": true, "schema": {"type": "string"}}],
                        "requestBody": {"content": {"application/json": {"schema": {
                            "type": "object",
                            "required": ["status"],
                            "properties": {"status": {"type": "string", "description": "nouveau statut"}}
                        }}}}
                    }
                }
            }
        });
        let (base, tools_json, count) = openapi_to_custom_tools(&spec).unwrap();
        assert_eq!(base, "https://api.example.test/v1");
        assert_eq!(count, 2);
        let tools: Vec<Value> = serde_json::from_str(&tools_json).unwrap();
        let get = tools.iter().find(|t| t["name"] == "getTicket").unwrap();
        assert_eq!(get["method"], "GET");
        assert_eq!(get["params"]["id"]["in"], "path");
        assert_eq!(get["params"]["expand"]["in"], "query");
        let post = tools.iter().find(|t| t["name"] == "updateTicket").unwrap();
        assert_eq!(post["params"]["status"]["in"], "body");
        assert_eq!(post["params"]["status"]["required"], true);
    }

    #[test]
    fn schema_lists_all_connectors_and_secret_fields() {
        let kinds: Vec<String> = kind_schema()
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k["kind"].as_str().unwrap().to_string())
            .collect();
        for k in [
            "telegram",
            "discord",
            "slack",
            "webhook",
            "github",
            "notion",
            "rss",
            "calendar",
            "email",
            "whatsapp",
            "instagram",
            "metaAds",
            "facebook",
            "hubspot",
            "xero",
            "customHttp",
            "googleDrive",
            "dropbox",
            "stripe",
            "paypal",
            "poppy",
            "vm",
        ] {
            assert!(kinds.iter().any(|x| x == k), "missing {k}");
        }
        assert_eq!(secret_fields("discord"), &["botToken"]);
        assert_eq!(
            secret_fields("slack"),
            &["botToken", "signingSecret", "appToken"]
        );
        assert_eq!(
            secret_fields("googleDrive"),
            &["oauthClientSecret", "oauthRefreshToken"]
        );
        assert_eq!(secret_fields("dropbox"), &["token"]);
        assert_eq!(secret_fields("stripe"), &["apiKey"]);
        assert_eq!(secret_fields("paypal"), &["clientSecret"]);
        assert_eq!(secret_fields("poppy"), &["token"]);
        for tool in [
            "slack_read_messages",
            "discord_read_messages",
            "gmail_list",
            "outlook_list",
            "gmail_labels",
            "gmail_draft_send",
            "outlook_folders",
            "outlook_draft_create",
            "drive_upload",
            "dropbox_download",
            "stripe_list_payments",
            "paypal_transactions",
            "poppy_manifest",
            "poppy_call",
        ] {
            assert!(is_connector_tool(tool), "missing tool {tool}");
        }
        assert_eq!(
            secret_fields("email"),
            &["password", "oauthClientSecret", "oauthRefreshToken"]
        );
        assert_eq!(secret_fields("github"), &["token"]);
        assert!(is_connector_tool("email_send"));
        assert!(is_connector_tool("meta_ads_insights"));
        assert!(is_connector_tool("hubspot_contacts_search"));
        assert!(is_connector_tool("xero_invoices_list"));
        assert!(is_connector_tool("facebook_page_post"));
        assert_eq!(secret_fields("metaAds"), &["token"]);
        assert_eq!(secret_fields("xero"), &["clientSecret", "refreshToken"]);
        assert_eq!(secret_fields("customHttp"), &["token"]);
        let row = json!({"id": "con_x", "kind": "customHttp", "config": {
            "baseUrl": "https://api.example.test/v1",
            "toolsJson": "[{\"name\":\"Lister les tickets\",\"method\":\"GET\",\"path\":\"/tickets\",\"params\":{\"q\":{\"in\":\"query\",\"required\":true},\"limit\":{\"in\":\"query\",\"type\":\"number\"}}}]"
        }});
        let defs = custom_tool_defs(&row);
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0]["name"], "custom_lister_les_tickets");
        assert_eq!(defs[0]["inputSchema"]["required"][0], "q");
        let (method, url, query, body) = custom_tool_execute_prepare(
            &row,
            &custom_tools(&row)[0],
            &json!({"q": "bug", "limit": 5}),
        )
        .unwrap();
        assert_eq!(method, "GET");
        assert_eq!(url, "https://api.example.test/v1/tickets");
        assert_eq!(
            query,
            vec![
                ("limit".to_string(), "5".to_string()),
                ("q".to_string(), "bug".to_string())
            ]
        );
        assert!(body.as_object().unwrap().is_empty());
        assert!(!is_connector_tool("read_file"));
    }
    #[tokio::test]
    async fn mocked_connectors_integration_gmail_outlook_slack_discord_stripe_dropbox_paypal_poppy()
    {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 16384];
                    let mut n = 0usize;
                    loop {
                        match s.read(&mut buf[n..]).await {
                            Ok(0) | Err(_) => break,
                            Ok(k) => {
                                n += k;
                                if n >= 4 && buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                                    break;
                                }
                                if n == buf.len() {
                                    break;
                                }
                            }
                        }
                    }
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let first = text.lines().next().unwrap_or("");
                    let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
                    let (status, body) = if path.contains("/token") {
                        ("200 OK", r#"{"access_token":"tok-mock","expires_in":3600,"token_type":"Bearer"}"#.to_string())
                    } else if path.contains("/gmail/v1/users/me/labels") {
                        ("200 OK", r#"{"labels":[{"id":"INBOX","name":"INBOX","type":"system","messagesTotal":3,"messagesUnread":1}]}"#.to_string())
                    } else if path.contains("/gmail/v1/users/me/messages/m1") {
                        ("200 OK", r#"{"id":"m1","snippet":"bonjour","payload":{"headers":[{"name":"From","value":"a@b.c"},{"name":"Subject","value":"Test"}]}}"#.to_string())
                    } else if path.contains("/gmail/v1/users/me/messages") {
                        ("200 OK", r#"{"messages":[{"id":"m1"}]}"#.to_string())
                    } else if path.contains("/mailFolders/inbox/messages") {
                        ("200 OK", r#"{"value":[{"id":"om1","subject":"Hello","from":{"emailAddress":{"address":"x@y.z"}},"receivedDateTime":"2026-01-01T00:00:00Z","bodyPreview":"aperçu","isRead":false}]}"#.to_string())
                    } else if path.contains("/mailFolders") {
                        ("200 OK", r#"{"value":[{"id":"inbox","displayName":"Boîte de réception","totalItemCount":5,"unreadItemCount":2}]}"#.to_string())
                    } else if path.contains("/v1/customers") {
                        ("200 OK", r#"{"data":[{"id":"cus_1","name":"Alice","email":"a@b.c","created":1}]}"#.to_string())
                    } else if path.contains("/v1/charges") {
                        ("200 OK", r#"{"data":[{"id":"ch_1","amount":1200,"currency":"eur","status":"succeeded","paid":true,"created":1,"description":"Test","customer":"cus_1"}]}"#.to_string())
                    } else if path.contains("/2/files/list_folder") {
                        ("200 OK", r#"{"entries":[{"name":"doc.txt",".tag":"file","path_display":"/doc.txt","size":12,"server_modified":"2026-01-01","id":"id:1"}],"cursor":"c"}"#.to_string())
                    } else if path.contains("/v1/oauth2/token") {
                        ("200 OK", r#"{"access_token":"pp-token"}"#.to_string())
                    } else if path.contains("/v1/reporting/transactions") {
                        ("200 OK", r#"{"transaction_details":[{"transaction_info":{"transaction_id":"T1","transaction_status":"S","transaction_amount":{"value":"12.00","currency_code":"EUR"},"transaction_initiation_date":"2026-01-01","transaction_subject":"Test"}}]}"#.to_string())
                    } else if path.contains("/api/conversations.history") {
                        ("200 OK", r#"{"ok":true,"messages":[{"ts":"1.1","user":"U1","text":"Salut Slack"}]}"#.to_string())
                    } else if path.contains("/channels/C1/messages") {
                        ("200 OK", r#"[{"id":"m1","content":"Salut Discord","author":{"username":"bob"},"timestamp":"2026-01-01"}]"#.to_string())
                    } else if path.contains("/.well-known/poppy.json") {
                        (
                            "200 OK",
                            r#"{"name":"poppy-mock","tools":[{"name":"hello"}]}"#.to_string(),
                        )
                    } else if path.contains("/tools/hello") {
                        ("200 OK", r#"{"echo":true}"#.to_string())
                    } else {
                        ("404 Not Found", r#"{"error":"not found"}"#.to_string())
                    };
                    let resp = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    let _ = s.write_all(resp.as_bytes()).await;
                });
            }
        });
        let dir = std::env::temp_dir().join(format!(
            "wroom-conn-mock-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let store = AgentStore::new(&dir);
        store.init().unwrap();
        store.kv_set("allowPrivateNetwork", "true").unwrap();
        // Slack / Discord bot APIs
        store
            .connector_save(
                Some("con_slack"),
                "slack",
                "Slack mock",
                &json!({"apiBase": base, "channel": "C1"}),
                true,
            )
            .unwrap();
        set_test_secret("con_slack", "botToken", "xoxb-test");
        store
            .connector_save(
                Some("con_discord"),
                "discord",
                "Discord mock",
                &json!({"apiBase": format!("{base}/api/v10"), "channelId": "C1"}),
                true,
            )
            .unwrap();
        set_test_secret("con_discord", "botToken", "discord-bot-token");
        // Email connector for Gmail/Outlook
        store.connector_save(Some("con_mail"), "email", "Mail mock", &json!({
            "address": "me@example.test", "oauthClientId": "cid", "oauthTokenEndpoint": format!("{base}/token"),
            "apiBase": base, "authMode": "oauth2"
        }), true).unwrap();
        set_test_secret("con_mail", "oauthRefreshToken", "refresh");
        set_test_secret("con_mail", "oauthClientSecret", "secret");
        store
            .connector_save(
                Some("con_stripe"),
                "stripe",
                "Stripe mock",
                &json!({"apiBase": base}),
                true,
            )
            .unwrap();
        set_test_secret("con_stripe", "apiKey", "sk_test");
        store
            .connector_save(
                Some("con_dropbox"),
                "dropbox",
                "Dropbox mock",
                &json!({"apiBase": base}),
                true,
            )
            .unwrap();
        set_test_secret("con_dropbox", "token", "dbx-token");
        store
            .connector_save(
                Some("con_paypal"),
                "paypal",
                "PayPal mock",
                &json!({"apiBase": base, "clientId": "ppid"}),
                true,
            )
            .unwrap();
        set_test_secret("con_paypal", "clientSecret", "ppsecret");
        store
            .connector_save(
                Some("con_poppy"),
                "poppy",
                "Poppy mock",
                &json!({"baseUrl": base}),
                true,
            )
            .unwrap();
        let dir_path = dir.as_path();

        let slack = call_tool_local(
            &store,
            dir_path,
            "slack_read_messages",
            &json!({"connector": "con_slack"}),
        )
        .await
        .unwrap();
        assert_eq!(slack["items"][0]["text"], "Salut Slack");
        let discord = call_tool_local(
            &store,
            dir_path,
            "discord_read_messages",
            &json!({"connector": "con_discord"}),
        )
        .await
        .unwrap();
        assert_eq!(discord["items"][0]["content"], "Salut Discord");
        let labels = call_tool_local(
            &store,
            dir_path,
            "gmail_labels",
            &json!({"connector": "con_mail"}),
        )
        .await
        .unwrap();
        assert_eq!(labels["items"][0]["name"], "INBOX");
        let folders = call_tool_local(
            &store,
            dir_path,
            "outlook_folders",
            &json!({"connector": "con_mail"}),
        )
        .await
        .unwrap();
        assert_eq!(folders["items"][0]["name"], "Boîte de réception");
        let customers = call_tool_local(
            &store,
            dir_path,
            "stripe_list_customers",
            &json!({"connector": "con_stripe"}),
        )
        .await
        .unwrap();
        assert_eq!(customers["items"][0]["email"], "a@b.c");
        let payments = call_tool_local(
            &store,
            dir_path,
            "stripe_list_payments",
            &json!({"connector": "con_stripe"}),
        )
        .await
        .unwrap();
        assert_eq!(payments["items"][0]["amount"], 1200);
        let dropbox = call_tool_local(
            &store,
            dir_path,
            "dropbox_list",
            &json!({"connector": "con_dropbox"}),
        )
        .await
        .unwrap();
        assert_eq!(dropbox["items"][0]["name"], "doc.txt");
        let paypal = call_tool_local(
            &store,
            dir_path,
            "paypal_transactions",
            &json!({"connector": "con_paypal"}),
        )
        .await
        .unwrap();
        assert_eq!(paypal["items"][0]["id"], "T1");
        let manifest = call_tool_local(
            &store,
            dir_path,
            "poppy_manifest",
            &json!({"connector": "con_poppy"}),
        )
        .await
        .unwrap();
        assert_eq!(manifest["manifest"]["name"], "poppy-mock");
        let called = call_tool_local(
            &store,
            dir_path,
            "poppy_call",
            &json!({"connector": "con_poppy", "path": "/tools/hello", "payload": {"x": 1}}),
        )
        .await
        .unwrap();
        assert_eq!(called["data"]["echo"], true);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn multipart_body_has_fields_and_binary_part() {
        let (boundary, body) = build_multipart_body(
            &[("message", "Bonjour"), ("access_token", "tok")],
            "source",
            "photo été.png",
            "image/png",
            &[0, 1, 2, 255],
        );
        let text = String::from_utf8_lossy(&body);
        assert!(text.starts_with(&format!("--{boundary}\r\n")));
        assert!(text.contains("name=\"message\"\r\n\r\nBonjour\r\n"));
        assert!(text.contains("name=\"access_token\"\r\n\r\ntok\r\n"));
        assert!(text.contains("name=\"source\"; filename=\"photo été.png\""));
        assert!(text.contains("Content-Type: image/png\r\n\r\n"));
        assert!(text.ends_with(&format!("\r\n--{boundary}--\r\n")));
    }

    #[tokio::test]
    async fn publishes_media_to_instagram_and_facebook_mock() {
        use std::sync::{Arc, Mutex as StdMutex};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");
        let captured: Arc<StdMutex<Vec<(String, String, String, Vec<u8>)>>> =
            Arc::new(StdMutex::new(Vec::new()));
        let cap = captured.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    break;
                };
                let cap = cap.clone();
                tokio::spawn(async move {
                    let mut buf: Vec<u8> = Vec::new();
                    let mut tmp = [0u8; 4096];
                    let header_end;
                    loop {
                        let n = s.read(&mut tmp).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = pos + 4;
                            break;
                        }
                    }
                    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
                    let content_len = head
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            if k.eq_ignore_ascii_case("content-length") {
                                v.trim().parse::<usize>().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);
                    while buf.len() < header_end + content_len {
                        let n = s.read(&mut tmp).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                    }
                    let body = buf[header_end..buf.len().min(header_end + content_len)].to_vec();
                    let first = head.lines().next().unwrap_or("").to_string();
                    let method = first.split_whitespace().next().unwrap_or("").to_string();
                    let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
                    cap.lock().unwrap().push((
                        method.clone(),
                        path.clone(),
                        head.to_lowercase(),
                        body.clone(),
                    ));
                    let (status, resp) = if path.contains("/media_publish") {
                        ("200 OK", r#"{"id":"ig_media_1"}"#.to_string())
                    } else if path.contains("/media") && method == "POST" {
                        let text = String::from_utf8_lossy(&body);
                        if text.contains("media_type=REELS") {
                            ("200 OK", r#"{"id":"creation_video"}"#.to_string())
                        } else {
                            ("200 OK", r#"{"id":"creation_image"}"#.to_string())
                        }
                    } else if method == "GET" && path.contains("/creation_video") {
                        (
                            "200 OK",
                            r#"{"status_code":"FINISHED","status":"Ready"}"#.to_string(),
                        )
                    } else if path.contains("/photos") {
                        (
                            "200 OK",
                            r#"{"id":"fb_photo_1","post_id":"page123_fb_photo_1"}"#.to_string(),
                        )
                    } else if path.contains("/videos") {
                        ("200 OK", r#"{"id":"fb_video_1"}"#.to_string())
                    } else {
                        (
                            "404 Not Found",
                            r#"{"error":{"message":"not found"}}"#.to_string(),
                        )
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                        resp.len()
                    );
                    let _ = s.write_all(resp.as_bytes()).await;
                });
            }
        });
        let dir = std::env::temp_dir().join(format!(
            "wroom-publish-mock-{}-{}",
            std::process::id(),
            crate::models::now_ms()
        ));
        let store = AgentStore::new(&dir);
        store.init().unwrap();
        store.kv_set("allowPrivateNetwork", "true").unwrap();
        store
            .connector_save(
                Some("con_pub_ig_45"),
                "instagram",
                "IG mock",
                &json!({"igUserId": "ig_user_1", "apiBase": base, "apiVersion": "v20.0"}),
                true,
            )
            .unwrap();
        set_test_secret("con_pub_ig_45", "token", "ig-token");
        store
            .connector_save(
                Some("con_pub_fb_45"),
                "facebook",
                "FB mock",
                &json!({"pageId": "page123", "apiBase": base, "apiVersion": "v20.0"}),
                true,
            )
            .unwrap();
        set_test_secret("con_pub_fb_45", "token", "fb-token");
        let media_file = dir.join("photo.png");
        std::fs::write(&media_file, b"PNGDATA-publish").unwrap();
        let video_file = dir.join("clip.mp4");
        std::fs::write(&video_file, b"MP4DATA-publish").unwrap();

        let ig_image = crate::worker::publish_asset(
            &dir,
            json!({
                "network": "instagram",
                "connectorId": "con_pub_ig_45",
                "mediaKind": "image",
                "mediaUrl": "https://example.test/a.jpg",
                "caption": "Bonjour IG"
            }),
        )
        .await
        .unwrap();
        assert_eq!(ig_image["published"], true);
        assert_eq!(ig_image["mediaId"], "ig_media_1");

        let ig_video = crate::worker::publish_asset(
            &dir,
            json!({
                "network": "instagram",
                "connectorId": "con_pub_ig_45",
                "mediaKind": "video",
                "mediaUrl": "https://example.test/a.mp4",
                "caption": "Reel test"
            }),
        )
        .await
        .unwrap();
        assert_eq!(ig_video["mediaId"], "ig_media_1");

        let fb_photo = crate::worker::publish_asset(
            &dir,
            json!({
                "network": "facebook",
                "connectorId": "con_pub_fb_45",
                "mediaKind": "image",
                "path": media_file.to_string_lossy(),
                "fileName": "photo.png",
                "mime": "image/png",
                "caption": "Bonjour FB"
            }),
        )
        .await
        .unwrap();
        assert_eq!(fb_photo["published"], true);
        assert_eq!(fb_photo["mediaId"], "fb_photo_1");
        assert_eq!(fb_photo["postId"], "page123_fb_photo_1");
        assert_eq!(
            fb_photo["permalink"],
            "https://www.facebook.com/page123_fb_photo_1"
        );

        let fb_video = crate::worker::publish_asset(
            &dir,
            json!({
                "network": "facebook",
                "connectorId": "con_pub_fb_45",
                "mediaKind": "video",
                "path": video_file.to_string_lossy(),
                "fileName": "clip.mp4",
                "mime": "video/mp4",
                "caption": "Clip FB"
            }),
        )
        .await
        .unwrap();
        assert_eq!(fb_video["mediaId"], "fb_video_1");
        assert_eq!(
            fb_video["permalink"],
            "https://www.facebook.com/page123/videos/fb_video_1"
        );

        let reqs = captured.lock().unwrap().clone();
        let ig_posts: Vec<_> = reqs
            .iter()
            .filter(|(m, p, _, _)| m == "POST" && p == "/v20.0/ig_user_1/media")
            .collect();
        assert_eq!(ig_posts.len(), 2);
        let ig_texts: Vec<String> = ig_posts
            .iter()
            .map(|(_, _, _, b)| String::from_utf8_lossy(b).to_string())
            .collect();
        assert!(ig_texts.iter().any(|t| t
            .contains("image_url=https%3A%2F%2Fexample.test%2Fa.jpg")
            && t.contains("Bonjour+IG")));
        assert!(ig_texts.iter().any(|t| t.contains("media_type=REELS")
            && t.contains("video_url=https%3A%2F%2Fexample.test%2Fa.mp4")));
        assert!(reqs
            .iter()
            .any(|(m, p, _, _)| m == "GET" && p.starts_with("/v20.0/creation_video")));
        assert_eq!(
            reqs.iter()
                .filter(|(m, p, _, _)| m == "POST" && p == "/v20.0/ig_user_1/media_publish")
                .count(),
            2
        );
        let photo = reqs
            .iter()
            .find(|(m, p, _, _)| m == "POST" && p == "/v20.0/page123/photos")
            .unwrap();
        assert!(photo
            .2
            .contains("multipart/form-data; boundary=----wroomboundary"));
        let photo_body = String::from_utf8_lossy(&photo.3).to_string();
        assert!(photo_body.contains("name=\"source\"; filename=\"photo.png\""));
        assert!(photo_body.contains("name=\"message\"\r\n\r\nBonjour FB\r\n"));
        assert!(photo_body.contains("name=\"access_token\"\r\n\r\nfb-token\r\n"));
        assert!(photo_body.contains("PNGDATA-publish"));
        let video = reqs
            .iter()
            .find(|(m, p, _, _)| m == "POST" && p == "/v20.0/page123/videos")
            .unwrap();
        let video_body = String::from_utf8_lossy(&video.3).to_string();
        assert!(video_body.contains("name=\"description\"\r\n\r\nClip FB\r\n"));
        assert!(video_body.contains("MP4DATA-publish"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
