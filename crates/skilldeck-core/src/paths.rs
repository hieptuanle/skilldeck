use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Deserialize)]
struct LocalConfig {
    repo: Option<String>,
}

pub fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_dir() -> PathBuf {
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("skilldeck");
        }
    }
    home_dir().join(".config/skilldeck")
}

pub fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return home_dir();
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    PathBuf::from(trimmed)
}

pub fn contract_tilde(path: &Path) -> String {
    let home = home_dir();
    if let Ok(rel) = path.strip_prefix(&home) {
        if rel.as_os_str().is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", rel.display())
        }
    } else {
        path.display().to_string()
    }
}

pub fn default_repo_dir(override_dir: Option<&Path>) -> PathBuf {
    if let Some(p) = override_dir {
        return p.to_path_buf();
    }
    if let Some(v) = env::var_os("SKILLDECK_REPO") {
        if !v.is_empty() {
            return expand_tilde(&v.to_string_lossy());
        }
    }
    // User-level local pointer: ~/.config/skilldeck/config.toml (`repo = "~/projects/my-skills"`)
    let cfg_path = config_dir().join("config.toml");
    if let Ok(raw) = fs::read_to_string(&cfg_path) {
        if let Ok(cfg) = toml::from_str::<LocalConfig>(&raw) {
            if let Some(r) = cfg.repo {
                if !r.trim().is_empty() {
                    return expand_tilde(&r);
                }
            }
        }
    }
    if let Ok(cwd) = env::current_dir() {
        if cwd.join("skills.toml").is_file() {
            return cwd;
        }
    }
    let home = home_dir();
    for candidate in ["projects/skills", "skills"] {
        let p = home.join(candidate);
        if p.join("skills.toml").exists() || p.join(".git").exists() {
            return p;
        }
    }
    home.join("projects/skills")
}

pub fn repo_cache_root() -> PathBuf {
    if let Some(xdg) = env::var_os("XDG_CACHE_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("skilldeck/repos");
        }
    }
    home_dir().join(".cache/skilldeck/repos")
}

pub fn state_dir() -> PathBuf {
    if let Some(xdg) = env::var_os("XDG_STATE_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("skilldeck");
        }
    }
    home_dir().join(".local/state/skilldeck")
}

pub fn local_hostname() -> String {
    if let Ok(out) = std::process::Command::new("hostname").arg("-s").output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    env::var("HOSTNAME").unwrap_or_else(|_| "unknown".to_string())
}
