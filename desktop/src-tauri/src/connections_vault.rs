//! Connections vault (0.55): centralized encrypted secret storage.
//!
//! Secrets are stored in `~/.config/wroom/connections-vault.json` (mode 600), outside the
//! data directory so copying `agent.db`/workspace does not copy credentials. Every value is
//! encrypted individually with AES-256-GCM and authenticated against its id and scope.
//!
//! Two protection scopes share the same vault file:
//! - `system`: bootstrap secrets required before any user interaction (`agentDbKey`,
//!   `workspaceDbKey`, `auditHmacKey`, backup passphrase…), encrypted with a random system
//!   key kept in the OS keyring (or a 600 fallback key file when no keyring is available).
//! - `vault`: connection secrets (connectors, MCP headers/env, provider API keys, webhooks…),
//!   encrypted with the master key. In `standard` mode the master key is kept in the OS
//!   keyring so the vault opens automatically (24/7 service, PWA). In `passphrase` mode the
//!   master key is only stored wrapped with Argon2id + AES-256-GCM and must be unlocked
//!   explicitly; it starts locked and can auto-lock after inactivity.
use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const VAULT_FILE: &str = "connections-vault.json";
const KEY_FILE: &str = "vault.key";
const LEGACY_FILE: &str = "secrets.json";
const KEYRING_SERVICE: &str = "app.wroom.desktop";
const KEYRING_SYSTEM: &str = "connectionsVault:systemKey";
const KEYRING_MASTER: &str = "connectionsVault:masterKey";
const KDF_MEM_KIB: u32 = 19_456;
const KDF_ITERS: u32 = 2;
const KDF_PARALLELISM: u32 = 1;
const MIN_PASSPHRASE_CHARS: usize = 8;

fn b64() -> base64::engine::general_purpose::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

fn now_ms() -> i64 {
    crate::models::now_ms()
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    rand::thread_rng().fill_bytes(&mut out);
    out
}

fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")))
        .join("wroom")
}

/// Bootstrap secrets that must stay available before the user unlocks anything (database
/// encryption keys, audit HMAC, automatic backup passphrase, update token, VAPID key).
pub fn is_system_secret(id: &str) -> bool {
    matches!(
        id,
        "agentDbKey"
            | "workspaceDbKey"
            | "auditHmacKey"
            | "browserProfileKey"
            | "backupPassphrase"
            | "atRestPassphrase"
            | "update:token"
            | "webPushVapidPrivate"
    )
}

pub fn entry_scope(id: &str) -> &'static str {
    if is_system_secret(id) {
        "system"
    } else {
        "vault"
    }
}

/// Logical owner used for scoped secret access (worker least privilege): a connector may only
/// read its own `connector:<id>:<field>` secrets, an MCP server its own `mcp:<id>:*` secrets.
pub fn owner_scope(id: &str) -> String {
    if let Some(rest) = id.strip_prefix("connector:") {
        if let Some((cid, _)) = rest.split_once(':') {
            if !cid.is_empty() {
                return format!("connector:{cid}");
            }
        }
    }
    if let Some(rest) = id.strip_prefix("mcp:") {
        if let Some((mid, _)) = rest.split_once(':') {
            if !mid.is_empty() {
                return format!("mcp:{mid}");
            }
        }
    }
    "global".to_string()
}

