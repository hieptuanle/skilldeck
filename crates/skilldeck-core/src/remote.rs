use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Result, anyhow};

use crate::manifest::HostConfig;
use crate::scanner::HostSnapshot;

pub fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:=@~".contains(&b))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

pub fn remote_command(host: &HostConfig, args: &[&str]) -> String {
    let mut cmd = host.bin_cmd().to_string();
    if let Some(rp) = &host.repo_path {
        cmd.push_str(" --repo ");
        cmd.push_str(rp);
    }
    for a in args {
        cmd.push(' ');
        cmd.push_str(&shell_quote(a));
    }
    cmd
}

pub fn run_ssh(host: &HostConfig, args: &[&str], _timeout: Duration) -> Result<String> {
    let target = host
        .ssh
        .as_deref()
        .ok_or_else(|| anyhow!("host has no ssh target configured"))?;
    let remote = remote_command(host, args);
    let out = Command::new("ssh")
        .args([
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=5",
            "-o",
            "LogLevel=ERROR",
            "--",
            target,
            &remote,
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| anyhow!("ssh {target}: {e}"))?;

    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).to_string());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    match out.status.code() {
        Some(255) => Err(anyhow!("unreachable over ssh ({target}): {stderr}")),
        Some(127) => Err(anyhow!(
            "skilldeck not installed on {target} (install with `cargo install --no-default-features`)"
        )),
        _ => Err(anyhow!("{stderr}")),
    }
}

pub fn fetch_status(host: &HostConfig) -> Result<HostSnapshot> {
    let out = run_ssh(host, &["status", "--json"], Duration::from_secs(20))?;
    serde_json::from_str(&out).map_err(|e| anyhow!("invalid status JSON: {e}"))
}

pub fn fetch_all_peers(peers: &[(String, HostConfig)]) -> Vec<(String, HostConfig, Result<HostSnapshot>)> {
    std::thread::scope(|s| {
        let handles: Vec<_> = peers
            .iter()
            .map(|(name, cfg)| {
                let n = name.clone();
                let c = cfg.clone();
                s.spawn(move || {
                    let r = fetch_status(&c);
                    (n, c, r)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("peer status thread panicked"))
            .collect()
    })
}
