//! Local egress proxy (HTTP L7 + CONNECT L4) for agent-controlled network access.
//!
//! Listens on 127.0.0.1 only. Enforces live rules from `agent.db`:
//! - blocked domains (`blockedDomains`) and optional allow-list (`egressAllowedDomains`);
//! - blocked HTTP methods (`egressBlockedMethods`) plus built-in TRACE/TRACK denial;
//! - localhost/private/link-local SSRF protection unless `allowPrivateNetwork` is enabled;
//! - DNS pinning: the hostname is resolved once, all resolved addresses are validated, and the
//!   upstream connection is made to the validated SocketAddr (no second resolution);
//! - redirects are never followed by the proxy: clients issue a new request that is checked again;
//! - every request is logged in the audit journal (kind `egress`) without headers or query strings.
use crate::agent_db::AgentStore;
use crate::net_guard;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = 64 * 1024 * 1024;
const BUILTIN_BLOCKED_METHODS: [&str; 2] = ["TRACE", "TRACK"];

fn proxy_slot() -> &'static RwLock<Option<String>> {
    static SLOT: OnceLock<RwLock<Option<String>>> = OnceLock::new();
    SLOT.get_or_init(|| RwLock::new(None))
}

pub fn proxy_url() -> Option<String> {
    proxy_slot()
        .read()
        .ok()
        .and_then(|g| g.clone())
        .filter(|s| !s.is_empty())
}

pub fn set_proxy_url(url: &str) {
    if let Ok(mut slot) = proxy_slot().write() {
        *slot = Some(url.trim().to_string());
    }
}

/// Applies the configured local egress proxy to an outbound reqwest client.
/// Explicit `.no_proxy()` first prevents a system/env proxy from overriding or chaining ours.
pub fn apply_proxy_url(builder: reqwest::ClientBuilder, url: &str) -> reqwest::ClientBuilder {
    match reqwest::Proxy::all(url) {
        Ok(proxy) => builder.no_proxy().proxy(proxy),
        Err(_) => builder,
    }
}

pub fn apply_proxy(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    match proxy_url() {
        Some(url) => apply_proxy_url(builder, &url),
        None => builder,
    }
}

/// Starts the global egress proxy once (dedicated thread + Tokio runtime), bound to loopback.
pub fn start(data_dir: &Path) -> Result<String, String> {
    if let Some(url) = proxy_url() {
        return Ok(url);
    }
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Proxy egress : liaison loopback impossible ({e})"))?;
    std_listener
        .set_nonblocking(true)
        .map_err(|e| format!("Proxy egress : {e}"))?;
    let addr = std_listener
        .local_addr()
        .map_err(|e| format!("Proxy egress : {e}"))?;
    let dir = data_dir.to_path_buf();
    std::thread::Builder::new()
        .name("wroom-egress".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("Proxy egress : runtime indisponible ({e})");
                    return;
                }
            };
            runtime.block_on(async move {
                match TcpListener::from_std(std_listener) {
                    Ok(listener) => serve(listener, dir).await,
                    Err(e) => eprintln!("Proxy egress : écoute impossible ({e})"),
                }
            });
        })
        .map_err(|e| format!("Proxy egress : thread impossible ({e})"))?;
    let url = format!("http://127.0.0.1:{}", addr.port());
    set_proxy_url(&url);
    Ok(url)
}

/// True when the URL host is a loopback literal (user-configured local services such as SearXNG
/// or local MCP servers may stay direct instead of going through the egress proxy).
pub fn is_loopback_url(url: &str) -> bool {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|h| h.trim_matches(['[', ']']).to_ascii_lowercase())
        })
        .map(|h| h == "localhost" || h == "127.0.0.1" || h == "::1")
        .unwrap_or(false)
}

pub fn status() -> Value {
    let url = proxy_url();
    json!({"running": url.is_some(), "url": url.unwrap_or_default()})
}

#[derive(Clone, Debug)]
struct Rules {
    blocked_domains: String,
    allowed_domains: String,
    blocked_methods: Vec<String>,
    domain_methods: Vec<(String, Vec<String>)>,
    max_response_bytes: usize,
    block_executables: bool,
    allow_private: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            blocked_domains: String::new(),
            allowed_domains: String::new(),
            blocked_methods: Vec::new(),
            domain_methods: Vec::new(),
            max_response_bytes: MAX_RESPONSE_BYTES,
            block_executables: true,
            allow_private: false,
        }
    }
}

/// Parses per-domain HTTP method restrictions: one `domain=GET,POST` per line.
pub fn parse_domain_methods(raw: &str) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let Some((host, methods)) = line.split_once('=') else {
            continue;
        };
        let host = host
            .trim()
            .trim_start_matches("*.")
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if host.is_empty() {
            continue;
        }
        let methods: Vec<String> = methods
            .split([',', ';', ' ', '\t'])
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty() && s.bytes().all(is_token_byte))
            .collect();
        if !methods.is_empty() {
            out.push((host, methods));
        }
    }
    out
}