pub fn scope_allows(scope: &str, id: &str) -> bool {
    scope == owner_scope(id)
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
struct WrappedKey {
    kdf: String,
    salt: String,
    nonce: String,
    ciphertext: String,
    m_cost_kib: u32,
    t_cost: u32,
    p_cost: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct VaultEntry {
    id: String,
    scope: String,
    nonce: String,
    ciphertext: String,
    created_at: i64,
    updated_at: i64,
    last_used_at: Option<i64>,
    use_count: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct VaultFile {
    version: u32,
    mode: String,
    auto_lock_minutes: u64,
    wrapped_key: Option<WrappedKey>,
    entries: Vec<VaultEntry>,
    updated_at: i64,
}

impl VaultFile {
    fn new() -> Self {
        Self {
            version: 1,
            mode: "standard".into(),
            auto_lock_minutes: 15,
            wrapped_key: None,
            entries: Vec::new(),
            updated_at: now_ms(),
        }
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SecretMeta {
    pub id: String,
    pub scope: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_used_at: Option<i64>,
    pub use_count: u64,
    pub bytes: usize,
}

#[derive(Clone)]
pub struct VaultCore {
    file: PathBuf,
    key_file: PathBuf,
    legacy_file: PathBuf,
    use_keyring: bool,
}

impl VaultCore {
    pub fn production() -> Self {
        let dir = config_dir();
        Self {
            file: dir.join(VAULT_FILE),
            key_file: dir.join(KEY_FILE),
            legacy_file: dir.join(LEGACY_FILE),
            use_keyring: crate::secrets::keyring_available(),
        }
    }

    #[cfg(test)]
    pub fn at(dir: &std::path::Path) -> Self {
        Self {
            file: dir.join(VAULT_FILE),
            key_file: dir.join(KEY_FILE),
            legacy_file: dir.join(LEGACY_FILE),
            use_keyring: false,
        }
    }

    fn ensure_dir(&self) -> Result<(), String> {
        if let Some(parent) = self.file.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Coffre : dossier {} : {e}", parent.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
            }
        }
        Ok(())
    }

    fn key_file_map(&self) -> BTreeMap<String, String> {
        fs::read_to_string(&self.key_file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn write_key_file(&self, map: &BTreeMap<String, String>) -> Result<(), String> {
        self.ensure_dir()?;
        let raw = serde_json::to_string(map).map_err(|e| e.to_string())?;
        fs::write(&self.key_file, raw).map_err(|e| format!("Coffre : clé locale : {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.key_file, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    fn key_get(&self, name: &str) -> Option<String> {
        if self.use_keyring {
            if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, name) {
                if let Ok(value) = entry.get_password() {
                    if !value.trim().is_empty() {
                        return Some(value);
                    }
                }
            }
        }
        self.key_file_map()
            .get(name)
            .cloned()
            .filter(|s| !s.trim().is_empty())
    }

    fn key_set(&self, name: &str, value: &str) -> Result<(), String> {
        if self.use_keyring {
            match keyring::Entry::new(KEYRING_SERVICE, name).and_then(|e| e.set_password(value)) {
                Ok(()) => {
                    let mut map = self.key_file_map();
                    if map.remove(name).is_some() {
                        let _ = self.write_key_file(&map);
                    }
                    return Ok(());
                }
                Err(e) => return Err(format!("Trousseau système indisponible : {e}")),
            }
        }
        let mut map = self.key_file_map();
        map.insert(name.to_string(), value.to_string());
        self.write_key_file(&map)
    }

    fn key_delete(&self, name: &str) {
        if self.use_keyring {
            if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, name) {
                let _ = entry.delete_credential();
            }
        }
        let mut map = self.key_file_map();
        if map.remove(name).is_some() {
            let _ = self.write_key_file(&map);
        }
    }

    fn read_file(&self) -> Result<Option<VaultFile>, String> {
        if !self.file.is_file() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&self.file).map_err(|e| format!("Coffre : lecture : {e}"))?;
        let file: VaultFile = serde_json::from_str(&raw)
            .map_err(|e| format!("Coffre de connexions illisible ou altéré : {e}"))?;
        if file.version != 1 {
            return Err(format!(
                "Version de coffre non prise en charge : {}",
                file.version
            ));
        }
        Ok(Some(file))
    }

    fn write_file(&self, file: &VaultFile) -> Result<(), String> {
        self.ensure_dir()?;
        let raw = serde_json::to_string_pretty(file).map_err(|e| e.to_string())?;
        let tmp = self.file.with_extension("json.tmp");
        fs::write(&tmp, raw).map_err(|e| format!("Coffre : écriture : {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp, &self.file).map_err(|e| format!("Coffre : enregistrement : {e}"))?;
        Ok(())
    }

    fn decode_key(&self, name: &str) -> Option<[u8; 32]> {
        let raw = self.key_get(name)?;
        let bytes = hex::decode(raw.trim()).ok()?;
        if bytes.len() != 32 {
            return None;
        }
        let mut out = [0u8; 32];
        out.copy_from_slice(&bytes);
        Some(out)
    }

    fn load_legacy_fallback(&self) -> BTreeMap<String, String> {
        fs::read_to_string(&self.legacy_file)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.as_object().cloned())
            .map(|map| {
                map.into_iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string())))
                    .filter(|(_, v)| !v.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn encrypt_value(
    key: &[u8; 32],
    id: &str,
    scope: &str,
    value: &str,
) -> Result<(String, String), String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| format!("Chiffrement : {e}"))?;
    let nonce_bytes = random_bytes::<12>();
    let aad = format!("wroom-vault-v1|{scope}|{id}");
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: value.as_bytes(),
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| "Chiffrement du secret impossible.".to_string())?;
    Ok((b64().encode(nonce_bytes), b64().encode(ciphertext)))
}

fn decrypt_value(
    key: &[u8; 32],
    id: &str,
    scope: &str,
    nonce_b64: &str,
    ciphertext_b64: &str,
) -> Result<String, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| format!("Déchiffrement : {e}"))?;
    let nonce = b64()
        .decode(nonce_b64)
        .map_err(|_| "Nonce du coffre invalide.".to_string())?;
    if nonce.len() != 12 {
        return Err("Nonce du coffre invalide.".into());
    }
    let ciphertext = b64()
        .decode(ciphertext_b64)
        .map_err(|_| "Chiffré du coffre invalide.".to_string())?;
    let aad = format!("wroom-vault-v1|{scope}|{id}");
    let plain = cipher
        .decrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &ciphertext,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| {
            "Intégrité du coffre invalide (données altérées ou clé incorrecte).".to_string()
        })?;
    String::from_utf8(plain).map_err(|_| "Secret du coffre invalide (UTF-8).".into())
}

fn derive_key(passphrase: &str, salt: &[u8], m: u32, t: u32, p: u32) -> Result<[u8; 32], String> {
    let params =
        Params::new(m, t, p, Some(32)).map_err(|e| format!("Paramètres KDF invalides : {e}"))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = [0u8; 32];
    argon
        .hash_password_into(passphrase.as_bytes(), salt, &mut out)
        .map_err(|e| format!("Dérivation de clé impossible : {e}"))?;
    Ok(out)
}

fn wrap_master_key(passphrase: &str, master: &[u8; 32]) -> Result<WrappedKey, String> {
    let salt = random_bytes::<16>();
    let nonce_bytes = random_bytes::<12>();
    let key = derive_key(passphrase, &salt, KDF_MEM_KIB, KDF_ITERS, KDF_PARALLELISM)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| format!("Chiffrement : {e}"))?;
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: master,
                aad: b"wroom-vault-key-v1",
            },
        )
        .map_err(|_| "Protection de la clé maîtresse impossible.".to_string())?;
    Ok(WrappedKey {
        kdf: "argon2id".into(),
        salt: b64().encode(salt),
        nonce: b64().encode(nonce_bytes),
        ciphertext: b64().encode(ciphertext),
        m_cost_kib: KDF_MEM_KIB,
        t_cost: KDF_ITERS,
        p_cost: KDF_PARALLELISM,
    })
}

