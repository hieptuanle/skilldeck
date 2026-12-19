mod mcp;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};

use skilldeck_core::manifest::{ExternalPack, Manifest, RepoSkill};
use skilldeck_core::ops::{self, ListFilter};
use skilldeck_core::paths;
use skilldeck_core::remote;
use skilldeck_core::scanner;
use skilldeck_core::service;
use skilldeck_core::skill_doc;
use skilldeck_core::sync::{self, SyncOptions};

#[derive(Parser)]
#[command(
    name = "skilldeck",
    version,
    about = "Unified AI agent skills manager across agents and machines (CLI + MCP + GPUI)"
)]
struct Cli {
    /// Path to skills repo (defaults to $SKILLDECK_REPO, ~/.config/skilldeck/config.toml, ./skills.toml, or ~/projects/skills)
    #[arg(long, global = true)]
    repo: Option<PathBuf>,

    /// Override detected host profile name (from [hosts.*] in skills.toml)
    #[arg(long, global = true)]
    host: Option<String>,

    /// Run this subcommand on a remote SSH peer defined in [hosts.*]
    #[arg(long, global = true)]
    on: Option<String>,

    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Pull and sync skills to all configured agent directories for this host
    Sync {
        /// Run git pull --ff-only on the skills repo and cached repo-skills first
        #[arg(long)]
        pull: bool,
        /// Remove stale symlinks owned by the skills repo or its sparse cache
        #[arg(long)]
        prune: bool,
        /// Also install/update [[external]] packs via `npx skills`
        #[arg(long)]
        external: bool,
        /// Back up conflicting real directories to ~/.skill-backups/<ts> before symlinking
        #[arg(long)]
        replace_real: bool,
        /// Print actions without modifying anything
        #[arg(long)]
        dry_run: bool,
    },
    /// Verify skill symlinks and report broken links, missing links, or real-dir conflicts
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// Show skill inventory & per-agent status (use --all to query SSH peers too)
    Status {
        #[arg(long)]
        json: bool,
        #[arg(long)]
        all: bool,
    },
    /// Filter and list skills cleanly (compact table or --json for agents)
    List {
        #[arg(long)]
        json: bool,
        /// Filter by source: in-repo, repo-skill, external, linked-repo, local
        #[arg(long)]
        source: Option<String>,
        /// Filter by tier (e.g. common, personal, local-only)
        #[arg(long)]
        tier: Option<String>,
        /// Filter to skills active in a specific agent or consumer
        #[arg(long)]
        agent: Option<String>,
        /// Only show skills with broken/missing/conflicting links
        #[arg(long)]
        issues: bool,
        /// Substring query matched against name, description, or origin
        #[arg(long)]
        query: Option<String>,
    },
    /// Inspect one skill's metadata, per-agent links, and SKILL.md
    Show {
        name: String,
        #[arg(long)]
        json: bool,
    },
    /// Add or update a [[repo_skills]] entry in skills.toml
    AddRepo {
        name: String,
        #[arg(long, default_value = "common")]
        tier: String,
        #[arg(long)]
        repo_url: Option<String>,
        #[arg(long)]
        path: Option<String>,
        #[arg(long)]
        branch: Option<String>,
        #[arg(long)]
        local_path: Option<String>,
        /// Run sync immediately after saving skills.toml
        #[arg(long)]
        sync: bool,
        #[arg(long)]
        json: bool,
    },
    /// Add or update an [[external]] 3rd-party skill pack in skills.toml
    AddExternal {
        source: String,
        #[arg(long)]
        tier: Vec<String>,
        #[arg(long)]
        disabled: bool,
        /// Install via npx skills immediately after saving
        #[arg(long)]
        sync: bool,
        #[arg(long)]
        json: bool,
    },
    /// Remove a [[repo_skills]] or [[external]] entry from skills.toml
    Remove {
        name: String,
        /// Prune stale symlinks after removing
        #[arg(long)]
        sync: bool,
        #[arg(long)]
        json: bool,
    },
    /// Move an in-repo skill or [[repo_skills]] entry to another tier
    SetTier {
        name: String,
        tier: String,
        /// Re-sync agent symlinks after moving
        #[arg(long)]
        sync: bool,
        #[arg(long)]
        json: bool,
    },
    /// Install or print the built-in `skilldeck` SKILL.md for coding agents
    Skill {
        #[command(subcommand)]
        action: SkillCmd,
    },
    /// Install or uninstall periodic background sync (launchd / systemd)
    Service {
        #[command(subcommand)]
        action: ServiceCmd,
    },
    /// Run a stdio JSON-RPC 2.0 MCP server for AI agents
    Mcp,
    /// Open the native GPUI skills matrix window
    Gui {
        /// Initial page: overview | skills | skills-machines | config | config-repo | config-external | config-agents | raw
        #[arg(long)]
        page: Option<String>,
        /// Pre-select a skill in the Skill Inspector
        #[arg(long)]
        select: Option<String>,
    },
}

