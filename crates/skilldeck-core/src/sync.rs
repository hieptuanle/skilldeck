use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use chrono::Local;

use crate::manifest::{Manifest, RepoSkill};
use crate::paths;
use crate::scanner;

#[derive(Clone, Debug, Default)]
pub struct SyncOptions {
    pub pull: bool,
    pub prune: bool,
    pub external: bool,
    pub replace_real: bool,
    pub dry_run: bool,
    pub host_override: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SyncReport {
    pub host: String,
    pub actions: Vec<String>,
    pub warnings: Vec<String>,
    pub linked_slots: usize,
    pub backup_dir: Option<PathBuf>,
}

fn run_git(args: &[&str], cwd: Option<&Path>) -> Result<String> {
    let mut cmd = Command::new("git");
    if let Some(d) = cwd {
        cmd.arg("-C").arg(d);
    }
    let out = cmd
        .args(args)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("failed to spawn git {}", args.join(" ")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        bail!("git {} failed: {}", args.join(" "), stderr);
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn ensure_repo_skill(rs: &RepoSkill, opts: &SyncOptions, report: &mut SyncReport) -> Option<PathBuf> {
    if let Some(lp) = &rs.local_path {
        let expanded = paths::expand_tilde(lp);
        if expanded.join("SKILL.md").is_file() {
            return Some(expanded);
        }
    }
    let (Some(repo_url), Some(subpath)) = (&rs.repo, &rs.path) else {
        if let Some(lp) = &rs.local_path {
            report
                .warnings
                .push(format!("[skip] {} missing local_path {}", rs.name, lp));
        }
        return None;
    };

    let subpath = subpath.trim_matches('/');
    let cache_dir = paths::repo_cache_root().join(&rs.name);
    let src = cache_dir.join(subpath);

    if !cache_dir.join(".git").exists() {
        report.actions.push(format!(
            "[sparse-clone] {} <- {} ({})",
            rs.name, repo_url, subpath
        ));
        if !opts.dry_run {
            if let Some(parent) = cache_dir.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let mut args = vec!["clone", "--filter=blob:none", "--no-checkout", "--depth=1"];
            if let Some(br) = &rs.branch {
                if !br.is_empty() {
                    args.push("--branch");
                    args.push(br.as_str());
                }
            }
            args.push(repo_url.as_str());
            let cache_str = cache_dir.to_string_lossy().to_string();
            args.push(cache_str.as_str());

            let ok = run_git(&args, None).is_ok()
                && run_git(&["sparse-checkout", "init", "--cone"], Some(&cache_dir)).is_ok()
                && run_git(&["sparse-checkout", "set", subpath], Some(&cache_dir)).is_ok()
                && run_git(&["checkout"], Some(&cache_dir)).is_ok();
            if !ok {
                report.warnings.push(format!(
                    "[warn] failed to sparse-clone {} from {}; skipping",
                    rs.name, repo_url
                ));
                let _ = fs::remove_dir_all(&cache_dir);
                return None;
            }
        }
    } else if opts.pull {
        report
            .actions
            .push(format!("[sparse-pull] {} ({})", rs.name, subpath));
        if !opts.dry_run {
            let ok = run_git(&["sparse-checkout", "set", subpath], Some(&cache_dir)).is_ok()
                && run_git(&["pull", "--ff-only"], Some(&cache_dir)).is_ok();
            if !ok {
                report.warnings.push(format!(
                    "[warn] failed to pull cached repo skill {}; keeping existing checkout",
                    rs.name
                ));
            }
        }
    }

    Some(src)
}

pub fn run_sync(repo_dir: &Path, opts: &SyncOptions) -> Result<SyncReport> {
    let mut report = SyncReport::default();

    if opts.pull {
        report.actions.push("==> git pull --ff-only".to_string());
        if !opts.dry_run {
            run_git(&["pull", "--ff-only"], Some(repo_dir))?;
        }
    }

    // Re-load manifest after pull so any updated skills.toml takes effect immediately.
    let manifest = Manifest::load(repo_dir)?;
    let (host_name, host_cfg) = manifest.detect_host(opts.host_override.as_deref());
    report.host = host_name;

    // Collect desired skills: name -> canonical source path
    let mut desired: BTreeMap<String, PathBuf> = BTreeMap::new();

    for tier in &host_cfg.tiers {
        let tier_dir = repo_dir.join("skills").join(tier);
        let Ok(entries) = fs::read_dir(&tier_dir) else {
            continue;
        };
        for ent in entries.filter_map(|e| e.ok()) {
            let p = ent.path();
            if p.is_dir() && p.join("SKILL.md").is_file() {
                let name = ent.file_name().to_string_lossy().to_string();
                desired.insert(name, p);
            }
        }
    }

    for rs in &manifest.repo_skills {
        if !host_cfg.tier_enabled(&rs.tier) {
            continue;
        }
        if let Some(src) = ensure_repo_skill(rs, opts, &mut report) {
            desired.insert(rs.name.clone(), src);
        }
    }

    let backup_root = paths::home_dir()
        .join(".skill-backups")
        .join(Local::now().format("%Y%m%d-%H%M%S").to_string());
    let mut backup_used = false;
    let cache_root = paths::repo_cache_root();

    for agent_name in &host_cfg.agents {
        let Some(raw_target) = manifest.agents.get(agent_name) else {
            report
                .warnings
                .push(format!("[warn] unknown agent '{}' in host config", agent_name));
            continue;
        };
        let target_dir = paths::expand_tilde(raw_target);

        for (name, src) in &desired {
            let dst = target_dir.join(name);
            if !src.is_dir() {
                if opts.dry_run && src.starts_with(&cache_root) {
                    report.actions.push(format!(
                        "  [link] {} -> {} (after sparse-clone)",
                        paths::contract_tilde(&dst),
                        paths::contract_tilde(src)
                    ));
                } else {
                    report.warnings.push(format!(
                        "  [skip] missing source for {}: {}",
                        name,
                        src.display()
                    ));
                }
                continue;
            }

            report.linked_slots += 1;

            match fs::symlink_metadata(&dst) {
                Ok(m) if m.file_type().is_symlink() => {
                    let cur = fs::read_link(&dst).unwrap_or_default();
                    if cur == *src {
                        continue;
                    }
                    report.actions.push(format!(
                        "  [relink] {} -> {} (was {})",
                        paths::contract_tilde(&dst),
                        paths::contract_tilde(src),
                        cur.display()
                    ));
                    if !opts.dry_run {
                        fs::create_dir_all(&target_dir)?;
                        let _ = fs::remove_file(&dst);
                        symlink(src, &dst)?;
                    }
                }
                Ok(_) => {
                    if opts.replace_real {
                        let bak = backup_root.join(agent_name).join(name);
                        report.actions.push(format!(
                            "  [backup+link] {} -> {} ; link -> {}",
                            paths::contract_tilde(&dst),
                            paths::contract_tilde(&bak),
                            paths::contract_tilde(src)
                        ));
                        if !opts.dry_run {
                            if let Some(p) = bak.parent() {
                                fs::create_dir_all(p)?;
                            }
                            fs::rename(&dst, &bak)?;
                            symlink(src, &dst)?;
                            backup_used = true;
                        }
                    } else {
                        report.warnings.push(format!(
                            "  [conflict] real path exists (pass --replace-real): {}",
                            paths::contract_tilde(&dst)
                        ));
                    }
                }
                Err(_) => {
                    report.actions.push(format!(
                        "  [link] {} -> {}",
                        paths::contract_tilde(&dst),
                        paths::contract_tilde(src)
                    ));
                    if !opts.dry_run {
                        fs::create_dir_all(&target_dir)?;
                        symlink(src, &dst)?;
                    }
                }
            }
        }

        if opts.prune && target_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&target_dir) {
                for ent in entries.filter_map(|e| e.ok()) {
                    let p = ent.path();
                    let Ok(m) = fs::symlink_metadata(&p) else {
                        continue;
                    };
                    if !m.file_type().is_symlink() {
                        continue;
                    }
                    let Ok(dest) = fs::read_link(&p) else {
                        continue;
                    };
                    let owned_by_repo = dest.starts_with(repo_dir.join("skills"))
                        || dest.starts_with(&cache_root);
                    if owned_by_repo && !dest.join("SKILL.md").is_file() {
                        report.actions.push(format!(
                            "  [prune] {} -> {}",
                            paths::contract_tilde(&p),
                            dest.display()
                        ));
                        if !opts.dry_run {
                            let _ = fs::remove_file(&p);
                        }
                    }
                }
            }
        }
    }

    if backup_used {
        report.backup_dir = Some(backup_root);
    }

    if opts.external && host_cfg.external {
        for pack in &manifest.external {
            if !pack.enabled {
                continue;
            }
            if !pack.tiers.is_empty() && !pack.tiers.iter().any(|t| host_cfg.tier_enabled(t)) {
                continue;
            }
            report
                .actions
                .push(format!("  [external] npx skills add {} -g -y", pack.source));
            if !opts.dry_run {
                let status = Command::new("npx")
                    .args(["--yes", "skills", "add", &pack.source, "-g", "-y"])
                    .stdin(Stdio::null())
                    .status()
                    .context("failed to run npx skills add")?;
                if !status.success() {
                    report
                        .warnings
                        .push(format!("[warn] npx skills add {} exited {}", pack.source, status));
                }
            }
        }
    }

    // Re-check doctor summary only as quick sanity if needed; callers can call scanner::scan_local directly.
    let _ = scanner::resolve_repo_skill_source;
    Ok(report)
}
