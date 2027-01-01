// Domain models — mirror the renderer's TypeScript types (camelCase JSON on the wire).
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub const API_DEFAULT_PORT: u16 = 47821;
pub const API_KEY_PREFIX: &str = "wsk_";
pub const BRAND_ID: &str = "wroom";
#[allow(dead_code)]
pub const BRAND_NAME: &str = "Wroom";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub onboarding_step: i64,
    pub risk_accepted: bool,
    pub library_dir: String,
    pub per_account_concurrency: i64,
    pub global_concurrency: i64,
    pub pre_submit_retries: i64,
    pub notifications: bool,
    pub launch_at_login: bool,
    pub display_mode: String,
    pub last_route: String,
    pub close_to_tray_explained: bool,
    pub api_enabled: bool,
    pub api_port: u16,
    pub api_access: String,
    pub api_named_host: String,
    pub api_domain_enabled: bool,
    pub api_domain_host: String,
    pub api_domain_proxy: String,
    pub extend_max_steps: i64,
    pub bridge_http_enabled: bool,
    pub concurrency_ui_pages: i64,
    pub language: String,
    pub update_check: bool,
    #[serde(default)]
    pub computer_enabled: bool,
    #[serde(default = "default_computer_scope")]
    pub computer_scope: String,
    #[serde(default = "default_theme")]
    pub theme: String,
}

fn default_computer_scope() -> String {
    "ask".into()
}

fn default_theme() -> String {
    "system".into()
}

impl Default for Settings {
    fn default() -> Self {
        Settings::new(String::new())
    }
}