fn unwrap_master_key(passphrase: &str, wrapped: &WrappedKey) -> Result<[u8; 32], String> {
    if wrapped.kdf != "argon2id" {
        return Err("KDF du coffre non pris en charge.".into());
    }
    let salt = b64()
        .decode(&wrapped.salt)
        .map_err(|_| "Sel du coffre invalide.".to_string())?;
    let nonce = b64()
        .decode(&wrapped.nonce)
        .map_err(|_| "Nonce du coffre invalide.".to_string())?;
    if nonce.len() != 12 {
        return Err("Nonce du coffre invalide.".into());
    }
    let ciphertext = b64()
        .decode(&wrapped.ciphertext)
        .map_err(|_| "Clé maîtresse chiffrée invalide.".to_string())?;
    let key = derive_key(
        passphrase,
        &salt,
        wrapped.m_cost_kib.max(1024),
        wrapped.t_cost.max(1),
        wrapped.p_cost.max(1),
    )?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| format!("Déchiffrement : {e}"))?;
    let plain = cipher
        .decrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &ciphertext,
                aad: b"wroom-vault-key-v1",
            },
        )
        .map_err(|_| "Phrase secrète incorrecte.".to_string())?;
    if plain.len() != 32 {
        return Err("Clé maîtresse du coffre invalide.".into());
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&plain);
    Ok(out)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportEntry {
    id: String,
    scope: String,
    value: String,
    created_at: i64,
    updated_at: i64,
    last_used_at: Option<i64>,
    use_count: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportPlain {
    format: String,
    version: u32,
    exported_at: i64,
    entries: Vec<ExportEntry>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportEnvelope {
    format: String,
    version: u32,
    created_at: i64,
    kdf: String,
    salt: String,
    nonce: String,
    ciphertext: String,
    m_cost_kib: u32,
    t_cost: u32,
    p_cost: u32,
}

/// A live vault session holding the unlocked keys in memory (zeroed on lock/drop).
pub struct VaultSession {
    core: VaultCore,
    system_key: [u8; 32],
    master_key: Option<[u8; 32]>,
    mode: String,
    auto_lock_minutes: u64,
    last_activity_ms: i64,
}

impl Drop for VaultSession {
    fn drop(&mut self) {
        self.master_key = None;
        self.system_key = [0u8; 32];
    }
}

impl VaultSession {
    /// Opens or creates the vault. In passphrase mode the session starts locked.
    pub fn open(core: VaultCore) -> Result<Self, String> {
        core.ensure_dir()?;
        let existing = core.read_file()?;
        let mut file = match existing {
            Some(f) => f,
            None => {
                // First run: create the file and import any legacy secrets.json entries.
                let new_file = VaultFile::new();
                core.write_file(&new_file)?;
                new_file
            }
        };
        // System key: always required for bootstrap secrets.
        let system_key = match core.decode_key(KEYRING_SYSTEM) {
            Some(k) => k,
            None => {
                if file.entries.iter().any(|e| e.scope == "system") {
                    return Err(
                        "Clé système du coffre absente du trousseau (trousseau verrouillé ou clé supprimée)."
                            .into(),
                    );
                }
                let key = random_bytes::<32>();
                core.key_set(KEYRING_SYSTEM, &hex::encode(key))?;
                key
            }
        };
        let master_key = if file.mode == "passphrase" {
            None
        } else {
            match core.decode_key(KEYRING_MASTER) {
                Some(k) => Some(k),
                None => {
                    if file.entries.iter().any(|e| e.scope == "vault") {
                        return Err(
                            "Clé maîtresse du coffre absente du trousseau (trousseau verrouillé ou clé supprimée)."
                                .into(),
                        );
                    }
                    let key = random_bytes::<32>();
                    core.key_set(KEYRING_MASTER, &hex::encode(key))?;
                    Some(key)
                }
            }
        };
        if file.mode == "passphrase" && file.wrapped_key.is_none() {
            return Err(
                "Coffre protégé par phrase secrète mais clé maîtresse chiffrée absente.".into(),
            );
        }
        let session = Self {
            core,
            system_key,
            master_key,
            mode: file.mode.clone(),
            auto_lock_minutes: file.auto_lock_minutes,
            last_activity_ms: now_ms(),
        };
        // Import legacy plaintext secrets.json once (all keys), then remove the plaintext file.
        let legacy = session.core.load_legacy_fallback();
        if !legacy.is_empty() {
            let now = now_ms();
            let system_key = session.system_key;
            let master_key = session.master_key;
            let mut changed = false;
            for (id, value) in legacy {
                if file.entries.iter().any(|e| e.id == id) {
                    continue;
                }
                let scope = entry_scope(&id);
                if scope == "vault" && master_key.is_none() {
                    // Keep the legacy file until the vault is unlocked once.
                    continue;
                }
                let key = if scope == "system" {
                    &system_key
                } else {
                    master_key.as_ref().unwrap()
                };
                let (nonce, ciphertext) = encrypt_value(key, &id, scope, &value)?;
                file.entries.push(VaultEntry {
                    id,
                    scope: scope.to_string(),
                    nonce,
                    ciphertext,
                    created_at: now,
                    updated_at: now,
                    last_used_at: None,
                    use_count: 0,
                });
                changed = true;
            }
            if changed {
                file.updated_at = now;
                session.core.write_file(&file)?;
            }
            // Remove plaintext fallback only when nothing remains to migrate.
            if session.mode != "passphrase" || session.master_key.is_some() {
                let _ = fs::remove_file(&session.core.legacy_file);
            }
        }
        Ok(session)
    }

    fn read_file(&self) -> Result<VaultFile, String> {
        self.core
            .read_file()?
            .ok_or_else(|| "Coffre de connexions introuvable.".to_string())
    }

    fn write_file(&mut self, mut file: VaultFile) -> Result<(), String> {
        file.updated_at = now_ms();
        self.core.write_file(&file)
    }

    fn touch(&mut self) {
        self.last_activity_ms = now_ms();
    }

    pub fn maybe_auto_lock(&mut self, now: i64) {
        if self.mode == "passphrase"
            && self.auto_lock_minutes > 0
            && self.master_key.is_some()
            && now.saturating_sub(self.last_activity_ms) >= (self.auto_lock_minutes as i64) * 60_000
        {
            self.master_key = None;
        }
    }

    pub fn is_locked(&self) -> bool {
        self.mode == "passphrase" && self.master_key.is_none()
    }

    pub fn master_key_hex(&mut self) -> Option<String> {
        self.maybe_auto_lock(now_ms());
        self.master_key.map(hex::encode)
    }

    /// Adopts a master key pushed by the main process (connector worker). Does not touch disk.
    pub fn adopt_master_key_hex(&mut self, raw: &str) -> Result<(), String> {
        let bytes = hex::decode(raw.trim()).map_err(|_| "Clé maîtresse invalide.".to_string())?;
        if bytes.len() != 32 {
            return Err("Clé maîtresse invalide.".into());
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(&bytes);
        self.master_key = Some(key);
        self.touch();
        Ok(())
    }

    /// Clears the in-memory master key only (worker sync / lock). Keeps the file mode.
    pub fn lock_memory(&mut self) {
        if self.mode == "passphrase" {
            self.master_key = None;
        }
    }

    fn key_for_scope(&self, scope: &str) -> Result<[u8; 32], String> {
        if scope == "system" {
            Ok(self.system_key)
        } else {
            match self.master_key {
                Some(k) => Ok(k),
                None => Err(
                    "Coffre de connexions verrouillé : déverrouillez-le dans Connecteurs › Coffre."
                        .into(),
                ),
            }
        }
    }

    pub fn get(&mut self, id: &str) -> Result<Option<String>, String> {
        self.maybe_auto_lock(now_ms());
        let mut file = self.read_file()?;
        let Some(pos) = file.entries.iter().position(|e| e.id == id) else {
            if self.mode == "passphrase" && self.master_key.is_none() && entry_scope(id) == "vault"
            {
                return Err(
                    "Coffre de connexions verrouillé : déverrouillez-le dans Connecteurs › Coffre."
                        .into(),
                );
            }
            return Ok(None);
        };
        let entry = file.entries[pos].clone();
        let key = self.key_for_scope(&entry.scope)?;
        let plain = decrypt_value(
            &key,
            &entry.id,
            &entry.scope,
            &entry.nonce,
            &entry.ciphertext,
        )?;
        let now = now_ms();
        if let Some(e) = file.entries.get_mut(pos) {
            e.last_used_at = Some(now);
            e.use_count = e.use_count.saturating_add(1);
        }
        let _ = self.write_file(file);
        if entry.scope != "system" {
            self.touch();
        }
        Ok(Some(plain))
    }

    pub fn set(&mut self, id: &str, value: &str) -> Result<(), String> {
        self.maybe_auto_lock(now_ms());
        if id.trim().is_empty() || id.len() > 256 || id.chars().any(|c| c.is_control()) {
            return Err("Identifiant de secret invalide.".into());
        }
        let scope = entry_scope(id);
        let key = self.key_for_scope(scope)?;
        let mut file = self.read_file()?;
        let now = now_ms();
        let (nonce, ciphertext) = encrypt_value(&key, id, scope, value)?;
        if let Some(e) = file.entries.iter_mut().find(|e| e.id == id) {
            e.scope = scope.to_string();
            e.nonce = nonce;
            e.ciphertext = ciphertext;
            e.updated_at = now;
        } else {
            file.entries.push(VaultEntry {
                id: id.to_string(),
                scope: scope.to_string(),
                nonce,
                ciphertext,
                created_at: now,
                updated_at: now,
                last_used_at: None,
                use_count: 0,
            });
        }
        self.write_file(file)?;
        if scope != "system" {
            self.touch();
        }
        Ok(())
    }

    pub fn delete(&mut self, id: &str) -> Result<bool, String> {
        self.maybe_auto_lock(now_ms());
        let mut file = self.read_file()?;
        let Some(pos) = file.entries.iter().position(|e| e.id == id) else {
            return Ok(false);
        };
        if file.entries[pos].scope != "system" && self.master_key.is_none() {
            return Err(
                "Coffre de connexions verrouillé : déverrouillez-le dans Connecteurs › Coffre."
                    .into(),
            );
        }
        let entry = file.entries.remove(pos);
        self.write_file(file)?;
        if entry.scope != "system" {
            self.touch();
        }
        Ok(true)
    }

    pub fn list(&mut self) -> Result<Vec<SecretMeta>, String> {
        self.maybe_auto_lock(now_ms());
        let file = self.read_file()?;
        let mut out: Vec<SecretMeta> = file
            .entries
            .iter()
            .map(|e| SecretMeta {
                id: e.id.clone(),
                scope: e.scope.clone(),
                created_at: e.created_at,
                updated_at: e.updated_at,
                last_used_at: e.last_used_at,
                use_count: e.use_count,
                bytes: b64().decode(&e.ciphertext).map(|b| b.len()).unwrap_or(0),
            })
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    /// True when a vault-scoped entry exists for this command/prefix (metadata only, works locked).
    pub fn has_entry(&mut self, id: &str) -> bool {
        self.read_file()
            .map(|f| f.entries.iter().any(|e| e.id == id))
            .unwrap_or(false)
    }

    pub fn has_prefix(&mut self, prefix: &str) -> bool {
        self.read_file()
            .map(|f| f.entries.iter().any(|e| e.id.starts_with(prefix)))
            .unwrap_or(false)
    }

    pub fn status(&mut self) -> Value {
        self.maybe_auto_lock(now_ms());
        let file = self.read_file().ok();
        let entries = file.as_ref().map(|f| f.entries.len()).unwrap_or(0);
        let vault_entries = file
            .as_ref()
            .map(|f| f.entries.iter().filter(|e| e.scope != "system").count())
            .unwrap_or(0);
        let system_entries = entries.saturating_sub(vault_entries);
        let backend = if self.core.use_keyring { "os" } else { "file" };
        json!({
            "available": true,
            "mode": self.mode,
            "locked": self.is_locked(),
            "autoLockMinutes": self.auto_lock_minutes,
            "backend": backend,
            "keyring": self.core.use_keyring,
            "path": self.core.file.to_string_lossy(),
            "entries": entries,
            "vaultEntries": vault_entries,
            "systemEntries": system_entries,
            "updatedAt": file.as_ref().map(|f| f.updated_at),
            "warning": if self.core.use_keyring {
                Value::Null
            } else {
                json!("Trousseau système indisponible : les clés du coffre sont protégées par le fichier vault.key (permissions 600).")
            }
        })
    }

    pub fn unlock(&mut self, passphrase: &str) -> Result<(), String> {
        let file = self.read_file()?;
        if file.mode != "passphrase" {
            self.touch();
            return Ok(());
        }
        let wrapped = file
            .wrapped_key
            .as_ref()
            .ok_or("Clé maîtresse chiffrée absente du coffre.")?;
        let key = unwrap_master_key(passphrase, wrapped)?;
        self.master_key = Some(key);
        self.mode = "passphrase".into();
        self.auto_lock_minutes = file.auto_lock_minutes;
        self.touch();
        Ok(())
    }

    pub fn enable_passphrase(&mut self, passphrase: &str) -> Result<(), String> {
        self.maybe_auto_lock(now_ms());
        if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
            return Err(format!(
                "La phrase secrète du coffre doit contenir au moins {MIN_PASSPHRASE_CHARS} caractères."
            ));
        }
        let Some(master) = self.master_key else {
            return Err("Déverrouillez d'abord le coffre pour modifier sa protection.".into());
        };
        let mut file = self.read_file()?;
        let wrapped = wrap_master_key(passphrase, &master)?;
        file.mode = "passphrase".into();
        file.wrapped_key = Some(wrapped);
        if file.auto_lock_minutes == 0 {
            file.auto_lock_minutes = 15;
        }
        self.write_file(file)?;
        // The auto-unlock key is no longer stored in the keyring / fallback key file.
        self.core.key_delete(KEYRING_MASTER);
        self.mode = "passphrase".into();
        self.auto_lock_minutes = self.read_file()?.auto_lock_minutes;
        self.touch();
        Ok(())
    }

    pub fn disable_passphrase(&mut self, passphrase: &str) -> Result<(), String> {
        let mut file = self.read_file()?;
        if file.mode != "passphrase" {
            return Ok(());
        }
        let wrapped = file
            .wrapped_key
            .as_ref()
            .ok_or("Clé maîtresse chiffrée absente du coffre.")?;
        let key = unwrap_master_key(passphrase, wrapped)?;
        file.mode = "standard".into();
        file.wrapped_key = None;
        self.write_file(file)?;
        self.core.key_set(KEYRING_MASTER, &hex::encode(key))?;
        self.master_key = Some(key);
        self.mode = "standard".into();
        self.touch();
        Ok(())
    }

    pub fn set_auto_lock(&mut self, minutes: u64) -> Result<(), String> {
        let minutes = minutes.min(240);
        let mut file = self.read_file()?;
        file.auto_lock_minutes = minutes;
        self.write_file(file)?;
        self.auto_lock_minutes = minutes;
        self.touch();
        Ok(())
    }

    pub fn verify_integrity(&mut self) -> Result<Value, String> {
        self.maybe_auto_lock(now_ms());
        let file = self.read_file()?;
        let mut checked = 0usize;
        let mut vault_checked = 0usize;
        let mut skipped_locked = 0usize;
        let mut errors: Vec<Value> = Vec::new();
        for entry in &file.entries {
            if entry.scope != "system" && self.master_key.is_none() {
                skipped_locked += 1;
                continue;
            }
            let key = if entry.scope == "system" {
                self.system_key
            } else {
                self.master_key.unwrap()
            };
            checked += 1;
            if entry.scope != "system" {
                vault_checked += 1;
            }
            if let Err(e) = decrypt_value(
                &key,
                &entry.id,
                &entry.scope,
                &entry.nonce,
                &entry.ciphertext,
            ) {
                errors.push(json!({"id": entry.id, "error": e}));
            }
        }
        Ok(json!({
            "ok": errors.is_empty(),
            "checked": checked,
            "vaultChecked": vault_checked,
            "skippedLocked": skipped_locked,
            "complete": skipped_locked == 0,
            "errors": errors,
        }))
    }

    pub fn export(&mut self, passphrase: &str) -> Result<(String, usize), String> {
        self.maybe_auto_lock(now_ms());
        if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
            return Err(format!(
                "Le mot de passe d'export doit contenir au moins {MIN_PASSPHRASE_CHARS} caractères."
            ));
        }
        let file = self.read_file()?;
        if let Some(master) = self.master_key {
            let _ = master;
        } else if file.entries.iter().any(|e| e.scope != "system") {
            return Err("Déverrouillez le coffre avant de l'exporter.".into());
        }
        let mut entries = Vec::with_capacity(file.entries.len());
        for entry in &file.entries {
            let key = self.key_for_scope(&entry.scope)?;
            let value = decrypt_value(
                &key,
                &entry.id,
                &entry.scope,
                &entry.nonce,
                &entry.ciphertext,
            )?;
            entries.push(ExportEntry {
                id: entry.id.clone(),
                scope: entry.scope.clone(),
                value,
                created_at: entry.created_at,
                updated_at: entry.updated_at,
                last_used_at: entry.last_used_at,
                use_count: entry.use_count,
            });
        }
        let count = entries.len();
        let plain = ExportPlain {
            format: "wroom-connections-vault-export".into(),
            version: 1,
            exported_at: now_ms(),
            entries,
        };
        let plain_bytes = serde_json::to_vec(&plain).map_err(|e| e.to_string())?;
        let salt = random_bytes::<16>();
        let nonce_bytes = random_bytes::<12>();
        let key = derive_key(passphrase, &salt, KDF_MEM_KIB, KDF_ITERS, KDF_PARALLELISM)?;
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| format!("Chiffrement : {e}"))?;
        let ciphertext = cipher
            .encrypt(
                Nonce::from_slice(&nonce_bytes),
                Payload {
                    msg: &plain_bytes,
                    aad: b"wroom-vault-export-v1",
                },
            )
            .map_err(|_| "Export chiffré impossible.".to_string())?;
        let envelope = ExportEnvelope {
            format: "wroom-connections-vault".into(),
            version: 1,
            created_at: now_ms(),
            kdf: "argon2id".into(),
            salt: b64().encode(salt),
            nonce: b64().encode(nonce_bytes),
            ciphertext: b64().encode(ciphertext),
            m_cost_kib: KDF_MEM_KIB,
            t_cost: KDF_ITERS,
            p_cost: KDF_PARALLELISM,
        };
        let out = serde_json::to_string_pretty(&envelope).map_err(|e| e.to_string())?;
        Ok((out, count))
    }

    pub fn import(&mut self, blob: &str, passphrase: &str) -> Result<Value, String> {
        self.maybe_auto_lock(now_ms());
        let env: ExportEnvelope =
            serde_json::from_str(blob).map_err(|e| format!("Export de coffre invalide : {e}"))?;
        if env.format != "wroom-connections-vault" || env.version != 1 {
            return Err("Format d'export de coffre non pris en charge.".into());
        }
        if env.kdf != "argon2id" {
            return Err("KDF d'export non pris en charge.".into());
        }
        let salt = b64()
            .decode(&env.salt)
            .map_err(|_| "Sel d'export invalide.".to_string())?;
        let nonce = b64()
            .decode(&env.nonce)
            .map_err(|_| "Nonce d'export invalide.".to_string())?;
        if nonce.len() != 12 {
            return Err("Nonce d'export invalide.".into());
        }
        let ciphertext = b64()
            .decode(&env.ciphertext)
            .map_err(|_| "Contenu d'export invalide.".to_string())?;
        let key = derive_key(
            passphrase,
            &salt,
            env.m_cost_kib.max(1024),
            env.t_cost.max(1),
            env.p_cost.max(1),
        )?;
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| format!("Déchiffrement : {e}"))?;
        let plain = cipher
            .decrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &ciphertext,
                    aad: b"wroom-vault-export-v1",
                },
            )
            .map_err(|_| "Mot de passe d'export incorrect ou fichier altéré.".to_string())?;
        let export: ExportPlain = serde_json::from_slice(&plain)
            .map_err(|e| format!("Contenu d'export invalide : {e}"))?;
        if export.format != "wroom-connections-vault-export" || export.version != 1 {
            return Err("Format d'export non pris en charge.".into());
        }
        if self.mode == "passphrase"
            && self.master_key.is_none()
            && export
                .entries
                .iter()
                .any(|e| entry_scope(&e.id) != "system")
        {
            return Err("Déverrouillez le coffre avant d'importer des secrets.".into());
        }
        let mut file = self.read_file()?;
        let mut imported = 0usize;
        let mut updated = 0usize;
        let mut skipped = 0usize;
        let now = now_ms();
        for item in export.entries {
            if item.id.trim().is_empty()
                || item.id.len() > 256
                || item.id.chars().any(|c| c.is_control())
            {
                skipped += 1;
                continue;
            }
            let scope = entry_scope(&item.id);
            if let Some(existing) = file.entries.iter().find(|e| e.id == item.id) {
                if existing.updated_at > item.updated_at {
                    skipped += 1;
                    continue;
                }
                let key = if scope == "system" {
                    self.system_key
                } else {
                    match self.master_key {
                        Some(k) => k,
                        None => {
                            skipped += 1;
                            continue;
                        }
                    }
                };
                let (nonce, ciphertext) = encrypt_value(&key, &item.id, scope, &item.value)?;
                if let Some(e) = file.entries.iter_mut().find(|e| e.id == item.id) {
                    e.scope = scope.to_string();
                    e.nonce = nonce;
                    e.ciphertext = ciphertext;
                    e.updated_at = item.updated_at.max(now);
                }
                updated += 1;
            } else {
                let key = if scope == "system" {
                    self.system_key
                } else {
                    match self.master_key {
                        Some(k) => k,
                        None => {
                            skipped += 1;
                            continue;
                        }
                    }
                };
                let (nonce, ciphertext) = encrypt_value(&key, &item.id, scope, &item.value)?;
                file.entries.push(VaultEntry {
                    id: item.id,
                    scope: scope.to_string(),
                    nonce,
                    ciphertext,
                    created_at: item.created_at.max(1),
                    updated_at: item.updated_at.max(now),
                    last_used_at: item.last_used_at,
                    use_count: item.use_count,
                });
                imported += 1;
            }
        }
        self.write_file(file)?;
        self.touch();
        Ok(
            json!({"imported": imported, "updated": updated, "skipped": skipped, "total": imported + updated + skipped}),
        )
    }
}

