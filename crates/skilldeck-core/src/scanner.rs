use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::Tone;
use crate::manifest::{ConsumerConfig, Manifest, RepoSkill};
use crate::paths;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceKind {
    InRepo,
    RepoManifest,
    External,
    LinkedRepo,
    Local,
}

impl SourceKind {
    pub fn label(&self) -> &'static str {
        match self {
            SourceKind::InRepo => "in-repo",
            SourceKind::RepoManifest => "repo-skill",
            SourceKind::External => "external",
            SourceKind::LinkedRepo => "linked-repo",
            SourceKind::Local => "local",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CellStatus {
    Linked,
    LinkedOther,
    RealDir,
    Conflict,
    Missing,
    Broken,
    NotInTier,
    Absent,
}

impl CellStatus {
    pub fn label(&self) -> &'static str {
        match self {
            CellStatus::Linked => "linked",
            CellStatus::LinkedOther => "linked",
            CellStatus::RealDir => "local",
            CellStatus::Conflict => "conflict",
            CellStatus::Missing => "missing",
            CellStatus::Broken => "broken",
            CellStatus::NotInTier => "—",
            CellStatus::Absent => "·",
        }
    }

    pub fn tone(&self) -> Tone {
        match self {
            CellStatus::Linked => Tone::Good,
            CellStatus::LinkedOther => Tone::Busy,
            CellStatus::RealDir => Tone::Busy,
            CellStatus::Conflict => Tone::Warn,
            CellStatus::Missing => Tone::Warn,
            CellStatus::Broken => Tone::Bad,
            CellStatus::NotInTier | CellStatus::Absent => Tone::Muted,
        }
    }

    pub fn is_issue(&self) -> bool {
        matches!(
            self,
            CellStatus::Conflict | CellStatus::Missing | CellStatus::Broken
        )
    }

    pub fn is_present(&self) -> bool {
        matches!(
            self,
            CellStatus::Linked | CellStatus::LinkedOther | CellStatus::RealDir
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentCell {
    pub status: CellStatus,
    pub path: String,
    pub target: Option<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillRecord {
    pub name: String,
    pub source: SourceKind,
    pub tier: Option<String>,
    pub origin: Option<String>,
    pub canonical_path: Option<String>,
    pub resolved_via: Option<String>,
    pub description: String,
    pub preview: String,
    pub cells: BTreeMap<String, AgentCell>,
    pub consumers: BTreeMap<String, AgentCell>,
}

impl SkillRecord {
    pub fn has_issue(&self) -> bool {
        self.cells.values().any(|c| c.status.is_issue())
            || self.consumers.values().any(|c| c.status.is_issue())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DoctorIssue {
    pub kind: String,
    pub skill: String,
    pub agent: String,
    pub path: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HostSnapshot {
    pub host: String,
    pub hostname: String,
    pub repo_dir: String,
    pub generated_at: i64,
    pub tiers: Vec<String>,
    pub agent_columns: Vec<String>,
    pub consumer_columns: Vec<String>,
    pub skills: Vec<SkillRecord>,
    pub issues: Vec<DoctorIssue>,
}

pub fn resolve_repo_skill_source(rs: &RepoSkill) -> (PathBuf, String) {
    if let Some(lp) = &rs.local_path {
        let expanded = paths::expand_tilde(lp);
        if expanded.join("SKILL.md").is_file() {
            return (expanded, "local checkout".to_string());
        }
    }
    if let (Some(_repo), Some(subpath)) = (&rs.repo, &rs.path) {
        let subpath = subpath.trim_matches('/');
        let cache = paths::repo_cache_root().join(&rs.name).join(subpath);
        return (cache, "sparse cache".to_string());
    }
    if let Some(lp) = &rs.local_path {
        return (paths::expand_tilde(lp), "local path (missing)".to_string());
    }
    (paths::repo_cache_root().join(&rs.name), "unresolved".to_string())
}

fn find_enclosing_git_repo(path: &Path) -> Option<PathBuf> {
    let mut cur = path.to_path_buf();
    for _ in 0..8 {
        if cur.join(".git").exists() {
            return Some(cur);
        }
        if !cur.pop() {
            break;
        }
    }
    None
}

fn read_skill_lock() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let lock_path = paths::home_dir().join(".agents/.skill-lock.json");
    let Ok(raw) = fs::read_to_string(lock_path) else {
        return map;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return map;
    };
    if let Some(obj) = val.get("skills").and_then(|v| v.as_object()) {
        for (name, entry) in obj {
            if let Some(src) = entry.get("source").and_then(|v| v.as_str()) {
                map.insert(name.clone(), src.to_string());
            }
        }
    }
    map
}

fn parse_skill_md(dir: &Path) -> (String, String) {
    let md_path = dir.join("SKILL.md");
    let Ok(raw) = fs::read_to_string(&md_path) else {
        return (String::new(), String::new());
    };
    let description = extract_frontmatter_description(&raw);
    let preview = if raw.len() > 6000 {
        let mut end = 6000;
        while !raw.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}\n\n… (truncated)", &raw[..end])
    } else {
        raw
    };
    (description, preview)
}

fn extract_frontmatter_description(raw: &str) -> String {
    let mut lines = raw.lines();
    if lines.next().map(str::trim) != Some("---") {
        return String::new();
    }
    let mut in_desc_block = false;
    let mut desc_parts: Vec<String> = Vec::new();
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if in_desc_block {
            if line.starts_with(' ') || line.starts_with('\t') {
                desc_parts.push(line.trim().to_string());
                continue;
            } else {
                break;
            }
        }
        if let Some(rest) = line.strip_prefix("description:") {
            let val = rest.trim();
            if val == ">" || val == ">-" || val == "|" || val == "|-" || val.is_empty() {
                in_desc_block = true;
            } else {
                return val.trim_matches('"').trim_matches('\'').to_string();
            }
        }
    }
    desc_parts.join(" ")
}

fn read_consumer_dirs(consumer: &ConsumerConfig) -> Vec<PathBuf> {
    let cfg_path = paths::expand_tilde(&consumer.config);
    let Ok(raw) = fs::read_to_string(&cfg_path) else {
        return Vec::new();
    };
    match consumer.kind.as_str() {
        "openclaw" => {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else {
                return Vec::new();
            };
            v.pointer("/skills/load/extraDirs")
                .and_then(|x| x.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str())
                        .map(paths::expand_tilde)
                        .collect()
                })
                .unwrap_or_default()
        }
        "hermes" => {
            let mut dirs = Vec::new();
            let mut in_ext = false;
            for line in raw.lines() {
                let trimmed = line.trim();
                if trimmed == "external_dirs:" {
                    in_ext = true;
                    continue;
                }
                if in_ext {
                    if let Some(item) = trimmed.strip_prefix("- ") {
                        dirs.push(paths::expand_tilde(item.trim().trim_matches('"').trim_matches('\'')));
                    } else if !trimmed.is_empty() && !trimmed.starts_with('#') {
                        in_ext = false;
                    }
                }
            }
            dirs
        }
        _ => Vec::new(),
    }
}

pub fn scan_local(manifest: &Manifest, repo_dir: &Path, host_override: Option<&str>) -> HostSnapshot {
    let (host_name, host_cfg) = manifest.detect_host(host_override);
    let lock_map = read_skill_lock();

    // Determine ordered agent columns for this host (or all agents in manifest if pull-only)
    let agent_columns: Vec<String> = if host_cfg.agents.is_empty() {
        Vec::new()
    } else {
        host_cfg.agents.clone()
    };

    let agent_dirs: Vec<(String, PathBuf)> = agent_columns
        .iter()
        .filter_map(|a| {
            manifest
                .agents
                .get(a)
                .map(|raw| (a.clone(), paths::expand_tilde(raw)))
        })
        .collect();

    // Canonical registry of managed skills
    struct Seed {
        source: SourceKind,
        tier: Option<String>,
        origin: Option<String>,
        canonical: Option<PathBuf>,
        resolved_via: Option<String>,
        expected_on_host: bool,
    }
    let mut seeds: BTreeMap<String, Seed> = BTreeMap::new();

    // 1. In-repo skills under skills/{common,personal,local-only}/*
    let skills_root = repo_dir.join("skills");
    if let Ok(tiers) = fs::read_dir(&skills_root) {
        let mut tier_dirs: Vec<PathBuf> = tiers.filter_map(|e| e.ok().map(|x| x.path())).collect();
        tier_dirs.sort();
        for tdir in tier_dirs {
            if !tdir.is_dir() {
                continue;
            }
            let Some(tier_name) = tdir.file_name().and_then(|s| s.to_str()).map(String::from) else {
                continue;
            };
            if tier_name.starts_with('.') {
                continue;
            }
            if let Ok(entries) = fs::read_dir(&tdir) {
                for ent in entries.filter_map(|e| e.ok()) {
                    let sdir = ent.path();
                    if !sdir.is_dir() || !sdir.join("SKILL.md").is_file() {
                        continue;
                    }
                    let name = ent.file_name().to_string_lossy().to_string();
                    let expected = host_cfg.tier_enabled(&tier_name);
                    seeds.insert(
                        name,
                        Seed {
                            source: SourceKind::InRepo,
                            tier: Some(tier_name.clone()),
                            origin: Some(format!("skills/{tier_name}")),
                            canonical: Some(sdir),
                            resolved_via: Some("in-repo".to_string()),
                            expected_on_host: expected,
                        },
                    );
                }
            }
        }
    }

    // 2. Manifest repo_skills
    for rs in &manifest.repo_skills {
        let (src, via) = resolve_repo_skill_source(rs);
        let expected = host_cfg.tier_enabled(&rs.tier);
        seeds.insert(
            rs.name.clone(),
            Seed {
                source: SourceKind::RepoManifest,
                tier: Some(rs.tier.clone()),
                origin: rs.repo.clone().or_else(|| rs.local_path.clone()),
                canonical: Some(src),
                resolved_via: Some(via),
                expected_on_host: expected,
            },
        );
    }

    // 3. Scan actual directories across all configured agent targets to find unmanaged/external/erp skills
    let mut all_names: BTreeSet<String> = seeds.keys().cloned().collect();
    let mut discovered_dirs: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut discovered_link_targets: BTreeMap<String, PathBuf> = BTreeMap::new();

    for (_agent, dir) in &agent_dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for ent in entries.filter_map(|e| e.ok()) {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name == "synced" {
                continue;
            }
            let p = ent.path();
            let meta = fs::symlink_metadata(&p);
            let is_link = meta.as_ref().map(|m| m.file_type().is_symlink()).unwrap_or(false);
            if is_link {
                if let Ok(tgt) = fs::read_link(&p) {
                    let abs_tgt = if tgt.is_absolute() {
                        tgt.clone()
                    } else {
                        dir.join(&tgt)
                    };
                    let exists = p.exists();
                    if !exists || abs_tgt.join("SKILL.md").is_file() || seeds.contains_key(&name) {
                        all_names.insert(name.clone());
                        discovered_link_targets.entry(name.clone()).or_insert(abs_tgt);
                    }
                }
            } else if p.is_dir() && (p.join("SKILL.md").is_file() || seeds.contains_key(&name)) {
                all_names.insert(name.clone());
                discovered_dirs.entry(name.clone()).or_insert(p);
            }
        }
    }

    // Pre-read consumer extraDirs/external_dirs
    let consumer_columns: Vec<String> = host_cfg.consumers.iter().map(|c| c.name.clone()).collect();
    let consumer_dirs: Vec<(&ConsumerConfig, Vec<PathBuf>)> = host_cfg
        .consumers
        .iter()
        .map(|c| (c, read_consumer_dirs(c)))
        .collect();

    let mut skills = Vec::new();
    let mut issues = Vec::new();

    for name in all_names {
        let seed = seeds.get(&name);
        let (source, tier, origin, canonical_path, resolved_via, expected_on_host) = if let Some(s) = seed {
            (
                s.source.clone(),
                s.tier.clone(),
                s.origin.clone(),
                s.canonical.clone(),
                s.resolved_via.clone(),
                s.expected_on_host,
            )
        } else if let Some(lock_src) = lock_map.get(&name) {
            let p = discovered_dirs
                .get(&name)
                .or_else(|| discovered_link_targets.get(&name))
                .cloned();
            (
                SourceKind::External,
                None,
                Some(lock_src.clone()),
                p,
                Some("npx skills".to_string()),
                false,
            )
        } else if let Some(tgt) = discovered_link_targets.get(&name) {
            if let Some(repo_root) = find_enclosing_git_repo(tgt) {
                let repo_name = repo_root
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("git-repo");
                let rel = tgt
                    .strip_prefix(&repo_root)
                    .map(|r| format!("{repo_name}/{}", r.display()))
                    .unwrap_or_else(|_| paths::contract_tilde(tgt));
                (
                    SourceKind::LinkedRepo,
                    None,
                    Some(rel),
                    Some(tgt.clone()),
                    Some(repo_name.to_string()),
                    false,
                )
            } else {
                (
                    SourceKind::Local,
                    None,
                    Some(paths::contract_tilde(tgt)),
                    Some(tgt.clone()),
                    Some("symlink".to_string()),
                    false,
                )
            }
        } else {
            let p = discovered_dirs.get(&name).cloned();
            // Detect cloudflare external pack installed without lockfile
            let cloudflare_names = [
                "agents-sdk",
                "cloudflare",
                "cloudflare-email-service",
                "durable-objects",
                "sandbox-sdk",
                "web-perf",
                "workers-best-practices",
                "wrangler",
            ];
            if cloudflare_names.contains(&name.as_str()) {
                (
                    SourceKind::External,
                    None,
                    Some("cloudflare/skills".to_string()),
                    p,
                    Some("external".to_string()),
                    false,
                )
            } else {
                (
                    SourceKind::Local,
                    None,
                    p.as_deref().map(paths::contract_tilde),
                    p,
                    Some("local dir".to_string()),
                    false,
                )
            }
        };

        let md_dir = canonical_path
            .as_deref()
            .filter(|p| p.join("SKILL.md").is_file())
            .or_else(|| discovered_dirs.get(&name).map(PathBuf::as_path))
            .or_else(|| discovered_link_targets.get(&name).map(PathBuf::as_path));
        let (description, preview) = md_dir.map(parse_skill_md).unwrap_or_default();

        // Check expected canonical source existence for managed skills
        if expected_on_host {
            if let Some(canon) = &canonical_path {
                if !canon.join("SKILL.md").is_file() {
                    issues.push(DoctorIssue {
                        kind: "missing-source".to_string(),
                        skill: name.clone(),
                        agent: "source".to_string(),
                        path: paths::contract_tilde(canon),
                        detail: format!("expected SKILL.md at {}", paths::contract_tilde(canon)),
                    });
                }
            }
        }

        let mut cells = BTreeMap::new();
        for (agent, dir) in &agent_dirs {
            let dst = dir.join(&name);
            let meta = fs::symlink_metadata(&dst);
            let cell = match meta {
                Ok(m) if m.file_type().is_symlink() => {
                    let raw_tgt = fs::read_link(&dst).unwrap_or_default();
                    let exists = dst.exists();
                    if !exists {
                        issues.push(DoctorIssue {
                            kind: "broken-link".to_string(),
                            skill: name.clone(),
                            agent: agent.clone(),
                            path: paths::contract_tilde(&dst),
                            detail: format!("broken symlink -> {}", raw_tgt.display()),
                        });
                        AgentCell {
                            status: CellStatus::Broken,
                            path: paths::contract_tilde(&dst),
                            target: Some(raw_tgt.display().to_string()),
                            detail: Some("dangling symlink".to_string()),
                        }
                    } else if expected_on_host {
                        if let Some(canon) = &canonical_path {
                            let same = raw_tgt == *canon
                                || fs::canonicalize(&dst).ok() == fs::canonicalize(canon).ok();
                            if same {
                                AgentCell {
                                    status: CellStatus::Linked,
                                    path: paths::contract_tilde(&dst),
                                    target: Some(paths::contract_tilde(&raw_tgt)),
                                    detail: None,
                                }
                            } else {
                                issues.push(DoctorIssue {
                                    kind: "different-target".to_string(),
                                    skill: name.clone(),
                                    agent: agent.clone(),
                                    path: paths::contract_tilde(&dst),
                                    detail: format!(
                                        "points to {}, expected {}",
                                        raw_tgt.display(),
                                        canon.display()
                                    ),
                                });
                                AgentCell {
                                    status: CellStatus::Conflict,
                                    path: paths::contract_tilde(&dst),
                                    target: Some(paths::contract_tilde(&raw_tgt)),
                                    detail: Some(format!("expected {}", paths::contract_tilde(canon))),
                                }
                            }
                        } else {
                            AgentCell {
                                status: CellStatus::LinkedOther,
                                path: paths::contract_tilde(&dst),
                                target: Some(paths::contract_tilde(&raw_tgt)),
                                detail: None,
                            }
                        }
                    } else {
                        AgentCell {
                            status: CellStatus::LinkedOther,
                            path: paths::contract_tilde(&dst),
                            target: Some(paths::contract_tilde(&raw_tgt)),
                            detail: None,
                        }
                    }
                }
                Ok(m) if m.is_dir() => {
                    if expected_on_host {
                        issues.push(DoctorIssue {
                            kind: "real-dir-conflict".to_string(),
                            skill: name.clone(),
                            agent: agent.clone(),
                            path: paths::contract_tilde(&dst),
                            detail: "real directory exists where symlink is expected".to_string(),
                        });
                        AgentCell {
                            status: CellStatus::Conflict,
                            path: paths::contract_tilde(&dst),
                            target: None,
                            detail: Some("real directory conflicts with managed skill".to_string()),
                        }
                    } else {
                        AgentCell {
                            status: CellStatus::RealDir,
                            path: paths::contract_tilde(&dst),
                            target: None,
                            detail: None,
                        }
                    }
                }
                _ => {
                    if expected_on_host {
                        issues.push(DoctorIssue {
                            kind: "missing-link".to_string(),
                            skill: name.clone(),
                            agent: agent.clone(),
                            path: paths::contract_tilde(&dst),
                            detail: "expected skill not linked in this agent".to_string(),
                        });
                        AgentCell {
                            status: CellStatus::Missing,
                            path: paths::contract_tilde(&dst),
                            target: None,
                            detail: Some("not linked yet (run skilldeck sync)".to_string()),
                        }
                    } else if seed.is_some() {
                        AgentCell {
                            status: CellStatus::NotInTier,
                            path: paths::contract_tilde(&dst),
                            target: None,
                            detail: Some("tier disabled on this host".to_string()),
                        }
                    } else {
                        AgentCell {
                            status: CellStatus::Absent,
                            path: paths::contract_tilde(&dst),
                            target: None,
                            detail: None,
                        }
                    }
                }
            };
            cells.insert(agent.clone(), cell);
        }

        // Check extra consumers (e.g. OpenClaw / Hermes)
        let mut consumers = BTreeMap::new();
        for (consumer, dirs) in &consumer_dirs {
            let expected_for_consumer = tier
                .as_deref()
                .map(|t| consumer.tiers.iter().any(|ct| ct == t))
                .unwrap_or(false);
            let mut found_in: Option<PathBuf> = None;
            for d in dirs {
                let candidate = d.join(&name);
                if candidate.join("SKILL.md").is_file() {
                    found_in = Some(candidate);
                    break;
                }
            }
            let cell = if let Some(found) = found_in {
                AgentCell {
                    status: CellStatus::Linked,
                    path: paths::contract_tilde(&found),
                    target: None,
                    detail: Some(format!("mounted via {}", consumer.kind)),
                }
            } else if expected_for_consumer {
                AgentCell {
                    status: CellStatus::Missing,
                    path: consumer.config.clone(),
                    target: None,
                    detail: Some(format!(
                        "tier enabled for {}, but not mounted in its config dirs",
                        consumer.name
                    )),
                }
            } else if seed.is_some() {
                AgentCell {
                    status: CellStatus::NotInTier,
                    path: consumer.config.clone(),
                    target: None,
                    detail: None,
                }
            } else {
                AgentCell {
                    status: CellStatus::Absent,
                    path: consumer.config.clone(),
                    target: None,
                    detail: None,
                }
            };
            consumers.insert(consumer.name.clone(), cell);
        }

        skills.push(SkillRecord {
            name,
            source,
            tier,
            origin,
            canonical_path: canonical_path.as_deref().map(paths::contract_tilde),
            resolved_via,
            description,
            preview,
            cells,
            consumers,
        });
    }

    HostSnapshot {
        host: host_name,
        hostname: paths::local_hostname(),
        repo_dir: paths::contract_tilde(repo_dir),
        generated_at: Utc::now().timestamp(),
        tiers: host_cfg.tiers,
        agent_columns,
        consumer_columns,
        skills,
        issues,
    }
}
