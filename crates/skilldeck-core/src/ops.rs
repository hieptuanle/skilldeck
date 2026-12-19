use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::manifest::{ExternalPack, Manifest, RepoSkill};
use crate::scanner::{HostSnapshot, SkillRecord, SourceKind};

#[derive(Clone, Debug, Default)]
pub struct ListFilter {
    pub source: Option<SourceKind>,
    pub tier: Option<String>,
    pub agent: Option<String>,
    pub issues_only: bool,
    pub query: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MutationResult {
    pub action: String,
    pub name: String,
    pub detail: String,
}

pub fn parse_source_kind(raw: &str) -> Result<SourceKind> {
    match raw.trim().to_lowercase().as_str() {
        "in-repo" | "inrepo" => Ok(SourceKind::InRepo),
        "repo-skill" | "repo-manifest" | "repo" => Ok(SourceKind::RepoManifest),
        "external" | "ext" => Ok(SourceKind::External),
        "linked-repo" | "linked" => Ok(SourceKind::LinkedRepo),
        "local" => Ok(SourceKind::Local),
        other => bail!(
            "unknown source '{other}' (expected: in-repo, repo-skill, external, linked-repo, local)"
        ),
    }
}

pub fn filter_skills<'a>(snap: &'a HostSnapshot, f: &ListFilter) -> Vec<&'a SkillRecord> {
    let q = f.query.as_deref().map(|s| s.trim().to_lowercase());
    snap.skills
        .iter()
        .filter(|s| {
            if let Some(src) = &f.source {
                if &s.source != src {
                    return false;
                }
            }
            if let Some(tier) = &f.tier {
                if s.tier.as_deref() != Some(tier.as_str()) {
                    return false;
                }
            }
            if let Some(agent) = &f.agent {
                let in_agent = s
                    .cells
                    .get(agent)
                    .map(|c| c.status.is_present())
                    .unwrap_or(false);
                let in_consumer = s
                    .consumers
                    .get(agent)
                    .map(|c| c.status.is_present())
                    .unwrap_or(false);
                if !in_agent && !in_consumer {
                    return false;
                }
            }
            if f.issues_only && !s.has_issue() {
                return false;
            }
            if let Some(q) = &q {
                if !q.is_empty() {
                    let hit = s.name.to_lowercase().contains(q)
                        || s.description.to_lowercase().contains(q)
                        || s.origin
                            .as_deref()
                            .unwrap_or("")
                            .to_lowercase()
                            .contains(q);
                    if !hit {
                        return false;
                    }
                }
            }
            true
        })
        .collect()
}

pub fn add_repo_skill(repo_dir: &Path, entry: RepoSkill) -> Result<MutationResult> {
    let name = entry.name.trim().to_string();
    if name.is_empty() {
        bail!("skill name cannot be empty");
    }
    if entry.repo.as_deref().unwrap_or("").trim().is_empty()
        && entry.local_path.as_deref().unwrap_or("").trim().is_empty()
    {
        bail!("must specify at least one of --repo or --local-path");
    }
    let mut manifest = Manifest::load(repo_dir)?;
    let action = if let Some(existing) = manifest.repo_skills.iter_mut().find(|r| r.name == name) {
        *existing = entry;
        "updated"
    } else {
        manifest.repo_skills.push(entry);
        manifest.repo_skills.sort_by(|a, b| a.name.cmp(&b.name));
        "added"
    };
    manifest.save(repo_dir)?;
    Ok(MutationResult {
        action: format!("{action} repo_skill"),
        name: name.clone(),
        detail: format!("saved [[repo_skills]] entry '{name}' in skills.toml"),
    })
}

pub fn add_external_pack(repo_dir: &Path, pack: ExternalPack) -> Result<MutationResult> {
    let source = pack.source.trim().to_string();
    if source.is_empty() {
        bail!("external source cannot be empty");
    }
    let mut manifest = Manifest::load(repo_dir)?;
    let action = if let Some(existing) = manifest.external.iter_mut().find(|e| e.source == source) {
        *existing = pack;
        "updated"
    } else {
        manifest.external.push(pack);
        "added"
    };
    manifest.save(repo_dir)?;
    Ok(MutationResult {
        action: format!("{action} external"),
        name: source.clone(),
        detail: format!("saved [[external]] pack '{source}' in skills.toml"),
    })
}