// ---------------------------------------------------------------- global session

static GLOBAL: OnceLock<Mutex<Option<VaultSession>>> = OnceLock::new();

fn global_slot() -> &'static Mutex<Option<VaultSession>> {
    GLOBAL.get_or_init(|| Mutex::new(None))
}

fn with_global<R>(f: impl FnOnce(&mut VaultSession) -> Result<R, String>) -> Result<R, String> {
    let mut slot = global_slot().lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_none() {
        *slot = Some(VaultSession::open(VaultCore::production())?);
    }
    let session = slot.as_mut().expect("session");
    session.maybe_auto_lock(now_ms());
    f(session)
}

/// Safe status in unit tests (never touches the user's real config/keyring).
pub fn status() -> Value {
    if cfg!(test) {
        return json!({
            "available": true,
            "mode": "standard",
            "locked": false,
            "autoLockMinutes": 15,
            "backend": "test",
            "keyring": true,
            "path": "",
            "entries": 0,
            "vaultEntries": 0,
            "systemEntries": 0,
            "updatedAt": null,
            "warning": Value::Null
        });
    }
    match with_global(|s| Ok(s.status())) {
        Ok(v) => v,
        Err(e) => json!({"available": false, "error": e, "locked": true}),
    }
}

pub fn get(id: &str) -> Result<Option<String>, String> {
    if cfg!(test) {
        return Ok(None);
    }
    with_global(|s| s.get(id))
}

