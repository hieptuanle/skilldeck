use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub agents: BTreeMap<String, String>,
    #[serde(default)]
    pub hosts: BTreeMap<String, HostConfig>,
    #[serde(default)]
    pub repo_skills: Vec<RepoSkill>,
    #[serde(default)]
    pub external: Vec<ExternalPack>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HostConfig {
    #[serde(rename = "match", default)]
    pub match_pattern: Option<String>,
    #[serde(default)]
    pub tiers: Vec<String>,
    #[serde(default)]
    pub agents: Vec<String>,
    #[serde(default)]
    pub external: bool,
    #[serde(default)]
    pub ssh: Option<String>,
    #[serde(default)]
    pub bin: Option<String>,
    #[serde(default)]
    pub repo_path: Option<String>,
    #[serde(default)]
    pub consumers: Vec<ConsumerConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConsumerConfig {
    pub name: String,
    pub kind: String,
    pub config: String,
    #[serde(default)]
    pub tiers: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RepoSkill {
    pub name: String,
    #[serde(default = "default_tier")]
    pub tier: String,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub local_path: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExternalPack {
    pub source: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub tiers: Vec<String>,
}

fn default_tier() -> String {
    "common".to_string()
}

fn default_true() -> bool {
    true
}

impl Manifest {
    pub fn load(repo_dir: &Path) -> Result<Self> {
        let path = repo_dir.join("skills.toml");
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        let manifest: Manifest =
            toml::from_str(&raw).with_context(|| format!("failed to parse {}", path.display()))?;
        Ok(manifest)
    }

    pub fn save(&self, repo_dir: &Path) -> Result<()> {
        let path = repo_dir.join("skills.toml");
        let body = toml::to_string_pretty(self).context("failed to serialize skills.toml")?;
        let content = format!(
            "# skills.toml — Unified manifest managed by skilldeck\n\n{body}"
        );
        let tmp = repo_dir.join(".skills.toml.tmp");
        fs::write(&tmp, content).with_context(|| format!("failed to write {}", tmp.display()))?;
        fs::rename(&tmp, &path)
            .with_context(|| format!("failed to replace {}", path.display()))?;
        Ok(())
    }

    pub fn detect_host(&self, override_name: Option<&str>) -> (String, HostConfig) {
        if let Some(name) = override_name {
            if let Some(cfg) = self.hosts.get(name) {
                return (name.to_string(), cfg.clone());
            }
        }
        let host = paths::local_hostname().to_lowercase();
        for (name, cfg) in &self.hosts {
            if name == "default" {
                continue;
            }
            if let Some(pat) = &cfg.match_pattern {
                if wildcard_match(&pat.to_lowercase(), &host) {
                    return (name.clone(), cfg.clone());
                }
            } else if host.contains(&name.to_lowercase()) {
                return (name.clone(), cfg.clone());
            }
        }
        if let Some(cfg) = self.hosts.get("default") {
            return ("default".to_string(), cfg.clone());
        }
        (host, HostConfig::default())
    }

    pub fn peer_hosts(&self, self_host: &str) -> Vec<(String, HostConfig)> {
        self.hosts
            .iter()
            .filter(|(name, cfg)| name.as_str() != "default" && name.as_str() != self_host && cfg.ssh.is_some())
            .map(|(n, c)| (n.clone(), c.clone()))
            .collect()
    }
}

impl HostConfig {
    pub fn tier_enabled(&self, tier: &str) -> bool {
        self.tiers.iter().any(|t| t == tier)
    }

    pub fn bin_cmd(&self) -> &str {
        self.bin.as_deref().unwrap_or("skilldeck")
    }
}

pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let mut pos = 0usize;
    for (idx, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if idx == 0 {
            if !text.starts_with(part) {
                return false;
            }
            pos = part.len();
        } else if idx == parts.len() - 1 {
            return text[pos..].ends_with(part);
        } else if let Some(found) = text[pos..].find(part) {
            pos += found + part.len();
        } else {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_matching_works() {
        assert!(wildcard_match("*laptop*", "dev-laptop"));
        assert!(!wildcard_match("*laptop*", "dev-workstation"));
        assert!(wildcard_match("*server*", "prod-server-1"));
        assert!(wildcard_match("*", "anything"));
    }
}