pub fn remove_entry(repo_dir: &Path, name_or_source: &str) -> Result<MutationResult> {
    let key = name_or_source.trim();
    if key.is_empty() {
        bail!("name or source cannot be empty");
    }
    let mut manifest = Manifest::load(repo_dir)?;
    let before_repo = manifest.repo_skills.len();
    manifest.repo_skills.retain(|r| r.name != key);
    if manifest.repo_skills.len() < before_repo {
        manifest.save(repo_dir)?;
        return Ok(MutationResult {
            action: "removed repo_skill".to_string(),
            name: key.to_string(),
            detail: format!("removed [[repo_skills]] '{key}' from skills.toml"),
        });
    }
    let before_ext = manifest.external.len();
    manifest.external.retain(|e| e.source != key);
    if manifest.external.len() < before_ext {
        manifest.save(repo_dir)?;
        return Ok(MutationResult {
            action: "removed external".to_string(),
            name: key.to_string(),
            detail: format!("removed [[external]] '{key}' from skills.toml"),
        });
    }
    bail!("no [[repo_skills]] or [[external]] entry named '{key}' found in skills.toml")
}

pub fn set_skill_tier(repo_dir: &Path, name: &str, new_tier: &str) -> Result<MutationResult> {
    let name = name.trim();
    let new_tier = new_tier.trim();
    if name.is_empty() || new_tier.is_empty() {
        bail!("skill name and tier are required");
    }
    if new_tier.contains('/') || new_tier.contains("..") {
        bail!("invalid tier name '{new_tier}'");
    }

    // 1. Check [[repo_skills]] first
    let mut manifest = Manifest::load(repo_dir)?;
    if let Some(rs) = manifest.repo_skills.iter_mut().find(|r| r.name == name) {
        let old = rs.tier.clone();
        if old == new_tier {
            return Ok(MutationResult {
                action: "unchanged".to_string(),
                name: name.to_string(),
                detail: format!("repo_skill '{name}' is already in tier '{new_tier}'"),
            });
        }
        rs.tier = new_tier.to_string();
        manifest.save(repo_dir)?;
        return Ok(MutationResult {
            action: "updated tier".to_string(),
            name: name.to_string(),
            detail: format!("moved repo_skill '{name}' tier: {old} -> {new_tier}"),
        });
    }

    // 2. Check in-repo skills/<tier>/<name>
    let skills_root = repo_dir.join("skills");
    if let Ok(tiers) = fs::read_dir(&skills_root) {
        for ent in tiers.filter_map(|e| e.ok()) {
            let tdir = ent.path();
            if !tdir.is_dir() {
                continue;
            }
            let old_tier = ent.file_name().to_string_lossy().to_string();
            let src = tdir.join(name);
            if src.is_dir() && src.join("SKILL.md").is_file() {
                if old_tier == new_tier {
                    return Ok(MutationResult {
                        action: "unchanged".to_string(),
                        name: name.to_string(),
                        detail: format!("in-repo skill '{name}' is already in tier '{new_tier}'"),
                    });
                }
                let dst_tier_dir = skills_root.join(new_tier);
                let dst = dst_tier_dir.join(name);
                if dst.exists() {
                    bail!("destination {} already exists", dst.display());
                }
                fs::create_dir_all(&dst_tier_dir)?;
                fs::rename(&src, &dst).with_context(|| {
                    format!("failed to move {} -> {}", src.display(), dst.display())
                })?;
                return Ok(MutationResult {
                    action: "moved in-repo skill".to_string(),
                    name: name.to_string(),
                    detail: format!("moved skills/{old_tier}/{name} -> skills/{new_tier}/{name}"),
                });
            }
        }
    }

    bail!("skill '{name}' not found in skills/<tier>/ or [[repo_skills]]")
}

pub fn toggle_host_tier(repo_dir: &Path, host: &str, tier: &str) -> Result<MutationResult> {
    let mut manifest = Manifest::load(repo_dir)?;
    let cfg = manifest
        .hosts
        .get_mut(host)
        .ok_or_else(|| anyhow::anyhow!("host '{host}' not found in skills.toml"))?;
    let action = if let Some(pos) = cfg.tiers.iter().position(|t| t == tier) {
        cfg.tiers.remove(pos);
        "disabled"
    } else {
        cfg.tiers.push(tier.to_string());
        "enabled"
    };
    manifest.save(repo_dir)?;
    Ok(MutationResult {
        action: format!("{action} host tier"),
        name: format!("{host}:{tier}"),
        detail: format!("{action} tier '{tier}' on host '{host}'"),
    })
}