pub fn set(id: &str, value: &str) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    with_global(|s| s.set(id, value))
}

pub fn delete(id: &str) -> Result<bool, String> {
    if cfg!(test) {
        return Ok(false);
    }
    with_global(|s| s.delete(id))
}

pub fn list() -> Result<Vec<SecretMeta>, String> {
    if cfg!(test) {
        return Ok(Vec::new());
    }
    with_global(|s| s.list())
}

pub fn has_entry(id: &str) -> bool {
    if cfg!(test) {
        return false;
    }
    with_global(|s| Ok(s.has_entry(id))).unwrap_or(false)
}

pub fn has_prefix(prefix: &str) -> bool {
    if cfg!(test) {
        return false;
    }
    with_global(|s| Ok(s.has_prefix(prefix))).unwrap_or(false)
}

pub fn locked() -> bool {
    if cfg!(test) {
        return false;
    }
    with_global(|s| Ok(s.is_locked())).unwrap_or(true)
}

pub fn unlocked_master_key_hex() -> Option<String> {
    if cfg!(test) {
        return None;
    }
    with_global(|s| Ok(s.master_key_hex())).ok().flatten()
}

pub fn adopt_master_key_hex(raw: &str) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    with_global(|s| s.adopt_master_key_hex(raw))
}

pub fn lock_memory() {
    if cfg!(test) {
        return;
    }
    let _ = with_global(|s| {
        s.lock_memory();
        Ok(())
    });
}

