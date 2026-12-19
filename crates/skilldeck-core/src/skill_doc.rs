use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use anyhow::Result;

use crate::manifest::Manifest;
use crate::paths;

pub const BUILTIN_SKILL_MD: &str = r#"---
name: skilldeck
description: Manage AI agent skills across coding agents (Claude Code, Codex, Antigravity/Gemini, Grok) and machines using the `skilldeck` CLI. Use when inspecting installed skills, checking broken/missing symlinks, syncing skills across hosts, registering external or repo-owned skills in `skills.toml`, or moving skills between tiers (`common`, `personal`, `local-only`).
---

# skilldeck CLI

`skilldeck` manages a single declarative `skills.toml` manifest across local agents and SSH peers.

## Inspect (read-only)

```bash
skilldeck list --json                              # Compact JSON list of all skills
skilldeck list --json --source repo-skill          # Filter: in-repo | repo-skill | external | linked-repo | local
skilldeck list --json --tier common                # Filter by tier
skilldeck list --json --agent claude               # Skills active in a specific agent/consumer
skilldeck list --json --issues                     # Only skills with broken/missing/conflict links
skilldeck show <name> --json                       # Full SKILL.md, origin, canonical path, per-agent status
skilldeck doctor --json                            # All link/source issues on this host
skilldeck status --all --json                      # Local host + all configured SSH peers
```

## Sync & mutate manifest

```bash
skilldeck sync --pull --prune                      # Pull repo + sparse caches, fan out symlinks, prune stale
skilldeck sync --dry-run                           # Preview actions without modifying files
skilldeck sync --external                          # Also install/update [[external]] packs via npx skills
skilldeck add-repo <name> --repo <git-url> --path <subpath> --tier common [--local-path <dir>] [--sync]
skilldeck add-external <owner/repo> [--sync]
skilldeck set-tier <name> <common|personal|local-only> [--sync]
skilldeck remove <name-or-source> [--sync]
```

## Remote hosts & MCP

```bash
skilldeck --on <host> status --json                # Run any command on an SSH peer defined in [hosts.*]
skilldeck --on <host> sync --pull --prune
skilldeck mcp                                      # Start stdio JSON-RPC 2.0 MCP server
skilldeck gui                                      # Open native GPUI skills matrix
```

## Conventions
- Prefer `--json` when parsing output programmatically.
- After mutating `skills.toml` or moving a skill directory, commit & push the skills repo so remote timers pick up the change.
"#;

pub fn install_builtin_skill(
    manifest: &Manifest,
    host_override: Option<&str>,
) -> Result<Vec<PathBuf>> {
    let (_host, host_cfg) = manifest.detect_host(host_override);
    let canonical_dir = paths::home_dir().join(".agents/skills/skilldeck");
    fs::create_dir_all(&canonical_dir)?;
    fs::write(canonical_dir.join("SKILL.md"), BUILTIN_SKILL_MD)?;

    let mut installed = vec![canonical_dir.clone()];
    for agent in &host_cfg.agents {
        if agent == "agents" {
            continue;
        }
        let Some(raw) = manifest.agents.get(agent) else {
            continue;
        };
        let target_dir = paths::expand_tilde(raw);
        let dst = target_dir.join("skilldeck");
        fs::create_dir_all(&target_dir)?;
        if fs::symlink_metadata(&dst).is_ok() {
            if fs::symlink_metadata(&dst)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
            {
                let _ = fs::remove_file(&dst);
            } else {
                continue;
            }
        }
        symlink(&canonical_dir, &dst)?;
        installed.push(dst);
    }
    Ok(installed)
}