#[derive(Subcommand)]
enum SkillCmd {
    /// Install the built-in `skilldeck` SKILL.md into ~/.agents/skills and configured agent dirs
    Install,
    /// Print the built-in `skilldeck` SKILL.md to stdout
    Print,
}

#[derive(Subcommand)]
enum ServiceCmd {
    Install {
        #[arg(long, default_value_t = 900)]
        interval: u64,
    },
    Uninstall,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("skilldeck: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn forward_on_peer(peer_name: &str, repo_dir: &PathBuf) -> Result<ExitCode> {
    let manifest = Manifest::load(repo_dir)?;
    let peer = manifest
        .hosts
        .get(peer_name)
        .ok_or_else(|| anyhow::anyhow!("host '{peer_name}' not found in skills.toml [hosts.*]"))?;

    // Reconstruct raw CLI args stripping `--on <peer>` and `--repo <path>`
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut forwarded: Vec<String> = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == "--on" || raw[i] == "--repo" {
            i += 2;
            continue;
        }
        if raw[i].starts_with("--on=") || raw[i].starts_with("--repo=") {
            i += 1;
            continue;
        }
        forwarded.push(raw[i].clone());
        i += 1;
    }
    let refs: Vec<&str> = forwarded.iter().map(String::as_str).collect();
    let out = remote::run_ssh(peer, &refs, Duration::from_secs(120))?;
    print!("{out}");
    Ok(ExitCode::SUCCESS)
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let repo_dir = paths::default_repo_dir(cli.repo.as_deref());

    if let Some(peer_name) = cli.on.as_deref() {
        return forward_on_peer(peer_name, &repo_dir);
    }