fn dangerous_download(path: &str, headers: &[(String, String)]) -> Option<String> {
    const DANGEROUS_EXT: [&str; 17] = [
        ".exe",
        ".msi",
        ".bat",
        ".cmd",
        ".ps1",
        ".scr",
        ".com",
        ".pif",
        ".jar",
        ".apk",
        ".dmg",
        ".appimage",
        ".sh",
        ".run",
        ".vbs",
        ".js",
        ".lnk",
    ];
    let lower_path = path.to_ascii_lowercase();
    if let Some(ext) = DANGEROUS_EXT.iter().find(|e| lower_path.ends_with(**e)) {
        return Some(format!("extension {ext}"));
    }
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("content-disposition") {
            let lower = value.to_ascii_lowercase();
            if let Some(ext) = DANGEROUS_EXT.iter().find(|e| lower.contains(**e)) {
                return Some(format!("pièce jointe {ext}"));
            }
        }
        if name.eq_ignore_ascii_case("content-type") {
            let lower = value.to_ascii_lowercase();
            if lower.contains("application/x-msdownload")
                || lower.contains("application/x-msdos-program")
                || lower.contains("application/x-executable")
                || lower.contains("application/x-httpd-php")
                || lower.contains("application/java-archive")
                || lower.contains("application/vnd.android.package-archive")
            {
                return Some(format!("type {lower}"));
            }
        }
    }
    None
}

impl Rules {
    fn load(data_dir: &Path) -> Self {
        let store = AgentStore::new(data_dir);
        let blocked_methods = store
            .kv_get("egressBlockedMethods")
            .unwrap_or_default()
            .split([',', ';', '\n', ' ', '\t'])
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty() && s.bytes().all(is_token_byte))
            .collect();
        let domain_methods =
            parse_domain_methods(&store.kv_get("egressDomainMethods").unwrap_or_default());
        let max_mb = store
            .kv_get("egressMaxResponseMb")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(64)
            .clamp(1, 1024);
        Rules {
            blocked_domains: store.kv_get("blockedDomains").unwrap_or_default(),
            allowed_domains: store.kv_get("egressAllowedDomains").unwrap_or_default(),
            blocked_methods,
            domain_methods,
            max_response_bytes: max_mb * 1024 * 1024,
            block_executables: store
                .kv_get("egressBlockExecutables")
                .map(|v| v != "false")
                .unwrap_or(true),
            allow_private: store
                .kv_get("allowPrivateNetwork")
                .map(|v| v == "true")
                .unwrap_or(false),
        }
    }

    fn check_host_method(&self, host: &str, method: &str) -> Result<(), String> {
        let h = host
            .trim_matches(['[', ']'])
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let m = method.to_ascii_uppercase();
        for (pattern, allowed) in &self.domain_methods {
            if h == *pattern || h.ends_with(&format!(".{pattern}")) {
                if !allowed.iter().any(|x| x == &m) {
                    return Err(format!(
                        "Méthode {m} interdite sur {pattern} par la politique egress (autorisées : {})",
                        allowed.join(", ")
                    ));
                }
            }
        }
        Ok(())
    }

    fn method_blocked(&self, method: &str) -> Option<String> {
        let m = method.to_ascii_uppercase();
        if BUILTIN_BLOCKED_METHODS.contains(&m.as_str()) {
            return Some(format!("Méthode {m} interdite par le proxy egress"));
        }
        if self.blocked_methods.iter().any(|x| x == &m) {
            return Some(format!("Méthode {m} bloquée par les réglages"));
        }
        None
    }

    fn check_domain(&self, host: &str) -> Result<(), String> {
        let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
        if let Some(d) = net_guard::matched_domain(&host, &self.blocked_domains) {
            return Err(format!("Domaine bloqué par les réglages : {d}"));
        }
        if !self.allowed_domains.trim().is_empty()
            && net_guard::matched_domain(&host, &self.allowed_domains).is_none()
        {
            return Err(format!(
                "Domaine hors liste blanche du proxy egress : {host}"
            ));
        }
        if !self.allow_private && net_guard::blocked_hostname(&host) {
            return Err(format!(
                "Accès refusé à l'hôte local « {host} » (activez « Autoriser le réseau local » si nécessaire)."
            ));
        }
        Ok(())
    }
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn audit(
    data_dir: &Path,
    tool: &str,
    args: &Value,
    decision: &str,
    status: &str,
    detail: &str,
    started: Instant,
) {
    let store = AgentStore::new(data_dir);
    store.audit_add(
        None,
        None,
        "egress",
        Some(tool),
        Some(args),
        Some(decision),
        status,
        Some(detail),
        Some(started.elapsed().as_millis() as i64),
    );
}

async fn write_error(stream: &mut TcpStream, code: u16, reason: &str, message: &str) {
    let body = format!("{message}\n");
    let response = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.flush().await;
}

