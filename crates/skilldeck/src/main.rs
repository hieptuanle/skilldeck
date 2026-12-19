use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand};

use skilldeck_core::manifest::Manifest;
use skilldeck_core::paths;
use skilldeck_core::remote;
use skilldeck_core::scanner;
use skilldeck_core::service;
use skilldeck_core::sync::{self, SyncOptions};

#[derive(Parser)]
#[command(
    name = "skilldeck",
    version,
    about = "Unified AI agent skills manager across agents and machines (CLI + GPUI)"
)]
struct Cli {
    /// Path to skills repo (defaults to $SKILLDECK_REPO, ~/.config/skilldeck/config.toml, ./skills.toml, or ~/projects/skills)
    #[arg(long, global = true)]
    repo: Option<PathBuf>,

    /// Override detected host profile name (from [hosts.*] in skills.toml)
    #[arg(long, global = true)]
    host: Option<String>,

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
    /// Install, uninstall, or inspect periodic background sync (launchd / systemd)
    Service {
        #[command(subcommand)]
        action: ServiceCmd,
    },
    /// Open the native GPUI skills matrix window
    Gui,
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

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let repo_dir = paths::default_repo_dir(cli.repo.as_deref());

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
            println!("==> done ({} target skill slots verified)", report.linked_slots);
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
                    println!("  all healthy (0 issues across {} skills)", snap.skills.len());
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
        Cmd::Service { action } => {
            let msg = match action {
                ServiceCmd::Install { interval } => service::install(&repo_dir, interval)?,
                ServiceCmd::Uninstall => service::uninstall()?,
            };
            println!("{msg}");
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Gui => {
            #[cfg(feature = "gui")]
            {
                skilldeck_gui::run(repo_dir)?;
                Ok(ExitCode::SUCCESS)
            }
            #[cfg(not(feature = "gui"))]
            {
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
    print!("{:<30} {:<11} {:<11}", "SKILL", "SOURCE", "TIER");
    for c in &cols {
        print!(" {:<9}", c);
    }
    println!();
    for s in &snap.skills {
        print!(
            "{:<30} {:<11} {:<11}",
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
