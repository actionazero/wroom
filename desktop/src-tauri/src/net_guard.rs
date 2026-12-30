//! URL safety checks for tools and connectors: blocks localhost/private/link-local targets (SSRF).
use std::net::IpAddr;

pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            v.is_loopback()
                || v.is_private()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 CGNAT
                || o[0] >= 240
        }
        IpAddr::V6(v) => {
            v.is_loopback()
                || v.is_unspecified()
                || v.is_multicast()
                || ((v.segments()[0] & 0xfe00) == 0xfc00)
                || ((v.segments()[0] & 0xffc0) == 0xfe80)
                || v.to_ipv4_mapped()
                    .map(|x| is_blocked_ip(IpAddr::V4(x)))
                    .unwrap_or(false)
        }
    }
}

pub fn blocked_hostname(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h == "localhost"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h.ends_with(".internal")
        || h == "metadata.google.internal"
}

/// Returns the matching domain if `host` equals or is a subdomain of an entry in the list.
pub fn matched_domain(host: &str, list: &str) -> Option<String> {
    let h = host
        .trim()
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if h.is_empty() {
        return None;
    }
    for raw in list.split([',', '\n', ';']) {
        let d = raw
            .trim()
            .trim_start_matches("*.")
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if d.is_empty() {
            continue;
        }
        if h == d || h.ends_with(&format!(".{d}")) {
            return Some(d);
        }
    }
    None
}

/// Returns the matching blocked domain if the URL host matches the comma/newline separated deny list.
pub fn blocked_domain(url: &str, list: &str) -> Option<String> {
    let u = reqwest::Url::parse(url).ok()?;
    let host = u.host_str()?.to_string();
    matched_domain(&host, list)
}

/// Resolves a host once for DNS-pinned outbound connections. All resolved addresses are checked
/// against the SSRF block list unless private network access is explicitly enabled.
pub async fn resolve_pinned(
    host: &str,
    port: u16,
    allow_private: bool,
) -> Result<Vec<std::net::SocketAddr>, String> {
    let host = host.trim().trim_matches(['[', ']']).to_string();
    if host.is_empty() {
        return Err("Hôte vide.".into());
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if !allow_private && is_blocked_ip(ip) {
            return Err(format!(
                "Accès refusé à l'adresse privée/local {ip} (activez « Autoriser le réseau local » si nécessaire)."
            ));
        }
        return Ok(vec![std::net::SocketAddr::new(ip, port)]);
    }
    if !allow_private && blocked_hostname(&host) {
        return Err(format!(
            "Accès refusé à l'hôte local « {host} » (activez « Autoriser le réseau local » dans les réglages agent si nécessaire)."
        ));
    }
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|e| format!("Résolution DNS impossible pour « {host} » : {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("Aucune adresse résolue pour « {host} »."));
    }
    if !allow_private {
        for addr in &addrs {
            if is_blocked_ip(addr.ip()) {
                return Err(format!(
                    "Accès refusé : « {host} » résout vers une adresse privée/local ({}).",
                    addr.ip()
                ));
            }
        }
    }
    Ok(addrs)
}

pub fn validate_url_syntax(url: &str) -> Result<reqwest::Url, String> {
    let u = reqwest::Url::parse(url.trim()).map_err(|e| format!("URL invalide : {e}"))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err("URL refusée : seuls http:// et https:// sont autorisés.".into());
    }
    if u.host_str().is_none() {
        return Err("URL sans hôte.".into());
    }
    Ok(u)
}

