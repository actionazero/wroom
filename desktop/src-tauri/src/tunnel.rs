//! Optional public tunnel helper for remote/mobile access and Meta webhooks:
//! quick tunnel via `cloudflared` (trycloudflare.com) or Tailscale IP fallback.
use crate::sandbox::binary_available;
use serde_json::{json, Value};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

struct TunnelState {
    child: Option<tokio::process::Child>,
    url: String,
    kind: String,
    port: u16,
    note: String,
}

fn state() -> &'static tokio::sync::Mutex<Option<TunnelState>> {
    static ST: OnceLock<tokio::sync::Mutex<Option<TunnelState>>> = OnceLock::new();
    ST.get_or_init(|| tokio::sync::Mutex::new(None))
}

/// Extracts a trycloudflare.com URL from a cloudflared log line.
pub fn extract_cloudflared_url(line: &str) -> Option<String> {
    let idx = line.find("https://")?;
    let rest = &line[idx + "https://".len()..];
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '/')))
        .unwrap_or(rest.len());
    let host = rest[..end].trim_end_matches('/');
    if host.ends_with(".trycloudflare.com") && host.len() > ".trycloudflare.com".len() {
        Some(format!("https://{host}"))
    } else {
        None
    }
}

pub async fn status() -> Value {
    let (running, url, kind, port, note) = {
        let guard = state().lock().await;
        match guard.as_ref() {
            Some(st) => (
                true,
                st.url.clone(),
                st.kind.clone(),
                st.port,
                st.note.clone(),
            ),
            None => (false, String::new(), String::new(), 0, String::new()),
        }
    };
    json!({
        "running": running, "url": url, "kind": kind, "port": port, "note": note,
        "hasCloudflared": binary_available("cloudflared"),
        "hasTailscale": binary_available("tailscale"),
    })
}

pub async fn start(port: u16) -> Result<Value, String> {
    {
        let guard = state().lock().await;
        if let Some(st) = guard.as_ref() {
            if !st.url.is_empty() {
                return Ok(
                    json!({"url": st.url, "kind": st.kind, "note": st.note, "port": st.port}),
                );
            }
        }
    }
    if binary_available("cloudflared") {
        let mut cmd = tokio::process::Command::new("cloudflared");
        cmd.args([
            "tunnel",
            "--url",
            &format!("http://127.0.0.1:{port}"),
            "--no-autoupdate",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
        #[cfg(unix)]
        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Lancement cloudflared impossible : {e}"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or("stderr cloudflared indisponible")?;
        let (tx, rx) = tokio::sync::oneshot::channel::<String>();
        tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, BufReader};
            let mut lines = BufReader::new(stderr).lines();
            let mut tx = Some(tx);
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(url) = extract_cloudflared_url(&line) {
                    if let Some(sender) = tx.take() {
                        let _ = sender.send(url);
                    }
                }
            }
        });
        match tokio::time::timeout(Duration::from_secs(30), rx).await {
            Ok(Ok(url)) => {
                let note = "Tunnel Cloudflare rapide (temporaire) : ajoutez /app ou /v1/connectors/whatsapp/webhook à cette URL.".to_string();
                *state().lock().await = Some(TunnelState {
                    child: Some(child),
                    url: url.clone(),
                    kind: "cloudflared".into(),
                    port,
                    note: note.clone(),
                });
                Ok(json!({"url": url, "kind": "cloudflared", "note": note, "port": port}))
            }
            _ => {
                let _ = child.start_kill();
                Err("cloudflared n'a pas fourni d'URL publique à temps (vérifiez la connexion réseau).".into())
            }
        }
    } else if binary_available("tailscale") {
        let out = tokio::time::timeout(
            Duration::from_secs(8),
            tokio::process::Command::new("tailscale")
                .args(["ip", "-4"])
                .output(),
        )
        .await
        .map_err(|_| "tailscale ip -4 : délai dépassé.".to_string())?
        .map_err(|e| format!("tailscale : {e}"))?;
        let ip = String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        if !out.status.success() || ip.is_empty() {
            return Err("Tailscale n'est pas connecté sur cette machine.".into());
        }
        let url = format!("http://{ip}:{port}");
        let note = "Accès via votre tailnet Tailscale : l'appareil distant doit être connecté au même tailnet.".to_string();
        Ok(json!({"url": url, "kind": "tailscale", "note": note, "port": port}))
    } else {
        Err("Aucun outil de tunnel trouvé : installez cloudflared (pacman -S cloudflared) ou tailscale (pacman -S tailscale).".into())
    }
}

pub async fn stop() {
    let mut guard = state().lock().await;
    if let Some(mut st) = guard.take() {
        if let Some(mut child) = st.child.take() {
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
        }
    }
}

pub fn stop_now() {
    if let Ok(mut guard) = state().try_lock() {
        if let Some(mut st) = guard.take() {
            if let Some(mut child) = st.child.take() {
                let _ = child.start_kill();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_trycloudflare_url() {
        let line = "2026-12-29T12:00:00Z INF |  https://gentle-blue-river-123.trycloudflare.com  |";
        assert_eq!(
            extract_cloudflared_url(line).as_deref(),
            Some("https://gentle-blue-river-123.trycloudflare.com")
        );
        assert!(extract_cloudflared_url("https://example.com").is_none());
        assert!(extract_cloudflared_url("no url").is_none());
    }
}
