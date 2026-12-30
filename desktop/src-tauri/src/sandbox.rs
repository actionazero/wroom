//! Sandboxed shell/Python execution for the agent (bubblewrap, workspace-only filesystem, network optional).
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct SandboxOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
}

impl SandboxOutput {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "stdout": self.stdout, "stderr": self.stderr,
            "exitCode": self.exit_code, "timedOut": self.timed_out
        })
    }
}

pub fn workspace_dir(data_dir: &Path) -> PathBuf {
    let p = data_dir.join("workspace");
    let _ = std::fs::create_dir_all(&p);
    p
}

/// Validates a relative path inside the workspace (no traversal, no absolute path).
pub fn safe_join(base: &Path, rel: &str) -> Result<PathBuf, String> {
    let trimmed = rel.trim();
    if trimmed.is_empty() || trimmed == "." {
        return Ok(base.to_path_buf());
    }
    if trimmed.starts_with('/') || trimmed.contains('\\') || trimmed.chars().any(|c| c.is_control())
    {
        return Err("Chemin invalide (relatif au dossier de travail attendu).".into());
    }
    let mut out = base.to_path_buf();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err("Chemin refusé : « .. » interdit.".into());
        }
        out.push(seg);
    }
    Ok(out)
}

pub fn binary_available(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).any(|entry| entry.join(name).is_file()))
        .unwrap_or(false)
}

pub fn truncate_chars(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push_str("\n… (tronqué)");
    }
    out
}

pub async fn run_command(
    workspace: &Path,
    command: &str,
    timeout_s: u64,
    network: bool,
    allow_unsandboxed: bool,
) -> Result<SandboxOutput, String> {
    let timeout = timeout_s.clamp(1, 300);
    let _ = std::fs::create_dir_all(workspace);
    let mut cmd = if binary_available("bwrap") {
        let mut c = Command::new("bwrap");
        c.arg("--ro-bind")
            .arg("/usr")
            .arg("/usr")
            .arg("--symlink")
            .arg("usr/bin")
            .arg("/bin")
            .arg("--symlink")
            .arg("usr/lib")
            .arg("/lib")
            .arg("--symlink")
            .arg("usr/lib64")
            .arg("/lib64")
            .arg("--ro-bind")
            .arg("/etc")
            .arg("/etc")
            .arg("--proc")
            .arg("/proc")
            .arg("--dev")
            .arg("/dev")
            .arg("--tmpfs")
            .arg("/tmp")
            .arg("--bind")
            .arg(workspace)
            .arg("/workspace")
            .arg("--chdir")
            .arg("/workspace")
            .arg("--unshare-all")
            .arg("--die-with-parent");
        if network {
            c.arg("--share-net");
        }
        let limited = format!(
            "ulimit -t {} 2>/dev/null; ulimit -u 256 2>/dev/null; ulimit -f 102400 2>/dev/null; {}",
            timeout, command
        );
        c.arg("--").arg("/bin/sh").arg("-lc").arg(limited);
        c
    } else if allow_unsandboxed {
        let mut c = Command::new("/bin/sh");
        let limited = format!(
            "ulimit -t {} 2>/dev/null; ulimit -u 256 2>/dev/null; ulimit -f 102400 2>/dev/null; {}",
            timeout, command
        );
        c.arg("-lc").arg(limited).current_dir(workspace);
        c
    } else {
        return Err("bubblewrap (`bwrap`) est introuvable : installez-le (pacman -S bubblewrap) pour exécuter des commandes sandboxées.".into());
    };
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .env("HOME", "/workspace")
        .env("TMPDIR", "/tmp")
        .env("PATH", "/usr/local/bin:/usr/bin:/bin");
    if network {
        if let Some(proxy) = crate::egress::proxy_url() {
            for key in [
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "ALL_PROXY",
                "http_proxy",
                "https_proxy",
                "all_proxy",
            ] {
                cmd.env(key, &proxy);
            }
            cmd.env("NO_PROXY", "").env("no_proxy", "");
        }
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("Lancement de la commande impossible : {e}"))?;
    match tokio::time::timeout(Duration::from_secs(timeout), child.wait_with_output()).await {
        Ok(Ok(output)) => Ok(SandboxOutput {
            stdout: truncate_chars(&String::from_utf8_lossy(&output.stdout), 60_000),
            stderr: truncate_chars(&String::from_utf8_lossy(&output.stderr), 20_000),
            exit_code: output.status.code(),
            timed_out: false,
        }),
        Ok(Err(e)) => Err(format!("Exécution impossible : {e}")),
        Err(_) => Ok(SandboxOutput {
            stdout: String::new(),
            stderr: format!("Commande interrompue après {timeout} s (timeout)."),
            exit_code: None,
            timed_out: true,
        }),
    }
}

pub async fn run_python(
    workspace: &Path,
    code: &str,
    timeout_s: u64,
    allow_unsandboxed: bool,
) -> Result<SandboxOutput, String> {
    let tmp_dir = workspace.join(".wroom-tmp");
    std::fs::create_dir_all(&tmp_dir).map_err(|e| format!("Dossier temporaire : {e}"))?;
    let name = format!("run_{}.py", uuid::Uuid::new_v4().simple());
    let path = tmp_dir.join(&name);
    std::fs::write(&path, code).map_err(|e| format!("Écriture du script Python : {e}"))?;
    let script = format!(".wroom-tmp/{name}");
    let result = run_command(
        workspace,
        &format!("python3 {script}"),
        timeout_s,
        false,
        allow_unsandboxed,
    )
    .await;
    let _ = std::fs::remove_file(&path);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_paths_are_confined() {
        let base = Path::new("/tmp/ws-test");
        assert_eq!(safe_join(base, "").unwrap(), base);
        assert_eq!(
            safe_join(base, "notes/a.txt").unwrap(),
            base.join("notes/a.txt")
        );
        assert!(safe_join(base, "../escape").is_err());
        assert!(safe_join(base, "/etc/passwd").is_err());
        assert!(safe_join(base, "a\\b").is_err());
    }

    #[tokio::test]
    async fn bwrap_runs_when_available() {
        if !binary_available("bwrap") {
            return;
        }
        let ws = std::env::temp_dir().join(format!("wroom-sandbox-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&ws);
        let out = run_command(&ws, "echo hello && pwd", 10, false, false)
            .await
            .unwrap();
        // Some CI runners (GitHub Actions) restrict unprivileged user namespaces: skip when bwrap cannot start there.
        if out.exit_code != Some(0) {
            let _ = std::fs::remove_dir_all(&ws);
            return;
        }
        assert!(out.stdout.contains("hello"));
        assert!(out.stdout.contains("/workspace"));
        let _ = std::fs::remove_dir_all(&ws);
    }
}