pub fn unlock(passphrase: &str) -> Result<Value, String> {
    if cfg!(test) {
        return Ok(status());
    }
    with_global(|s| {
        s.unlock(passphrase)?;
        Ok(s.status())
    })
}

pub fn enable_passphrase(passphrase: &str) -> Result<Value, String> {
    if cfg!(test) {
        return Ok(status());
    }
    with_global(|s| {
        s.enable_passphrase(passphrase)?;
        Ok(s.status())
    })
}

pub fn disable_passphrase(passphrase: &str) -> Result<Value, String> {
    if cfg!(test) {
        return Ok(status());
    }
    with_global(|s| {
        s.disable_passphrase(passphrase)?;
        Ok(s.status())
    })
}

pub fn set_auto_lock(minutes: u64) -> Result<Value, String> {
    if cfg!(test) {
        return Ok(status());
    }
    with_global(|s| {
        s.set_auto_lock(minutes)?;
        Ok(s.status())
    })
}

pub fn verify_integrity() -> Result<Value, String> {
    if cfg!(test) {
        return Ok(
            json!({"ok": true, "checked": 0, "vaultChecked": 0, "skippedLocked": 0, "complete": true, "errors": []}),
        );
    }
    with_global(|s| s.verify_integrity())
}

pub fn export(passphrase: &str) -> Result<(String, usize), String> {
    if cfg!(test) {
        return Err("Coffre de connexions indisponible en test.".into());
    }
    with_global(|s| s.export(passphrase))
}

