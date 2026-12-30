//! Web Push (VAPID + aes128gcm) for the installable PWA, even when the app is closed.
use crate::agent_db::AgentStore;
use base64::Engine;
use p256::ecdsa::SigningKey;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use serde_json::{json, Value};
use web_push::{
    ContentEncoding, HyperWebPushClient, SubscriptionInfo, VapidSignatureBuilder, WebPushClient,
    WebPushMessageBuilder,
};

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;
const SUBS_KEY: &str = "webPushSubscriptions";
const VAPID_PRIVATE: &str = "webPushVapidPrivate";

fn public_from_private(private_b64: &str) -> Option<String> {
    let raw = B64.decode(private_b64).ok()?;
    let secret = p256::SecretKey::from_slice(&raw).ok()?;
    let public = secret.public_key();
    Some(B64.encode(public.to_encoded_point(false).as_bytes()))
}

/// Returns (private_key_b64url, public_key_b64url), generating a VAPID pair on first use.
pub fn ensure_keys(store: &AgentStore) -> Result<(String, String), String> {
    if let Some(private) = crate::secrets::get_secret(VAPID_PRIVATE).filter(|s| !s.is_empty()) {
        if let Some(public) = public_from_private(&private) {
            if store.kv_get("webPushVapidPublic").as_deref() != Some(public.as_str()) {
                let _ = store.kv_set("webPushVapidPublic", &public);
            }
            return Ok((private, public));
        }
    }
    let signing = SigningKey::random(&mut rand::rngs::OsRng);
    let private = B64.encode(signing.to_bytes());
    let public = B64.encode(signing.verifying_key().to_encoded_point(false).as_bytes());
    crate::secrets::set_secret(VAPID_PRIVATE, &private)?;
    store.kv_set("webPushVapidPublic", &public)?;
    Ok((private, public))
}

pub fn public_key(store: &AgentStore) -> Result<String, String> {
    ensure_keys(store).map(|(_, public)| public)
}

fn subscriptions(store: &AgentStore) -> Vec<Value> {
    store
        .kv_get(SUBS_KEY)
        .and_then(|raw| serde_json::from_str::<Vec<Value>>(&raw).ok())
        .unwrap_or_default()
}

fn save_subscriptions(store: &AgentStore, subs: &[Value]) -> Result<(), String> {
    store.kv_set(
        SUBS_KEY,
        &serde_json::to_string(subs).unwrap_or_else(|_| "[]".into()),
    )
}

pub fn subscribe(store: &AgentStore, sub: &Value) -> Result<usize, String> {
    let endpoint = sub
        .get("endpoint")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if !endpoint.starts_with("https://") {
        return Err("Endpoint push invalide (HTTPS requis).".into());
    }
    let keys = sub.get("keys").cloned().unwrap_or(Value::Null);
    let p256dh = keys.get("p256dh").and_then(|v| v.as_str()).unwrap_or("");
    let auth = keys.get("auth").and_then(|v| v.as_str()).unwrap_or("");
    if p256dh.is_empty() || auth.is_empty() {
        return Err("Clés push manquantes.".into());
    }
    let mut list = subscriptions(store);
    list.retain(|s| s.get("endpoint").and_then(|v| v.as_str()) != Some(endpoint));
    list.insert(
        0,
        json!({"endpoint": endpoint, "keys": {"p256dh": p256dh, "auth": auth}}),
    );
    list.truncate(10);
    save_subscriptions(store, &list)?;
    Ok(list.len())
}

pub fn unsubscribe(store: &AgentStore, endpoint: &str) -> Result<usize, String> {
    let mut list = subscriptions(store);
    list.retain(|s| s.get("endpoint").and_then(|v| v.as_str()) != Some(endpoint));
    save_subscriptions(store, &list)?;
    Ok(list.len())
}

/// Sends a notification to every subscribed PWA device. Returns counts (sent, removed, failed).
pub async fn send(store: &AgentStore, title: &str, body: &str, tag: &str) -> Value {
    send_with_data(store, title, body, tag, Value::Null).await
}

/// Like `send`, with extra JSON fields merged into the notification payload (e.g. approvalId
/// for actionable approval notifications handled by the PWA service worker).
pub async fn send_with_data(
    store: &AgentStore,
    title: &str,
    body: &str,
    tag: &str,
    extra: Value,
) -> Value {
    let subs = subscriptions(store);
    if subs.is_empty() {
        return json!({"sent": 0, "failed": 0, "removed": 0, "subscriptions": 0});
    }
    let Ok((private, _public)) = ensure_keys(store) else {
        return json!({"sent": 0, "failed": subs.len(), "removed": 0, "subscriptions": subs.len(), "error": "Clés VAPID indisponibles"});
    };
    let mut payload_value = json!({
        "title": title,
        "body": crate::sandbox::truncate_chars(body, 600),
        "tag": tag,
        "icon": "/app/icon.png",
        "url": "/app",
    });
    if let (Some(dst), Some(src)) = (payload_value.as_object_mut(), extra.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    let payload = payload_value.to_string();
    let payload_bytes = payload.as_bytes();
    let client = HyperWebPushClient::new();
    let mut sent = 0usize;
    let mut failed = 0usize;
    let mut removed = 0usize;
    let mut keep = Vec::new();
    for sub in &subs {
        let endpoint = sub.get("endpoint").and_then(|v| v.as_str()).unwrap_or("");
        let p256dh = sub
            .pointer("/keys/p256dh")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let auth = sub
            .pointer("/keys/auth")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if endpoint.is_empty() || p256dh.is_empty() || auth.is_empty() {
            removed += 1;
            continue;
        }
        let info = SubscriptionInfo::new(endpoint, p256dh, auth);
        let built = (|| -> Result<web_push::WebPushMessage, String> {
            let mut builder = WebPushMessageBuilder::new(&info);
            builder.set_ttl(86_400);
            let mut sig =
                VapidSignatureBuilder::from_base64(&private, &info).map_err(|e| e.to_string())?;
            sig.add_claim("sub", "mailto:wroom@actionazero.local");
            let signature = sig.build().map_err(|e| e.to_string())?;
            builder.set_vapid_signature(signature);
            builder.set_payload(ContentEncoding::Aes128Gcm, payload_bytes);
            builder.build().map_err(|e| e.to_string())
        })();
        let result = match built {
            Ok(msg) => {
                match tokio::time::timeout(std::time::Duration::from_secs(12), client.send(msg))
                    .await
                {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(_) => Err("timeout".to_string()),
                }
            }
            Err(e) => Err(e),
        };
        match result {
            Ok(()) => {
                sent += 1;
                keep.push(sub.clone());
            }
            Err(err) => {
                if err.contains("404") || err.contains("410") || err.to_lowercase().contains("gone")
                {
                    removed += 1;
                } else {
                    failed += 1;
                    keep.push(sub.clone());
                }
            }
        }
    }
    let _ = save_subscriptions(store, &keep);
    json!({"sent": sent, "failed": failed, "removed": removed, "subscriptions": keep.len()})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_public_key_from_raw_private_key() {
        let signing = SigningKey::random(&mut rand::rngs::OsRng);
        let private = B64.encode(signing.to_bytes());
        let public = public_from_private(&private).unwrap();
        let expected = B64.encode(signing.verifying_key().to_encoded_point(false).as_bytes());
        assert_eq!(public, expected);
        assert_eq!(B64.decode(&public).unwrap().len(), 65);
    }
}