impl Settings {
    pub fn new(library_dir: String) -> Self {
        Settings {
            onboarding_step: 0,
            risk_accepted: false,
            library_dir,
            per_account_concurrency: 1,
            global_concurrency: 4,
            pre_submit_retries: 2,
            notifications: true,
            launch_at_login: false,
            display_mode: "auto".into(),
            last_route: "/studio".into(),
            close_to_tray_explained: false,
            api_enabled: false,
            api_port: API_DEFAULT_PORT,
            api_access: "local".into(),
            api_named_host: String::new(),
            api_domain_enabled: false,
            api_domain_host: String::new(),
            api_domain_proxy: "managed".into(),
            extend_max_steps: 6,
            bridge_http_enabled: true,
            concurrency_ui_pages: 8,
            language: "fr".into(),
            update_check: true,
            computer_enabled: false,
            computer_scope: "ask".into(),
            theme: "system".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub alias: String,
    pub avatar: i64,
    pub state: String,
    pub state_until: Option<i64>,
    pub state_note: Option<String>,
    pub proxy_id: Option<String>,
    #[serde(default)]
    pub capabilities: Value,
    #[serde(default)]
    pub today_count: i64,
    #[serde(default)]
    pub today_date: String,
    #[serde(default)]
    pub quota: Option<Value>,
    #[serde(default)]
    pub last_active_at: Option<i64>,
    #[serde(default)]
    pub fail_times: Vec<i64>,
    #[serde(default)]
    pub vibes: Option<Value>,
    #[serde(default = "default_exec_mode")]
    pub exec_mode: String,
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: i64,
    #[serde(default = "default_ui_max_concurrent")]
    pub ui_max_concurrent: i64,
    #[serde(default)]
    pub media_when_staffed: bool,
    pub created_at: i64,
    pub rev: i64,
}

fn default_exec_mode() -> String {
    "auto".into()
}
fn default_max_concurrent() -> i64 {
    10
}
fn default_ui_max_concurrent() -> i64 {
    2
}

impl Account {
    #[allow(dead_code)]
    pub fn new(alias: &str, avatar: i64, proxy_id: Option<String>) -> Self {
        let now = now_ms();
        Account {
            id: format!("acc_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]),
            alias: alias.to_string(),
            avatar,
            state: "new".into(),
            state_until: None,
            state_note: None,
            proxy_id,
            capabilities: json!({}),
            today_count: 0,
            today_date: String::new(),
            quota: None,
            last_active_at: None,
            fail_times: vec![],
            vibes: Some(json!({
                "enabled": true, "status": "off", "statusUntil": null, "note": null,
                "identityMasked": null, "hasIdentity": false, "pendingIdentityMasked": null, "checkedAt": null
            })),
            exec_mode: "auto".into(),
            max_concurrent: 10,
            ui_max_concurrent: 2,
            media_when_staffed: false,
            created_at: now,
            rev: 0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Proxy {
    pub id: String,
    pub label: String,
    pub scheme: String,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub secret_ref: Option<String>,
    #[serde(default)]
    pub has_auth: bool,
    pub health: String,
    #[serde(default)]
    pub exit_ip_masked: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub latency_ms: Option<i64>,
    #[serde(default)]
    pub last_tested_at: Option<i64>,
    #[serde(default)]
    pub last_error: Option<String>,
    pub created_at: i64,
    pub rev: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BatchSettings {
    pub kind: String,
    pub mode: String,
    pub account_pref: String,
    pub repeat: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BatchRow {
    pub line: i64,
    pub prompt: String,
    pub kind: String,
    pub mode: String,
    pub reference: Option<String>,
    pub repeat: i64,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub state: String,
    pub settings: BatchSettings,
    #[serde(default)]
    pub rows: Vec<BatchRow>,
    pub rev: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct BatchCounts {
    pub total: i64,
    pub completed: i64,
    pub running: i64,
    pub waiting: i64,
    pub failed: i64,
    pub review: i64,
    pub cancelled: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub seq: i64,
    pub batch_id: Option<String>,
    pub kind: String,
    pub mode: String,
    pub prompt: String,
    #[serde(default)]
    pub reference_ids: Vec<String>,
    pub account_pref: String,
    pub account_id: Option<String>,
    pub state: String,
    pub state_until: Option<i64>,
    pub priority: i64,
    pub attempt_no: i64,
    pub download_attempts: i64,
    pub error_class: Option<String>,
    pub error_message: Option<String>,
    pub remote_ref: Option<String>,
    pub submit_intent_at: Option<i64>,
    pub accepted_at: Option<i64>,
    pub client_request_id: Option<String>,
    pub api_key_id: Option<String>,
    pub site: String,
    pub operation: String,
    pub bound_account_id: Option<String>,
    pub source_asset_id: Option<String>,
    pub chain_id: Option<String>,
    pub step_index: Option<i64>,
    pub extend_mode: Option<String>,
    pub directive: Option<String>,
    pub exec_path: Option<String>,
    pub result_text: Option<String>,
    pub result_text_truncated: bool,
    pub outputs_truncated: bool,
    pub conversation_id: Option<String>,
    /// Comparateur de modèles : les deux jobs lancés sur le même prompt partagent cet identifiant.
    #[serde(default)]
    pub compare_id: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub video_duration_s: Option<i64>,
    #[serde(default)]
    pub video_resolution: Option<String>,
    #[serde(default)]
    pub video_aspect: Option<String>,
    #[serde(default)]
    pub remote_model: Option<String>,
    /// Fournisseur et modèle explicitement choisis pour le chat (None = chaîne automatique local-first).
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub started_at: Option<i64>,
    pub completed_at: Option<i64>,
    pub seen: bool,
    pub rev: i64,
}

impl Job {
    pub fn new(
        seq: i64,
        kind: &str,
        mode: &str,
        prompt: &str,
        account_pref: &str,
        reference_ids: Vec<String>,
        client_request_id: Option<String>,
        batch_id: Option<String>,
        api_key_id: Option<String>,
    ) -> Self {
        let now = now_ms();
        let in_batch = batch_id.is_some();
        Job {
            id: format!("job_{}", &uuid::Uuid::new_v4().simple().to_string()[..14]),
            seq,
            batch_id,
            kind: kind.to_string(),
            mode: mode.to_string(),
            prompt: prompt.to_string(),
            reference_ids,
            account_pref: account_pref.to_string(),
            account_id: None,
            state: "queued".into(),
            state_until: None,
            priority: if in_batch { 0 } else { 1 },
            attempt_no: 0,
            download_attempts: 0,
            error_class: None,
            error_message: None,
            remote_ref: None,
            submit_intent_at: None,
            accepted_at: None,
            client_request_id,
            api_key_id,
            site: "muse".into(),
            operation: "generate".into(),
            bound_account_id: None,
            source_asset_id: None,
            chain_id: None,
            step_index: None,
            extend_mode: None,
            directive: None,
            exec_path: None,
            result_text: None,
            result_text_truncated: false,
            outputs_truncated: false,
            conversation_id: if kind == "chat" {
                Some(format!(
                    "mc_{}",
                    &uuid::Uuid::new_v4().simple().to_string()[..12]
                ))
            } else {
                None
            },
            compare_id: None,
            system_prompt: None,
            video_duration_s: None,
            video_resolution: None,
            video_aspect: None,
            remote_model: None,
            provider_id: None,
            model: None,
            created_at: now,
            updated_at: now,
            started_at: None,
            completed_at: None,
            seen: true,
            rev: 0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub id: String,
    pub job_id: String,
    pub batch_id: Option<String>,
    pub path: String,
    pub sha256: String,
    pub kind: String,
    pub mime: String,
    pub width: i64,
    pub height: i64,
    pub duration_ms: Option<i64>,
    pub filename: Option<String>,
    pub bytes: i64,
    pub favorite: bool,
    pub trashed_at: Option<i64>,
    pub missing: bool,
    pub account_alias: Option<String>,
    pub prompt: String,
    pub site: String,
    pub parent_asset_id: Option<String>,
    pub chain_id: Option<String>,
    pub step_index: Option<i64>,
    pub source_status: Option<String>,
    pub source_owner_id: Option<String>,
    pub source_via: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub collection_id: Option<String>,
    pub created_at: i64,
    pub rev: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TimelineProject {
    pub id: String,
    pub name: String,
    /// Free-form timeline document: segments, transition, audio tracks, overlays, export preset.
    #[serde(default)]
    pub data: Value,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CollectionRec {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceRec {
    pub id: String,
    pub sha256: String,
    pub path: String,
    pub mime: String,
    pub width: i64,
    pub height: i64,
    pub bytes: i64,
    pub kind: Option<String>,
    pub filename: Option<String>,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ChainPlan {
    #[serde(rename = "type")]
    pub kind: String,
    pub value: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExtendChain {
    pub id: String,
    pub site: Option<String>,
    pub account_id: Option<String>,
    pub account_alias: Option<String>,
    pub root_asset_id: String,
    pub mode: String,
    pub directive: Option<String>,
    pub plan: ChainPlan,
    pub max_steps: i64,
    pub steps_done: i64,
    pub status: String,
    pub reason: Option<String>,
    pub last_asset_id: Option<String>,
    pub last_duration_ms: Option<i64>,
    pub current_job_id: Option<String>,
    pub api_key_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub rev: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub id: String,
    /// "ollama" (local), "openrouter" (chat + images + vidéos), "openai" (chat compatible OpenAI).
    pub kind: String,
    pub label: String,
    pub base_url: String,
    /// Never written to state.json: the key lives in the OS keyring (Secret Service).
    #[serde(skip)]
    pub api_key: String,
    #[serde(default)]
    pub chat_model: String,
    #[serde(default)]
    pub image_model: String,
    #[serde(default)]
    pub video_model: String,
    /// Forces chat/image/video models even when absent from the provider's detected model list.
    #[serde(default)]
    pub force_models: bool,
    /// Last model list returned by the provider (/api/tags or /models).
    #[serde(default)]
    pub available_models: Vec<String>,
    #[serde(default)]
    pub models_checked_at: Option<i64>,
    #[serde(default)]
    pub models_error: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// "unknown" | "ready" | "error" | "off"
    #[serde(default = "default_unknown")]
    pub state: String,
    #[serde(default)]
    pub last_check_at: Option<i64>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub latency_ms: Option<i64>,
    #[serde(default)]
    pub rev: i64,
}

fn default_true() -> bool {
    true
}
fn default_unknown() -> String {
    "unknown".into()
}

impl Provider {
    pub fn new(
        id: &str,
        kind: &str,
        label: &str,
        base_url: &str,
        chat_model: &str,
        image_model: &str,
        video_model: &str,
    ) -> Self {
        Provider {
            id: id.to_string(),
            kind: kind.to_string(),
            label: label.to_string(),
            base_url: base_url.to_string(),
            api_key: String::new(),
            chat_model: chat_model.to_string(),
            image_model: image_model.to_string(),
            video_model: video_model.to_string(),
            force_models: false,
            available_models: Vec::new(),
            models_checked_at: None,
            models_error: None,
            enabled: true,
            state: "unknown".into(),
            last_check_at: None,
            last_error: None,
            latency_ms: None,
            rev: 0,
        }
    }
}

// ---------------------------------------------------------------- employees / tasks

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SkippedFile {
    pub path: String,
    pub size: i64,
    pub reason: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct EmployeeRec {
    pub id: String,
    pub name: String,
    pub handle: String,
    pub description: String,
    pub avatar: i64,
    pub account_id: Option<String>,
    pub swap_mode: String,
    pub auto_swap: bool,
    pub synced_at: Option<i64>,
    pub sync_error: Option<String>,
    pub sync_error_at: Option<i64>,
    #[serde(default)]
    pub skipped: Vec<SkippedFile>,
    pub created_at: i64,
    pub updated_at: i64,
    pub rev: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FileRef {
    pub path: String,
    pub sha256: String,
    pub size: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct EmployeeSnapshot {
    pub id: String,
    pub employee_id: String,
    pub kind: String,
    pub reason: String,
    pub account_id: Option<String>,
    pub account_alias: Option<String>,
    #[serde(default)]
    pub files: Vec<FileRef>,
    pub dirs: Vec<String>,
    pub skipped: Vec<SkippedFile>,
    pub file_count: i64,
    pub total_bytes: i64,
    pub swap_id: Option<String>,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SwapRec {
    pub id: String,
    pub employee_id: String,
    pub from_account_id: Option<String>,
    pub from_alias: Option<String>,
    pub to_account_id: String,
    pub to_alias: String,
    pub mode: String,
    pub reason: String,
    pub state: String,
    pub step: i64,
    pub source_snapshot_id: Option<String>,
    pub source_age_ms: Option<i64>,
    pub dest_snapshot_id: Option<String>,
    pub written: i64,
    pub deleted: i64,
    pub matched: i64,
    pub kept: i64,
    pub error: Option<String>,
    pub error_path: Option<String>,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub undone_at: Option<i64>,
    pub rev: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TaskTurn {
    pub no: i64,
    #[serde(default)]
    pub origin: String,
    pub message: String,
    pub state: String,
    pub job_id: Option<String>,
    pub account_id: Option<String>,
    pub carried: bool,
    pub error: Option<String>,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub ended_at: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub seq: i64,
    pub code: String,
    pub employee_id: String,
    pub employee_name: String,
    pub employee_handle: String,
    pub title: String,
    pub prompt: String,
    pub state: String,
    pub owner_id: Option<String>,
    pub owner_label: Option<String>,
    pub turn_count: i64,
    pub autonomous: bool,
    pub auto_reply_count: i64,
    pub account_id: Option<String>,
    pub conversation_id: Option<String>,
    pub job_id: Option<String>,
    pub error: Option<String>,
    pub note: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub started_at: Option<i64>,
    pub ended_at: Option<i64>,
    pub rev: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TaskEventRec {
    pub id: i64,
    pub task_seq: i64,
    pub at: i64,
    pub kind: String,
    pub data: Value,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyRec {
    pub id: String,
    pub name: String,
    pub scope: String,
    pub token_sha256: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked_at: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ApiRequestRec {
    pub seq: i64,
    pub ts: i64,
    pub key_name: Option<String>,
    pub method: String,
    pub route: String,
    pub status: u16,
    pub duration_ms: i64,
    pub code: Option<String>,
    pub ip_masked: Option<String>,
    pub via: String,
}

/// Saved prompt preset for the Studio prompt library (0.49).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct PromptPreset {
    pub id: String,
    pub title: String,
    pub prompt: String,
    #[serde(default = "default_prompt_kind")]
    pub kind: String,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

fn default_prompt_kind() -> String {
    "image".into()
}

/// Saved Library view (filters + sort) — 0.49.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct SavedView {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub filter: Value,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

/// Saved character profile for visual consistency across image/video generations (0.48).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct CharacterProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub negative: String,
    #[serde(default)]
    pub reference_asset_id: Option<String>,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Db {
    pub rev: i64,
    pub settings: Settings,
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub proxies: Vec<Proxy>,
    #[serde(default)]
    pub batches: Vec<Batch>,
    #[serde(default)]
    pub jobs: Vec<Job>,
    #[serde(default)]
    pub assets: Vec<Asset>,
    #[serde(default)]
    pub collections: Vec<CollectionRec>,
    #[serde(default)]
    pub refs: Vec<ReferenceRec>,
    #[serde(default)]
    pub chains: Vec<ExtendChain>,
    #[serde(default)]
    pub timeline_projects: Vec<TimelineProject>,
    #[serde(default)]
    pub employees: Vec<EmployeeRec>,
    #[serde(default)]
    pub snapshots: Vec<EmployeeSnapshot>,
    #[serde(default)]
    pub swaps: Vec<SwapRec>,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub task_turns: HashMap<String, Vec<TaskTurn>>,
    #[serde(default)]
    pub task_events: Vec<TaskEventRec>,
    #[serde(default)]
    pub task_idem: HashMap<String, String>,
    #[serde(default)]
    pub next_task_seq: i64,
    #[serde(default)]
    pub next_task_event_id: i64,
    #[serde(default)]
    pub next_job_seq: i64,
    #[serde(default)]
    pub api_keys: Vec<ApiKeyRec>,
    #[serde(default)]
    pub api_requests: Vec<ApiRequestRec>,
    #[serde(default)]
    pub next_api_log_seq: i64,
    #[serde(default)]
    pub ui_changed_kinds: Vec<String>,
    #[serde(default)]
    pub providers: Vec<Provider>,
    #[serde(default)]
    pub providers_seeded: bool,
    #[serde(default)]
    pub characters: Vec<CharacterProfile>,
    #[serde(default)]
    pub prompt_presets: Vec<PromptPreset>,
    #[serde(default)]
    pub saved_views: Vec<SavedView>,
}

impl Db {
    pub fn new(library_dir: String) -> Self {
        Db {
            rev: 1,
            settings: Settings::new(library_dir),
            ..Default::default()
        }
    }

    pub fn bump(&mut self) -> i64 {
        self.rev += 1;
        self.rev
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct EventItem {
    #[serde(rename = "type")]
    pub kind: String,
    pub payload: Value,
    pub rev: i64,
}

#[derive(Serialize, Clone, Debug)]
pub struct CommandResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl CommandResult {
    pub fn ok(data: Value) -> Self {
        CommandResult {
            ok: true,
            data: Some(data),
            error: None,
            code: None,
        }
    }
    pub fn err(msg: impl Into<String>, code: impl Into<String>) -> Self {
        CommandResult {
            ok: false,
            data: None,
            error: Some(msg.into()),
            code: Some(code.into()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CmdError {
    pub message: String,
    pub code: String,
}

impl CmdError {
    pub fn new(message: impl Into<String>, code: impl Into<String>) -> Self {
        CmdError {
            message: message.into(),
            code: code.into(),
        }
    }
    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(message, "validation")
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(message, "not_found")
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(message, "internal")
    }
}
