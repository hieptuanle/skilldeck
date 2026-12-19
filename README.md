# skilldeck

Unified AI agent skills manager across coding agents and machines — single-binary **CLI + stdio MCP server + native [GPUI](https://www.gpui.rs/) desktop matrix**.

Reads one declarative `skills.toml` in your skills repository (combining host profiles, agent target directories, `[[repo_skills]]` sparse/local git repos, and `[[external]]` packs) while auto-discovering in-repo skills under `skills/<tier>/*/SKILL.md`.

## Features

- **Single manifest (`skills.toml`)** — see [skills.example.toml](skills.example.toml) for the full schema.
- **Native GPUI visual matrix (`skilldeck gui`)**:
  - **By Agent view**: rows = every discovered skill (`in-repo`, `repo-skill`, `external`, `linked-repo`, `local`), columns = configured agents (`agents`, `claude`, `codex`, `gemini`, `grok`, plus local consumers like OpenClaw / Hermes).
  - **By Host view**: queries configured SSH peers (`skilldeck status --json`) in parallel — zero daemon, zero open ports.
  - **Config view**: visual 3-step pipeline (`Sources → Host Policy → Targets`) explaining what `skills.toml` does per host, interactive toggles for host tiers/agents/external packs, inline forms to add/remove `[[repo_skills]]` and `[[external]]` entries, and a live raw `skills.toml` preview.
  - **Filters & search**: filter by source, tier, `Issues only`, or type anywhere to search.
  - **Inspector drawer**: click any skill for its parsed `SKILL.md` description, origin, canonical path, per-agent symlink status, markdown preview, and quick open/sync actions.
- **Agent-native CLI (`--no-default-features` for headless servers)**:
  - Read: `skilldeck list --json`, `skilldeck show <name> --json`, `skilldeck doctor --json`, `skilldeck status --all --json`
  - Sync: `skilldeck sync [--pull] [--prune] [--external] [--replace-real] [--dry-run]`
  - Mutate manifest: `skilldeck add-repo`, `skilldeck add-external`, `skilldeck remove`, `skilldeck set-tier`
  - Remote execution: `skilldeck --on <host> <subcommand...>`
  - Built-in agent skill: `skilldeck skill install` (installs `skilldeck/SKILL.md` across configured agent dirs)
  - Background timer: `skilldeck service install [--interval 900] | uninstall`
- **Built-in stdio MCP server (`skilldeck mcp`)**:
  - Exposes 9 typed tools (`list_skills`, `get_skill`, `doctor`, `fleet_status`, `sync_skills`, `add_repo_skill`, `add_external_pack`, `remove_skill_entry`, `set_skill_tier`) with MCP `readOnlyHint`/`destructiveHint` annotations, plus `skilldeck://manifest` and `skilldeck://skill/<name>` resources.

## Quickstart

### 1. Install

Requires Rust ≥ 1.89 and git.

```bash
# macOS / desktop Linux (with native GPUI)
cargo install --path crates/skilldeck --root ~/.local

# Headless Linux server (no GPU dependencies)
cargo install --no-default-features --path crates/skilldeck --root ~/.local
```

### 2. Point `skilldeck` at your skills repository

Create `~/.config/skilldeck/config.toml`:

```toml
repo = "~/projects/my-skills"
```

(Or set `SKILLDECK_REPO`, pass `--repo <path>`, or run from inside a directory containing `skills.toml`.)

### 3. Use via CLI, GUI, or MCP

```bash
skilldeck doctor
skilldeck sync --pull --prune
skilldeck list --source repo-skill --json
skilldeck show my-skill --json
skilldeck skill install        # teach coding agents to use `skilldeck` via SKILL.md
skilldeck gui                  # launch native GPUI matrix
```

To wire `skilldeck` as an **MCP server** (Claude Code, Codex, Antigravity, Cursor, OpenClaw, Hermes):

```json
{
  "mcpServers": {
    "skilldeck": {
      "command": "skilldeck",
      "args": ["mcp"]
    }
  }
}
```

## Contributing & Secret Protection

This repository ships tracked git hooks in `.githooks/` (`pre-commit` and `pre-push`) that run [`gitleaks`](https://github.com/gitleaks/gitleaks) plus a built-in fallback regex scanner before any commit or push. Enable them once per clone:

```bash
git config core.hooksPath .githooks
```

## License

MIT — see [LICENSE](LICENSE).