async fn serve(listener: TcpListener, data_dir: PathBuf) {
    loop {
        match listener.accept().await {
            Ok((stream, _peer)) => {
                let dir = data_dir.clone();
                tokio::spawn(async move {
                    let _ = handle_connection(stream, dir).await;
                });
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
}

struct ParsedHead {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn read_head(stream: &mut TcpStream) -> Result<(String, Vec<u8>), String> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let read = async {
        loop {
            if let Some(pos) = find_header_end(&buf) {
                let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                let rest = buf[pos + 4..].to_vec();
                return Ok((head, rest));
            }
            if buf.len() > MAX_HEADER_BYTES {
                return Err("En-têtes HTTP trop volumineux.".to_string());
            }
            let n = stream
                .read(&mut tmp)
                .await
                .map_err(|e| format!("Lecture requête proxy : {e}"))?;
            if n == 0 {
                return Err("Connexion fermée avant la fin des en-têtes.".to_string());
            }
            buf.extend_from_slice(&tmp[..n]);
        }
    };
    tokio::time::timeout(Duration::from_secs(20), read)
        .await
        .map_err(|_| "Délai dépassé pour les en-têtes proxy.".to_string())?
}

fn parse_head(head: &str) -> Result<ParsedHead, String> {
    let mut lines = head.split("\r\n");
    let first = lines.next().ok_or("Requête vide.")?;
    let mut parts = first.split_whitespace();
    let method = parts
        .next()
        .ok_or("Méthode HTTP manquante.")?
        .to_ascii_uppercase();
    if method.is_empty() || !method.bytes().all(is_token_byte) {
        return Err("Méthode HTTP invalide.".into());
    }
    let target = parts.next().ok_or("Cible HTTP manquante.")?.to_string();
    let version = parts.next().ok_or("Version HTTP manquante.")?;
    if !version.starts_with("HTTP/") {
        return Err("Version HTTP invalide.".into());
    }
    let mut headers = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let (k, v) = line
            .split_once(':')
            .ok_or("En-tête HTTP invalide (séparateur « : » manquant).")?;
        let name = k.trim().to_ascii_lowercase();
        if name.is_empty() || !name.bytes().all(is_token_byte) {
            return Err("Nom d'en-tête HTTP invalide.".into());
        }
        headers.push((name, v.trim().to_string()));
    }
    Ok(ParsedHead {
        method,
        target,
        headers,
    })
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn parse_authority(target: &str) -> Result<(String, u16), String> {
    let target = target.trim();
    if let Some(rest) = target.strip_prefix('[') {
        let (host, tail) = rest
            .split_once(']')
            .ok_or("Adresse IPv6 CONNECT invalide.")?;
        let port = tail
            .strip_prefix(':')
            .and_then(|p| p.parse::<u16>().ok())
            .filter(|p| *p > 0)
            .ok_or("Port CONNECT invalide.")?;
        if host.is_empty() {
            return Err("Hôte CONNECT manquant.".into());
        }
        return Ok((host.to_string(), port));
    }
    let (host, port) = target
        .rsplit_once(':')
        .ok_or("Cible CONNECT sans port (hôte:port attendu).")?;
    let port: u16 = port.parse().map_err(|_| "Port CONNECT invalide.")?;
    if host.is_empty() || port == 0 {
        return Err("Cible CONNECT invalide.".into());
    }
    Ok((host.to_string(), port))
}

fn host_of(url: &reqwest::Url) -> String {
    url.host_str()
        .unwrap_or("")
        .trim_matches(['[', ']'])
        .to_string()
}

async fn handle_connection(mut stream: TcpStream, data_dir: PathBuf) -> Result<(), String> {
    let (head, leftover) = match read_head(&mut stream).await {
        Ok(v) => v,
        Err(e) => {
            let _ = write_error(&mut stream, 400, "Bad Request", &e).await;
            return Err(e);
        }
    };
    let parsed = match parse_head(&head) {
        Ok(p) => p,
        Err(e) => {
            let _ = write_error(&mut stream, 400, "Bad Request", &e).await;
            return Err(e);
        }
    };
    if parsed.method == "CONNECT" {
        handle_connect(stream, parsed, data_dir).await;
        Ok(())
    } else {
        handle_http(stream, parsed, leftover, data_dir).await;
        Ok(())
    }
}

async fn handle_connect(mut client: TcpStream, parsed: ParsedHead, data_dir: PathBuf) {
    let started = Instant::now();
    let (host, port) = match parse_authority(&parsed.target) {
        Ok(v) => v,
        Err(e) => {
            let _ = write_error(&mut client, 400, "Bad Request", &e).await;
            return;
        }
    };
    let args = json!({"host": host, "port": port});
    let rules = Rules::load(&data_dir);
    if let Some(reason) = rules.method_blocked("CONNECT") {
        let _ = write_error(&mut client, 405, "Method Not Allowed", &reason).await;
        audit(
            &data_dir, "CONNECT", &args, "denied", "denied", &reason, started,
        );
        return;
    }
    if let Err(reason) = rules.check_domain(&host) {
        let _ = write_error(&mut client, 403, "Forbidden", &reason).await;
        audit(
            &data_dir, "CONNECT", &args, "denied", "denied", &reason, started,
        );
        return;
    }
    let addrs = match net_guard::resolve_pinned(&host, port, rules.allow_private).await {
        Ok(addrs) => addrs,
        Err(reason) => {
            let code = if reason.contains("Accès refusé") {
                403
            } else {
                502
            };
            let label = if code == 403 {
                "Forbidden"
            } else {
                "Bad Gateway"
            };
            let _ = write_error(&mut client, code, label, &reason).await;
            audit(
                &data_dir, "CONNECT", &args, "denied", "denied", &reason, started,
            );
            return;
        }
    };
    let mut upstream = None;
    let mut last_err = String::new();
    for addr in &addrs {
        match tokio::time::timeout(Duration::from_secs(15), TcpStream::connect(addr)).await {
            Ok(Ok(s)) => {
                upstream = Some(s);
                break;
            }
            Ok(Err(e)) => last_err = format!("{addr}: {e}"),
            Err(_) => last_err = format!("{addr}: délai dépassé"),
        }
    }
    let Some(mut upstream) = upstream else {
        let reason = format!("Connexion CONNECT impossible : {last_err}");
        let _ = write_error(&mut client, 502, "Bad Gateway", &reason).await;
        audit(
            &data_dir, "CONNECT", &args, "allowed", "error", &reason, started,
        );
        return;
    };
    let target_ip = upstream
        .peer_addr()
        .map(|a| a.to_string())
        .unwrap_or_default();
    let ok = b"HTTP/1.1 200 Connection Established\r\n\r\n";
    if client.write_all(ok).await.is_err() || client.flush().await.is_err() {
        return;
    }
    audit(
        &data_dir,
        "CONNECT",
        &args,
        "allowed",
        "ok",
        &format!("tunnel vers {target_ip}"),
        started,
    );
    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
}

fn skip_request_header(name: &str) -> bool {
    matches!(
        name,
        "host"
            | "connection"
            | "proxy-connection"
            | "proxy-authorization"
            | "proxy-authenticate"
            | "keep-alive"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "content-length"
            | "expect"
    )
}

fn skip_response_header(name: &str) -> bool {
    matches!(
        name,
        "connection"
            | "proxy-connection"
            | "proxy-authenticate"
            | "keep-alive"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "content-length"
    )
}

async fn read_exact_body(
    stream: &mut TcpStream,
    mut buf: Vec<u8>,
    len: usize,
) -> Result<Vec<u8>, String> {
    while buf.len() < len {
        let mut tmp = [0u8; 8192];
        let n = stream
            .read(&mut tmp)
            .await
            .map_err(|e| format!("Lecture corps requête : {e}"))?;
        if n == 0 {
            return Err("Corps de requête incomplet.".into());
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > len {
            buf.truncate(len);
        }
    }
    buf.truncate(len);
    Ok(buf)
}

async fn read_chunked_body(stream: &mut TcpStream, mut buf: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    async fn fill(stream: &mut TcpStream, buf: &mut Vec<u8>) -> Result<(), String> {
        let mut tmp = [0u8; 8192];
        let n = stream
            .read(&mut tmp)
            .await
            .map_err(|e| format!("Lecture corps chunked : {e}"))?;
        if n == 0 {
            return Err("Corps chunked incomplet.".into());
        }
        buf.extend_from_slice(&tmp[..n]);
        Ok(())
    }
    loop {
        while !buf.windows(2).any(|w| w == b"\r\n") {
            if buf.len() > MAX_HEADER_BYTES {
                return Err("Taille de chunk invalide.".into());
            }
            fill(stream, &mut buf).await?;
        }
        let pos = buf
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("Chunk invalide.")?;
        let line = String::from_utf8_lossy(&buf[..pos]).to_string();
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| "Taille de chunk invalide.".to_string())?;
        buf.drain(..pos + 2);
        if size == 0 {
            // Consume optional trailers until the final empty line.
            loop {
                while buf.len() < 2 && buf.len() < MAX_HEADER_BYTES {
                    fill(stream, &mut buf).await?;
                }
                if buf.starts_with(b"\r\n") {
                    return Ok(out);
                }
                while !buf.windows(2).any(|w| w == b"\r\n") {
                    fill(stream, &mut buf).await?;
                }
                if let Some(p) = buf.windows(2).position(|w| w == b"\r\n") {
                    buf.drain(..p + 2);
                }
            }
        }
        if out.len() + size > MAX_BODY_BYTES {
            return Err("Corps de requête trop volumineux (> 32 Mo).".into());
        }
        let need = size + 2;
        while buf.len() < need {
            fill(stream, &mut buf).await?;
        }
        out.extend_from_slice(&buf[..size]);
        if &buf[size..size + 2] != b"\r\n" {
            return Err("Terminaison de chunk invalide.".into());
        }
        buf.drain(..need);
    }
}

async fn read_body(
    stream: &mut TcpStream,
    headers: &[(String, String)],
    leftover: Vec<u8>,
) -> Result<Vec<u8>, String> {
    let te = header(headers, "transfer-encoding")
        .unwrap_or("")
        .to_ascii_lowercase();
    if te.contains("chunked") {
        return read_chunked_body(stream, leftover).await;
    }
    let len = match header(headers, "content-length") {
        Some(raw) => raw
            .trim()
            .parse::<usize>()
            .map_err(|_| "Content-Length invalide.".to_string())?,
        None => 0,
    };
    if len > MAX_BODY_BYTES {
        return Err("Corps de requête trop volumineux (> 32 Mo).".into());
    }
    if len == 0 {
        return Ok(Vec::new());
    }
    read_exact_body(stream, leftover, len).await
}

async fn handle_http(
    mut client: TcpStream,
    parsed: ParsedHead,
    leftover: Vec<u8>,
    data_dir: PathBuf,
) {
    let started = Instant::now();
    let method_str = parsed.method.clone();
    let method = match reqwest::Method::from_bytes(method_str.as_bytes()) {
        Ok(m) => m,
        Err(_) => {
            let _ = write_error(&mut client, 400, "Bad Request", "Méthode HTTP invalide.").await;
            return;
        }
    };
    let rules = Rules::load(&data_dir);
    if let Some(reason) = rules.method_blocked(&method_str) {
        let _ = write_error(&mut client, 405, "Method Not Allowed", &reason).await;
        audit(
            &data_dir,
            &method_str,
            &json!({"target": parsed.target}),
            "denied",
            "denied",
            &reason,
            started,
        );
        return;
    }
    let host_header = header(&parsed.headers, "host").unwrap_or("").to_string();
    let url_str = if parsed.target.starts_with("http://") || parsed.target.starts_with("https://") {
        parsed.target.clone()
    } else if parsed.target.starts_with('/') {
        format!("http://{host_header}{}", parsed.target)
    } else {
        let _ = write_error(&mut client, 400, "Bad Request", "Cible HTTP invalide.").await;
        return;
    };
    let url = match reqwest::Url::parse(&url_str) {
        Ok(u) => u,
        Err(e) => {
            let _ = write_error(
                &mut client,
                400,
                "Bad Request",
                &format!("URL invalide : {e}"),
            )
            .await;
            return;
        }
    };
    if url.scheme() != "http" {
        let _ = write_error(
            &mut client,
            400,
            "Bad Request",
            "Le proxy egress accepte http:// en L7 et https:// via CONNECT.",
        )
        .await;
        return;
    }
    if !url.username().is_empty() || url.password().is_some() {
        let _ = write_error(
            &mut client,
            400,
            "Bad Request",
            "URL avec identifiants refusée.",
        )
        .await;
        return;
    }
    let host = host_of(&url);
    if host.is_empty() {
        let _ = write_error(&mut client, 400, "Bad Request", "Hôte manquant.").await;
        return;
    }
    let port = url.port_or_known_default().unwrap_or(80);
    let args = json!({"host": host, "port": port, "path": url.path()});
    if let Err(reason) = rules.check_domain(&host) {
        let _ = write_error(&mut client, 403, "Forbidden", &reason).await;
        audit(
            &data_dir,
            &method_str,
            &args,
            "denied",
            "denied",
            &reason,
            started,
        );
        return;
    }
    if let Err(reason) = rules.check_host_method(&host, &method_str) {
        let _ = write_error(&mut client, 405, "Method Not Allowed", &reason).await;
        audit(
            &data_dir,
            &method_str,
            &args,
            "denied",
            "denied",
            &reason,
            started,
        );
        return;
    }
    let addrs = match net_guard::resolve_pinned(&host, port, rules.allow_private).await {
        Ok(a) => a,
        Err(reason) => {
            let code = if reason.contains("Accès refusé") {
                403
            } else {
                502
            };
            let label = if code == 403 {
                "Forbidden"
            } else {
                "Bad Gateway"
            };
            let _ = write_error(&mut client, code, label, &reason).await;
            audit(
                &data_dir,
                &method_str,
                &args,
                "denied",
                "denied",
                &reason,
                started,
            );
            return;
        }
    };
    // Handle Expect: 100-continue before reading the request body.
    if header(&parsed.headers, "expect")
        .map(|v| v.to_lowercase().contains("100-continue"))
        .unwrap_or(false)
    {
        let _ = client.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await;
        let _ = client.flush().await;
    }
    let body = match tokio::time::timeout(
        Duration::from_secs(45),
        read_body(&mut client, &parsed.headers, leftover),
    )
    .await
    {
        Ok(Ok(b)) => b,
        Ok(Err(e)) => {
            let code = if e.contains("volumineux") { 413 } else { 400 };
            let label = if code == 413 {
                "Payload Too Large"
            } else {
                "Bad Request"
            };
            let _ = write_error(&mut client, code, label, &e).await;
            audit(
                &data_dir,
                &method_str,
                &args,
                "denied",
                "error",
                &e,
                started,
            );
            return;
        }
        Err(_) => {
            let reason = "Délai dépassé pour le corps de la requête.";
            let _ = write_error(&mut client, 408, "Request Timeout", reason).await;
            audit(
                &data_dir,
                &method_str,
                &args,
                "allowed",
                "error",
                reason,
                started,
            );
            return;
        }
    };
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(45))
        .connect_timeout(Duration::from_secs(15))
        .user_agent("Wroom-Egress/1.0");
    if host.parse::<IpAddr>().is_err() {
        builder = builder.resolve(&host, addrs[0]);
    }
    let http = match builder.build() {
        Ok(c) => c,
        Err(e) => {
            let reason = format!("Client proxy : {e}");
            let _ = write_error(&mut client, 502, "Bad Gateway", &reason).await;
            audit(
                &data_dir,
                &method_str,
                &args,
                "allowed",
                "error",
                &reason,
                started,
            );
            return;
        }
    };
    let mut rb = http.request(method.clone(), url.clone());
    for (name, value) in &parsed.headers {
        if skip_request_header(name) {
            continue;
        }
        if let (Ok(hn), Ok(hv)) = (
            reqwest::header::HeaderName::from_bytes(name.as_bytes()),
            reqwest::header::HeaderValue::from_str(value),
        ) {
            rb = rb.header(hn, hv);
        }
    }
    rb = rb.body(body);
    let resp = match rb.send().await {
        Ok(r) => r,
        Err(e) => {
            let reason = format!("Requête amont impossible : {e}");
            let _ = write_error(&mut client, 502, "Bad Gateway", &reason).await;
            audit(
                &data_dir,
                &method_str,
                &args,
                "allowed",
                "error",
                &reason,
                started,
            );
            return;
        }
    };
    let status = resp.status();
    let headers_out: Vec<(String, String)> = resp
        .headers()
        .iter()
        .filter(|(n, _)| !skip_response_header(n.as_str()))
        .map(|(n, v)| (n.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
        .collect();
    if rules.block_executables {
        if let Some(kind) = dangerous_download(url.path(), &headers_out) {
            let reason = format!("Téléchargement exécutable bloqué par le proxy egress ({kind}).");
            let _ = write_error(&mut client, 403, "Forbidden", &reason).await;
            audit(
                &data_dir,
                &method_str,
                &args,
                "denied",
                "denied",
                &reason,
                started,
            );
            return;
        }
    }
    let max_response = rules.max_response_bytes;
    let mut body_out = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(bytes) => {
                if body_out.len() + bytes.len() > max_response {
                    let reason = format!(
                        "Réponse amont trop volumineuse (> {} Mo).",
                        max_response / (1024 * 1024)
                    );
                    let reason = reason.as_str();
                    let _ = write_error(&mut client, 502, "Bad Gateway", reason).await;
                    audit(
                        &data_dir,
                        &method_str,
                        &args,
                        "allowed",
                        "error",
                        reason,
                        started,
                    );
                    return;
                }
                body_out.extend_from_slice(&bytes);
            }
            Err(e) => {
                let reason = format!("Lecture réponse amont : {e}");
                let _ = write_error(&mut client, 502, "Bad Gateway", &reason).await;
                audit(
                    &data_dir,
                    &method_str,
                    &args,
                    "allowed",
                    "error",
                    &reason,
                    started,
                );
                return;
            }
        }
    }
    let mut head = format!(
        "HTTP/1.1 {} {}\r\n",
        status.as_u16(),
        status.canonical_reason().unwrap_or("")
    );
    for (name, value) in headers_out {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body_out.len()
    ));
    let _ = client.write_all(head.as_bytes()).await;
    let _ = client.write_all(&body_out).await;
    let _ = client.flush().await;
    audit(
        &data_dir,
        &method_str,
        &args,
        "allowed",
        "ok",
        &format!("HTTP {}", status.as_u16()),
        started,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn temp_store(tag: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "wroom-egress-{tag}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let store = AgentStore::new(&base);
        store.init().unwrap();
        base
    }

    async fn spawn_proxy(data_dir: &Path) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let dir = data_dir.to_path_buf();
        tokio::spawn(async move { serve(listener, dir).await });
        addr
    }

    struct MockHttp {
        addr: SocketAddr,
        hits: Arc<AtomicUsize>,
    }

    async fn mock_http(status: &'static str, body: &'static str) -> MockHttp {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits2 = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    break;
                };
                let hits3 = hits2.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 8192];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    if n > 0 {
                        hits3.fetch_add(1, Ordering::SeqCst);
                    }
                    let _ = s
                        .write_all(
                            format!(
                                "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        )
                        .await;
                });
            }
        });
        MockHttp { addr, hits }
    }

    async fn raw_request(addr: SocketAddr, req: &str) -> String {
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(req.as_bytes()).await.unwrap();
        s.flush().await.unwrap();
        let mut out = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), s.read_to_end(&mut out)).await;
        String::from_utf8_lossy(&out).to_string()
    }

    fn audit_entries(data_dir: &Path) -> Vec<Value> {
        AgentStore::new(data_dir)
            .audit_list(100, None, None)
            .unwrap_or_default()
            .into_iter()
            .filter(|v| v["kind"] == "egress")
            .collect()
    }

    #[test]
    fn loopback_url_detection() {
        assert!(is_loopback_url("http://127.0.0.1:8888/search"));
        assert!(is_loopback_url("http://localhost:3000/"));
        assert!(is_loopback_url("http://[::1]:11434/api"));
        assert!(!is_loopback_url("https://example.com/"));
        assert!(!is_loopback_url("not a url"));
    }

    #[tokio::test]
    async fn resolve_pinned_rejects_private_unless_allowed() {
        assert!(net_guard::resolve_pinned("127.0.0.1", 80, false)
            .await
            .is_err());
        assert!(net_guard::resolve_pinned("127.0.0.1", 80, true)
            .await
            .unwrap()
            .iter()
            .all(|a| a.ip().is_loopback()));
        assert!(net_guard::resolve_pinned("localhost", 80, false)
            .await
            .is_err());
        let local = net_guard::resolve_pinned("localhost", 80, true)
            .await
            .unwrap();
        assert!(local.iter().any(|a| a.ip().is_loopback()));
    }

    #[tokio::test]
    async fn http_proxy_blocks_private_target_by_default() {
        let dir = temp_store("block-private");
        let proxy = spawn_proxy(&dir).await;
        let upstream = mock_http("200 OK", "secret").await;
        let req = format!(
            "GET http://127.0.0.1:{}/data HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
            upstream.addr.port(),
            upstream.addr.port()
        );
        let resp = raw_request(proxy, &req).await;
        assert!(resp.starts_with("HTTP/1.1 403"), "{resp}");
        assert_eq!(upstream.hits.load(Ordering::SeqCst), 0);
        let entries = audit_entries(&dir);
        assert!(entries.iter().any(|e| {
            e["decision"] == "denied" && e["tool"] == "GET" && e["arguments"]["host"] == "127.0.0.1"
        }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn http_proxy_allows_when_private_enabled_and_audits_without_query_or_headers() {
        let dir = temp_store("allow-private");
        let store = AgentStore::new(&dir);
        store.kv_set("allowPrivateNetwork", "true").unwrap();
        let proxy = spawn_proxy(&dir).await;
        let upstream = mock_http("200 OK", "bonjour").await;
        let req = format!(
            "GET http://127.0.0.1:{}/hello?token=SUPERSECRET HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer TOPLEVELSECRET\r\nConnection: close\r\n\r\n",
            upstream.addr.port(),
            upstream.addr.port()
        );
        let resp = raw_request(proxy, &req).await;
        assert!(resp.starts_with("HTTP/1.1 200"), "{resp}");
        assert!(resp.contains("bonjour"));
        assert_eq!(upstream.hits.load(Ordering::SeqCst), 1);
        let entries = audit_entries(&dir);
        assert!(entries
            .iter()
            .any(|e| e["decision"] == "allowed" && e["status"] == "ok"));
        let dump = serde_json::to_string(&entries).unwrap();
        assert!(!dump.contains("SUPERSECRET"), "{dump}");
        assert!(!dump.contains("TOPLEVELSECRET"), "{dump}");
        assert!(dump.contains("/hello"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn http_proxy_enforces_domains_allowlist_and_methods() {
        let dir = temp_store("rules");
        let store = AgentStore::new(&dir);
        store.kv_set("blockedDomains", "blocked.example").unwrap();
        store
            .kv_set("egressBlockedMethods", "DELETE, purge")
            .unwrap();
        let proxy = spawn_proxy(&dir).await;
        let blocked = raw_request(
            proxy,
            "GET http://blocked.example/ HTTP/1.1\r\nHost: blocked.example\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(blocked.starts_with("HTTP/1.1 403"), "{blocked}");
        let trace = raw_request(
            proxy,
            "TRACE http://example.com/ HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(trace.starts_with("HTTP/1.1 405"), "{trace}");
        store
            .kv_set("egressAllowedDomains", "only.example")
            .unwrap();
        let outside = raw_request(
            proxy,
            "GET http://other.example/ HTTP/1.1\r\nHost: other.example\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(outside.starts_with("HTTP/1.1 403"), "{outside}");
        assert!(outside.contains("liste blanche"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn http_proxy_blocks_configured_method_on_allowed_local_target() {
        let dir = temp_store("method");
        let store = AgentStore::new(&dir);
        store.kv_set("allowPrivateNetwork", "true").unwrap();
        store.kv_set("egressBlockedMethods", "DELETE").unwrap();
        let proxy = spawn_proxy(&dir).await;
        let upstream = mock_http("200 OK", "ok").await;
        let req = format!(
            "DELETE http://127.0.0.1:{}/x HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
            upstream.addr.port(),
            upstream.addr.port()
        );
        let resp = raw_request(proxy, &req).await;
        assert!(resp.starts_with("HTTP/1.1 405"), "{resp}");
        assert_eq!(upstream.hits.load(Ordering::SeqCst), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn connect_proxy_blocks_private_and_allows_pinned_tunnel() {
        let dir = temp_store("connect");
        let proxy = spawn_proxy(&dir).await;
        // Local echo server.
        let echo_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let echo_addr = echo_listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = echo_listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    loop {
                        let Ok(n) = s.read(&mut buf).await else { break };
                        if n == 0 || s.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                    }
                });
            }
        });
        // Denied by default (private address).
        let denied = raw_request(
            proxy,
            &format!(
                "CONNECT 127.0.0.1:{} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
                echo_addr.port()
            ),
        )
        .await;
        assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
        // Allowed once the setting is enabled; tunnel echoes bytes.
        AgentStore::new(&dir)
            .kv_set("allowPrivateNetwork", "true")
            .unwrap();
        let mut s = TcpStream::connect(proxy).await.unwrap();
        s.write_all(
            format!(
                "CONNECT localhost:{} HTTP/1.1\r\nHost: localhost\r\n\r\n",
                echo_addr.port()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
        let mut head = Vec::new();
        let mut tmp = [0u8; 256];
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = s.read(&mut tmp).await.unwrap();
            assert!(n > 0);
            head.extend_from_slice(&tmp[..n]);
        }
        assert!(
            String::from_utf8_lossy(&head).starts_with("HTTP/1.1 200"),
            "{}",
            String::from_utf8_lossy(&head)
        );
        s.write_all(b"ping-tunnel").await.unwrap();
        let mut reply = vec![0u8; 11];
        s.read_exact(&mut reply).await.unwrap();
        assert_eq!(&reply, b"ping-tunnel");
        let entries = audit_entries(&dir);
        assert!(entries
            .iter()
            .any(|e| e["tool"] == "CONNECT" && e["decision"] == "denied"));
        assert!(entries
            .iter()
            .any(|e| e["tool"] == "CONNECT" && e["decision"] == "allowed"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn connect_proxy_enforces_blocked_domain() {
        let dir = temp_store("connect-domain");
        AgentStore::new(&dir)
            .kv_set("blockedDomains", "blocked.example")
            .unwrap();
        let proxy = spawn_proxy(&dir).await;
        let resp = raw_request(
            proxy,
            "CONNECT blocked.example:443 HTTP/1.1\r\nHost: blocked.example:443\r\n\r\n",
        )
        .await;
        assert!(resp.starts_with("HTTP/1.1 403"), "{resp}");
        assert!(resp.contains("Domaine bloqué"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn http_proxy_forwards_redirect_without_following_it() {
        let dir = temp_store("redirect");
        AgentStore::new(&dir)
            .kv_set("allowPrivateNetwork", "true")
            .unwrap();
        let proxy = spawn_proxy(&dir).await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut s, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).await;
                let _ = s
                    .write_all(
                        b"HTTP/1.1 302 Found\r\nLocation: http://blocked.example/secret\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await;
            }
        });
        let resp = raw_request(
            proxy,
            &format!(
                "GET http://127.0.0.1:{}/go HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
                addr.port(),
                addr.port()
            ),
        )
        .await;
        assert!(resp.starts_with("HTTP/1.1 302"), "{resp}");
        assert!(
            resp.to_ascii_lowercase()
                .contains("location: http://blocked.example/secret"),
            "{resp}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn redirect_to_blocked_domain_is_blocked_on_next_hop() {
        let dir = temp_store("redirect-follow");
        let store = AgentStore::new(&dir);
        store.kv_set("allowPrivateNetwork", "true").unwrap();
        store.kv_set("blockedDomains", "blocked.example").unwrap();
        let proxy = spawn_proxy(&dir).await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let _ = s.read(&mut buf).await;
                    let _ = s
                        .write_all(
                            b"HTTP/1.1 302 Found\r\nLocation: http://blocked.example/secret\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        )
                        .await;
                });
            }
        });
        let client = apply_proxy_url(
            reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .redirect(reqwest::redirect::Policy::limited(5)),
            &format!("http://{proxy}"),
        )
        .build()
        .unwrap();
        let resp = client
            .get(format!("http://127.0.0.1:{}/go", addr.port()))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 403);
        let body = resp.text().await.unwrap();
        assert!(body.contains("Domaine bloqué"), "{body}");
        let entries = audit_entries(&dir);
        assert!(entries
            .iter()
            .any(|e| { e["arguments"]["host"] == "blocked.example" && e["decision"] == "denied" }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn reqwest_client_routes_through_proxy() {
        let dir = temp_store("reqwest");
        AgentStore::new(&dir)
            .kv_set("allowPrivateNetwork", "true")
            .unwrap();
        let proxy = spawn_proxy(&dir).await;
        let upstream = mock_http("200 OK", "via-proxy").await;
        let url = format!("http://127.0.0.1:{}/check", upstream.addr.port());
        let client = apply_proxy_url(
            reqwest::Client::builder().timeout(Duration::from_secs(10)),
            &format!("http://{proxy}"),
        )
        .build()
        .unwrap();
        let resp = client.get(&url).send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 200);
        assert_eq!(resp.text().await.unwrap(), "via-proxy");
        assert_eq!(upstream.hits.load(Ordering::SeqCst), 1);
        let entries = audit_entries(&dir);
        assert!(entries
            .iter()
            .any(|e| { e["tool"] == "GET" && e["decision"] == "allowed" && e["status"] == "ok" }));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn rules_parse_domain_methods_and_block_dangerous_downloads() {
        let parsed = parse_domain_methods("api.example.com=GET,POST\n*.other.test = GET");
        assert_eq!(parsed.len(), 2);
        let mut rules = Rules::default();
        rules.domain_methods = parsed;
        assert!(rules.check_host_method("api.example.com", "GET").is_ok());
        assert!(rules
            .check_host_method("sub.api.example.com", "POST")
            .is_ok());
        assert!(rules
            .check_host_method("api.example.com", "DELETE")
            .is_err());
        assert!(rules.check_host_method("other.test", "PUT").is_err());
        assert!(rules.check_host_method("unlisted.test", "DELETE").is_ok());
        assert!(dangerous_download("/files/setup.exe", &[]).is_some());
        assert!(dangerous_download(
            "/download",
            &[(
                "content-disposition".into(),
                "attachment; filename=\"tool.AppImage\"".into()
            )]
        )
        .is_some());
        assert!(
            dangerous_download("/image.png", &[("content-type".into(), "image/png".into())])
                .is_none()
        );
    }
}