    match cli.cmd.unwrap_or(Cmd::Status {
        json: false,
        all: false,
    }) {
        Cmd::Sync {
            pull,
            prune,
            external,
            replace_real,
            dry_run,
        } => {
            let opts = SyncOptions {
                pull,
                prune,
                external,
                replace_real,
                dry_run,
                host_override: cli.host,
            };
            let report = sync::run_sync(&repo_dir, &opts)?;
            println!(
                "skilldeck sync | host={} | repo={}",
                report.host,
                paths::contract_tilde(&repo_dir)
            );
            for a in &report.actions {
                println!("{a}");
            }
            for w in &report.warnings {
                eprintln!("{w}");
            }
            if let Some(bak) = &report.backup_dir {
                println!("==> Backed up replaced directories to {}", bak.display());
            }
            println!(
                "==> done ({} target skill slots verified)",
                report.linked_slots
            );
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Doctor { json } => {
            let manifest = Manifest::load(&repo_dir)?;
            let snap = scanner::scan_local(&manifest, &repo_dir, cli.host.as_deref());
            if json {
                println!("{}", serde_json::to_string_pretty(&snap.issues)?);
            } else {
                println!(
                    "skilldeck doctor | host={} | repo={}",
                    snap.host, snap.repo_dir
                );
                if snap.issues.is_empty() {
                    println!(
                        "  all healthy (0 issues across {} skills)",
                        snap.skills.len()
                    );
                } else {
                    for iss in &snap.issues {
                        println!(
                            "  [{}] {} ({}) {} — {}",
                            iss.kind, iss.skill, iss.agent, iss.path, iss.detail
                        );
                    }
                    println!("  found {} issue(s)", snap.issues.len());
                }
            }
            if snap.issues.is_empty() {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::FAILURE)
            }
        }
        Cmd::Status { json, all } => {
            let manifest = Manifest::load(&repo_dir)?;
            let local = scanner::scan_local(&manifest, &repo_dir, cli.host.as_deref());
            if json && !all {
                println!("{}", serde_json::to_string_pretty(&local)?);
                return Ok(ExitCode::SUCCESS);
            }
            if all {
                let peers = manifest.peer_hosts(&local.host);
                let peer_results = remote::fetch_all_peers(&peers);
                if json {
                    let out = serde_json::json!({
                        "local": local,
                        "peers": peer_results.into_iter().map(|(n, _, r)| {
                            serde_json::json!({
                                "host": n,
                                "ok": r.is_ok(),
                                "snapshot": r.as_ref().ok(),
                                "error": r.as_ref().err().map(|e| format!("{e:#}")),
                            })
                        }).collect::<Vec<_>>(),
                    });
                    println!("{}", serde_json::to_string_pretty(&out)?);
                    return Ok(ExitCode::SUCCESS);
                }
                print_status_table(&local);
                for (name, _, res) in peer_results {
                    println!();
                    match res {
                        Ok(ps) => print_status_table(&ps),
                        Err(e) => println!("== {name}: unreachable ({e:#}) =="),
                    }
                }
            } else {
                print_status_table(&local);
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::List {
            json,
            source,
            tier,
            agent,
            issues,
            query,
        } => {
            let manifest = Manifest::load(&repo_dir)?;
            let snap = scanner::scan_local(&manifest, &repo_dir, cli.host.as_deref());
            let parsed_src = match source.as_deref() {
                Some(s) => Some(ops::parse_source_kind(s)?),
                None => None,
            };
            let filter = ListFilter {
                source: parsed_src,
                tier,
                agent,
                issues_only: issues,
                query,
            };
            let matched = ops::filter_skills(&snap, &filter);
            if json {
                let out: Vec<serde_json::Value> = matched
                    .into_iter()
                    .map(|s| {
                        let active_agents: Vec<&str> = s
                            .cells
                            .iter()
                            .filter(|(_, c)| c.status.is_present())
                            .map(|(k, _)| k.as_str())
                            .collect();
                        serde_json::json!({
                            "name": s.name,
                            "source": s.source.label(),
                            "tier": s.tier,
                            "origin": s.origin,
                            "canonical_path": s.canonical_path,
                            "active_agents": active_agents,
                            "has_issue": s.has_issue(),
                            "description": s.description,
                        })
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&out)?);
            } else {
                println!("{:<30} {:<12} {:<11} AGENTS", "SKILL", "SOURCE", "TIER");
                for s in matched {
                    let active: Vec<&str> = s
                        .cells
                        .iter()
                        .filter(|(_, c)| c.status.is_present())
                        .map(|(k, _)| k.as_str())
                        .collect();
                    println!(
                        "{:<30} {:<12} {:<11} {}",
                        truncate(&s.name, 29),
                        s.source.label(),
                        s.tier.as_deref().unwrap_or("-"),
                        active.join(", ")
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Show { name, json } => {
            let manifest = Manifest::load(&repo_dir)?;
            let snap = scanner::scan_local(&manifest, &repo_dir, cli.host.as_deref());
            let Some(rec) = snap.skills.into_iter().find(|s| s.name == name) else {
                bail!("skill '{name}' not found");
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&rec)?);
            } else {
                println!("Name:        {}", rec.name);
                println!("Source:      {}", rec.source.label());
                println!("Tier:        {}", rec.tier.as_deref().unwrap_or("-"));
                if let Some(o) = &rec.origin {
                    println!("Origin:      {o}");
                }
                if let Some(p) = &rec.canonical_path {
                    println!("Path:        {p}");
                }
                if !rec.description.is_empty() {
                    println!("Description: {}", rec.description);
                }
                println!("\nAgents:");
                for (a, c) in &rec.cells {
                    let tgt = c.target.as_deref().unwrap_or("");
                    println!("  {:<10} {:<10} {}", a, c.status.label(), tgt);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::AddRepo {
            name,
            tier,
            repo_url,
            path,
            branch,
            local_path,
            sync: do_sync,
            json,
        } => {
            let m = ops::add_repo_skill(
                &repo_dir,
                RepoSkill {
                    name,
                    tier,
                    repo: repo_url,
                    path,
                    branch,
                    local_path,
                },
            )?;
            if do_sync {
                sync::run_sync(
                    &repo_dir,
                    &SyncOptions {
                        prune: true,
                        host_override: cli.host,
                        ..Default::default()
                    },
                )?;
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&m)?);
            } else {
                println!("{}: {}", m.action, m.detail);
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::AddExternal {
            source,
            tier,
            disabled,
            sync: do_sync,
            json,
        } => {
            let m = ops::add_external_pack(
                &repo_dir,
                ExternalPack {
                    source,
                    enabled: !disabled,
                    tiers: tier,
                },
            )?;
            if do_sync {
                sync::run_sync(
                    &repo_dir,
                    &SyncOptions {
                        external: true,
                        host_override: cli.host,
                        ..Default::default()
                    },
                )?;
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&m)?);
            } else {
                println!("{}: {}", m.action, m.detail);
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Remove {
            name,
            sync: do_sync,
            json,
        } => {
            let m = ops::remove_entry(&repo_dir, &name)?;
            if do_sync {
                sync::run_sync(
                    &repo_dir,
                    &SyncOptions {
                        prune: true,
                        host_override: cli.host,
                        ..Default::default()
                    },
                )?;
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&m)?);
            } else {
                println!("{}: {}", m.action, m.detail);
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::SetTier {
            name,
            tier,
            sync: do_sync,
            json,
        } => {
            let m = ops::set_skill_tier(&repo_dir, &name, &tier)?;
            if do_sync {
                sync::run_sync(
                    &repo_dir,
                    &SyncOptions {
                        prune: true,
                        host_override: cli.host,
                        ..Default::default()
                    },
                )?;
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&m)?);
            } else {
                println!("{}: {}", m.action, m.detail);
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Skill { action } => match action {
            SkillCmd::Print => {
                print!("{}", skill_doc::BUILTIN_SKILL_MD);
                Ok(ExitCode::SUCCESS)
            }
            SkillCmd::Install => {
                let manifest = Manifest::load(&repo_dir)?;
                let paths = skill_doc::install_builtin_skill(&manifest, cli.host.as_deref())?;
                for p in paths {
                    println!("installed {}", paths::contract_tilde(&p));
                }
                Ok(ExitCode::SUCCESS)
            }
        },
        Cmd::Service { action } => {
            let msg = match action {
                ServiceCmd::Install { interval } => service::install(&repo_dir, interval)?,
                ServiceCmd::Uninstall => service::uninstall()?,
            };
            println!("{msg}");
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Mcp => {
            mcp::run_stdio(&repo_dir, cli.host.as_deref())?;
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Gui { page, select } => {
            #[cfg(feature = "gui")]
            {
                skilldeck_gui::run(repo_dir, skilldeck_gui::LaunchOptions { page, select })?;
                Ok(ExitCode::SUCCESS)
            }
            #[cfg(not(feature = "gui"))]
            {
                let _ = (page, select);
                anyhow::bail!("skilldeck was built without the `gui` feature")
            }
        }
    }
}

fn print_status_table(snap: &scanner::HostSnapshot) {
    println!(
        "== {} ({}) | {} skills | {} issues ==",
        snap.host,
        snap.hostname,
        snap.skills.len(),
        snap.issues.len()
    );
    let cols: Vec<String> = snap
        .agent_columns
        .iter()
        .chain(snap.consumer_columns.iter())
        .cloned()
        .collect();
    print!("{:<30} {:<12} {:<11}", "SKILL", "SOURCE", "TIER");
    for c in &cols {
        print!(" {:<9}", c);
    }
    println!();
    for s in &snap.skills {
        print!(
            "{:<30} {:<12} {:<11}",
            truncate(&s.name, 29),
            s.source.label(),
            s.tier.as_deref().unwrap_or("-")
        );
        for c in &snap.agent_columns {
            let lbl = s.cells.get(c).map(|x| x.status.label()).unwrap_or("·");
            print!(" {:<9}", lbl);
        }
        for c in &snap.consumer_columns {
            let lbl = s.consumers.get(c).map(|x| x.status.label()).unwrap_or("·");
            print!(" {:<9}", lbl);
        }
        println!();
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max - 1).collect();
        out.push('…');
        out
    }
}