pub fn toggle_host_agent(repo_dir: &Path, host: &str, agent: &str) -> Result<MutationResult> {
    let mut manifest = Manifest::load(repo_dir)?;
    let cfg = manifest
        .hosts
        .get_mut(host)
        .ok_or_else(|| anyhow::anyhow!("host '{host}' not found in skills.toml"))?;
    let action = if let Some(pos) = cfg.agents.iter().position(|a| a == agent) {
        cfg.agents.remove(pos);
        "disabled"
    } else {
        cfg.agents.push(agent.to_string());
        "enabled"
    };
    manifest.save(repo_dir)?;
    Ok(MutationResult {
        action: format!("{action} host agent"),
        name: format!("{host}:{agent}"),
        detail: format!("{action} agent '{agent}' on host '{host}'"),
    })
}

pub fn toggle_host_external(repo_dir: &Path, host: &str) -> Result<MutationResult> {
    let mut manifest = Manifest::load(repo_dir)?;
    let cfg = manifest
        .hosts
        .get_mut(host)
        .ok_or_else(|| anyhow::anyhow!("host '{host}' not found in skills.toml"))?;
    cfg.external = !cfg.external;
    let state = if cfg.external { "enabled" } else { "disabled" };
    manifest.save(repo_dir)?;
    Ok(MutationResult {
        action: format!("{state} host external"),
        name: host.to_string(),
        detail: format!("{state} external packs on host '{host}'"),
    })
}

pub fn toggle_external_pack_enabled(repo_dir: &Path, source: &str) -> Result<MutationResult> {
    let mut manifest = Manifest::load(repo_dir)?;
    let pack = manifest
        .external
        .iter_mut()
        .find(|p| p.source == source)
        .ok_or_else(|| anyhow::anyhow!("external pack '{source}' not found in skills.toml"))?;
    pack.enabled = !pack.enabled;
    let state = if pack.enabled { "enabled" } else { "disabled" };
    manifest.save(repo_dir)?;
    Ok(MutationResult {
        action: format!("{state} external pack"),
        name: source.to_string(),
        detail: format!("{state} external pack '{source}'"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_repo() -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("skilldeck-ops-test-{nanos}"));
        fs::create_dir_all(dir.join("skills/common/demo")).unwrap();
        fs::write(
            dir.join("skills/common/demo/SKILL.md"),
            "---\nname: demo\ndescription: Demo skill\n---\n",
        )
        .unwrap();
        fs::write(
            dir.join("skills.toml"),
            "[agents]\nclaude = \"~/.claude/skills\"\n\n[hosts.default]\nmatch = \"*\"\ntiers = [\"common\", \"personal\"]\nagents = [\"claude\"]\n",
        )
        .unwrap();
        dir
    }

    #[test]
    fn repo_and_external_mutations_roundtrip() {
        let dir = tmp_repo();
        add_repo_skill(
            &dir,
            RepoSkill {
                name: "ext-demo".into(),
                tier: "common".into(),
                repo: Some("git@github.com:org/repo.git".into()),
                path: Some("skills/ext-demo".into()),
                branch: None,
                local_path: None,
            },
        )
        .unwrap();
        add_external_pack(
            &dir,
            ExternalPack {
                source: "vercel-labs/skills".into(),
                enabled: true,
                tiers: vec![],
            },
        )
        .unwrap();

        let m = Manifest::load(&dir).unwrap();
        assert_eq!(m.repo_skills.len(), 1);
        assert_eq!(m.external.len(), 1);

        set_skill_tier(&dir, "ext-demo", "personal").unwrap();
        set_skill_tier(&dir, "demo", "personal").unwrap();
        assert!(dir.join("skills/personal/demo/SKILL.md").is_file());

        let m2 = Manifest::load(&dir).unwrap();
        assert_eq!(m2.repo_skills[0].tier, "personal");

        remove_entry(&dir, "ext-demo").unwrap();
        remove_entry(&dir, "vercel-labs/skills").unwrap();
        let m3 = Manifest::load(&dir).unwrap();
        assert!(m3.repo_skills.is_empty());
        assert!(m3.external.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