pub async fn check_url(url: &str, allow_private: bool) -> Result<reqwest::Url, String> {
    let u = validate_url_syntax(url)?;
    if allow_private {
        return Ok(u);
    }
    let host = u.host_str().unwrap_or("");
    if blocked_hostname(host) {
        return Err(format!("Accès refusé à l'hôte local « {host} » (activez « Autoriser le réseau local » dans les réglages agent si nécessaire)."));
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(format!("Accès refusé à l'adresse privée/local {ip} (activez « Autoriser le réseau local » si nécessaire)."));
        }
    }
    let port = u
        .port_or_known_default()
        .unwrap_or(if u.scheme() == "https" { 443 } else { 80 });
    if let Ok(addrs) = tokio::net::lookup_host((host, port)).await {
        for a in addrs {
            if is_blocked_ip(a.ip()) {
                return Err(format!(
                    "Accès refusé : « {host} » résout vers une adresse privée/local ({}).",
                    a.ip()
                ));
            }
        }
    }
    Ok(u)
}

pub fn client(timeout_s: u64, allow_private: bool) -> reqwest::Client {
    let policy = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() > 5 {
            return attempt.error("trop de redirections");
        }
        let u = attempt.url();
        if !matches!(u.scheme(), "http" | "https") {
            return attempt.error("redirection vers un schéma refusé");
        }
        if !allow_private {
            if let Some(h) = u.host_str() {
                if blocked_hostname(h) {
                    return attempt.error("redirection vers un hôte local refusée");
                }
                if let Ok(ip) = h.parse::<IpAddr>() {
                    if is_blocked_ip(ip) {
                        return attempt.error("redirection vers une adresse privée refusée");
                    }
                }
            }
        }
        attempt.follow()
    });
    let builder = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_s))
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Wroom/0.6")
        .redirect(policy);
    crate::egress::apply_proxy(builder)
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

pub fn allow_private(store: &crate::agent_db::AgentStore) -> bool {
    store
        .kv_get("allowPrivateNetwork")
        .map(|v| v == "true")
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_private_and_local_addresses() {
        for ip in [
            "127.0.0.1",
            "10.0.0.5",
            "172.16.0.2",
            "192.168.1.10",
            "169.254.169.254",
            "100.64.0.1",
            "224.0.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(is_blocked_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "93.184.216.34", "2606:4700:4700::1111"] {
            assert!(!is_blocked_ip(ip.parse().unwrap()), "{ip}");
        }
        assert!(blocked_hostname("localhost"));
        assert!(blocked_hostname("service.local"));
        assert!(blocked_hostname("db.internal"));
        assert!(!blocked_hostname("example.com"));
        assert_eq!(
            blocked_domain("https://sub.bad.example/path", "bad.example, other.org"),
            Some("bad.example".into())
        );
        assert_eq!(
            blocked_domain("https://bad.example/path", "*.bad.example"),
            Some("bad.example".into())
        );
        assert!(blocked_domain("https://good.example/", "bad.example").is_none());
        assert_eq!(
            matched_domain("Sub.Example.COM.", "example.com"),
            Some("example.com".into())
        );
        assert!(matched_domain("notexample.com", "example.com").is_none());
    }

    #[tokio::test]
    async fn refuses_local_urls_unless_allowed() {
        assert!(check_url("http://127.0.0.1:8080/x", false).await.is_err());
        assert!(check_url("http://localhost/x", false).await.is_err());
        assert!(check_url("file:///etc/passwd", true).await.is_err());
        assert!(check_url("http://127.0.0.1:8080/x", true).await.is_ok());
        assert!(check_url("https://example.com/", false).await.is_ok());
    }

    #[tokio::test]
    async fn resolve_pinned_blocks_private_resolution() {
        assert!(resolve_pinned("127.0.0.1", 80, false).await.is_err());
        assert!(resolve_pinned("localhost", 80, false).await.is_err());
        assert_eq!(
            resolve_pinned("10.0.0.1", 443, false)
                .await
                .unwrap_err()
                .contains("privée"),
            true
        );
        let addrs = resolve_pinned("127.0.0.1", 8080, true).await.unwrap();
        assert_eq!(addrs[0].port(), 8080);
        assert!(addrs[0].ip().is_loopback());
    }
}