pub fn import(blob: &str, passphrase: &str) -> Result<(Value, Value), String> {
    if cfg!(test) {
        return Ok((
            json!({"imported": 0, "updated": 0, "skipped": 0, "total": 0}),
            status(),
        ));
    }
    let res = with_global(|s| s.import(blob, passphrase))?;
    let status = with_global(|s| Ok(s.status()))?;
    Ok((res, status))
}

pub fn lock() -> Result<Value, String> {
    if cfg!(test) {
        return Ok(status());
    }
    with_global(|s| {
        s.lock_memory();
        Ok(s.status())
    })
}

/// Periodic auto-lock tick. Returns true only when the vault just transitioned to locked so
/// the caller can push the lock to the isolated worker without spawning it needlessly.
pub fn tick_auto_lock() -> bool {
    if cfg!(test) {
        return false;
    }
    with_global(|s| {
        let was_locked = s.is_locked();
        s.maybe_auto_lock(now_ms());
        Ok(!was_locked && s.is_locked())
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_session() -> (VaultSession, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "wroom-cvault-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        let session = VaultSession::open(VaultCore::at(&dir)).unwrap();
        (session, dir)
    }

    #[test]
    fn stores_encrypted_values_with_metadata_and_integrity() {
        let (mut s, dir) = test_session();
        s.set("connector:con_1:token", "s3cr3t-token").unwrap();
        s.set("agentDbKey", &"ab".repeat(32)).unwrap();
        let raw = fs::read_to_string(dir.join(VAULT_FILE)).unwrap();
        assert!(!raw.contains("s3cr3t-token"));
        assert!(!raw.contains(&"ab".repeat(32)));
        assert!(raw.contains("connector:con_1:token"));
        assert_eq!(
            s.get("connector:con_1:token").unwrap().as_deref(),
            Some("s3cr3t-token")
        );
        let metas = s.list().unwrap();
        let meta = metas
            .iter()
            .find(|m| m.id == "connector:con_1:token")
            .unwrap();
        assert_eq!(meta.scope, "vault");
        assert_eq!(meta.use_count, 1);
        assert!(meta.last_used_at.is_some());
        let integrity = s.verify_integrity().unwrap();
        assert_eq!(integrity["ok"], true);
        assert_eq!(integrity["checked"], 2);
        // Wrong key scope / tampered ciphertext is detected.
        let mut file = s.read_file().unwrap();
        file.entries[0].ciphertext = b64().encode(b"tampered");
        s.write_file(file).unwrap();
        let integrity = s.verify_integrity().unwrap();
        assert_eq!(integrity["ok"], false);
        assert_eq!(integrity["errors"].as_array().unwrap().len(), 1);
        drop(s);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn passphrase_mode_locks_unlocks_and_auto_locks() {
        let (mut s, dir) = test_session();
        s.set("connector:con_1:token", "tok").unwrap();
        s.enable_passphrase("phrase-tres-solide").unwrap();
        assert_eq!(s.status()["mode"], "passphrase");
        assert!(!s.status()["locked"].as_bool().unwrap());
        s.lock_memory();
        assert_eq!(s.status()["locked"], true);
        assert!(s
            .get("connector:con_1:token")
            .unwrap_err()
            .contains("verrouillé"));
        // System scope stays readable while the connection vault is locked.
        s.set("agentDbKey", &"cd".repeat(32)).unwrap();
        assert!(s.get("agentDbKey").unwrap().is_some());
        assert!(s
            .unlock("mauvaise-phrase")
            .unwrap_err()
            .contains("incorrecte"));
        assert!(s.status()["locked"].as_bool().unwrap());
        s.unlock("phrase-tres-solide").unwrap();
        assert_eq!(
            s.get("connector:con_1:token").unwrap().as_deref(),
            Some("tok")
        );
        // Auto-lock after inactivity (2 minutes configured, simulate elapsed time).
        s.set_auto_lock(2).unwrap();
        s.last_activity_ms = now_ms() - 3 * 60_000;
        s.maybe_auto_lock(now_ms());
        assert_eq!(s.status()["locked"], true);
        // Reopen from disk in passphrase mode starts locked.
        s.unlock("phrase-tres-solide").unwrap();
        drop(s);
        let mut reopened = VaultSession::open(VaultCore::at(&dir)).unwrap();
        assert!(reopened.is_locked());
        reopened.unlock("phrase-tres-solide").unwrap();
        assert_eq!(
            reopened.get("connector:con_1:token").unwrap().as_deref(),
            Some("tok")
        );
        // Disabling the passphrase restores automatic unlock.
        reopened.disable_passphrase("phrase-tres-solide").unwrap();
        assert_eq!(reopened.status()["mode"], "standard");
        let auto = VaultSession::open(VaultCore::at(&dir)).unwrap();
        assert!(!auto.is_locked());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_import_roundtrip_encrypts_entries() {
        let (mut s, dir) = test_session();
        s.set("connector:con_1:token", "export-me").unwrap();
        let (blob, count) = s.export("mot-de-passe-export").unwrap();
        assert_eq!(count, 1);
        assert!(!blob.contains("export-me"));
        assert!(s.import(&blob, "mauvais").is_err());
        // Import into a fresh vault (new file).
        let dir2 = std::env::temp_dir().join(format!(
            "wroom-cvault-import-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir2).unwrap();
        let mut s2 = VaultSession::open(VaultCore::at(&dir2)).unwrap();
        let res = s2.import(&blob, "mot-de-passe-export").unwrap();
        assert_eq!(res["imported"], 1);
        assert_eq!(
            s2.get("connector:con_1:token").unwrap().as_deref(),
            Some("export-me")
        );
        // Re-import older copy is skipped, newer value updates.
        let res2 = s2.import(&blob, "mot-de-passe-export").unwrap();
        assert_eq!(res2["skipped"], 1);
        drop(s2);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&dir2);
    }

    #[test]
    fn migrates_legacy_plaintext_secrets_file_and_removes_it() {
        let dir = std::env::temp_dir().join(format!(
            "wroom-cvault-legacy-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(LEGACY_FILE),
            r#"{"connector:con_legacy:token":"legacy-token","agentDbKey":"efefefefefefefefefefefefefefefefefefefefefefefefefefefefefefefef"}"#,
        )
        .unwrap();
        let mut s = VaultSession::open(VaultCore::at(&dir)).unwrap();
        assert_eq!(
            s.get("connector:con_legacy:token").unwrap().as_deref(),
            Some("legacy-token")
        );
        assert!(s.get("agentDbKey").unwrap().is_some());
        assert!(!dir.join(LEGACY_FILE).exists());
        let raw = fs::read_to_string(dir.join(VAULT_FILE)).unwrap();
        assert!(!raw.contains("legacy-token"));
        drop(s);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scoped_access_matches_owner() {
        assert!(scope_allows("connector:abc", "connector:abc:token"));
        assert!(!scope_allows("connector:abc", "connector:other:token"));
        assert!(scope_allows("mcp:m1", "mcp:m1:headers"));
        assert!(!scope_allows("mcp:m1", "mcp:m2:env"));
        assert!(scope_allows("global", "prv_123"));
        assert_eq!(entry_scope("agentDbKey"), "system");
        assert_eq!(entry_scope("connector:abc:token"), "vault");
        assert_eq!(entry_scope("prv_123"), "vault");
    }
}
