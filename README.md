# skilldeck

Unified AI agent skills manager across coding agents and machines — single-binary **CLI + stdio MCP server + native [GPUI](https://www.gpui.rs/) desktop matrix**.

Reads one declarative `skills.toml` in your skills repository (combining machine profiles, agent target directories, `[[repo_skills]]` sparse/local git repos, and `[[external]]` packs) while auto-discovering in-repo skills under `skills/<tier>/*/SKILL.md`.

> **New to `skilldeck`?** Read [**CONCEPTS.md**](CONCEPTS.md) first for the full mental model: how machines connect via Git + on-demand SSH, how Trust Tiers filter skills per machine, how Coding Agents (symlinks) differ from Mounted Bots (real folders), and what you can change.

## Features

- **Single manifest (`skills.toml`)** — see [CONCEPTS.md](CONCEPTS.md) for the mental model and [skills.example.toml](skills.example.toml) for the full schema.
- **Native GPUI desktop app (`skilldeck gui`)** with a clear sidebar separating **Workspace** from **Settings**:
  - **Overview** (`Workspace`): live 3-stage sync topology diagram (`Source of Truth` ──Git pull──▶ `Connected Machines` ──Symlinks or Mount──▶ `Local AI Runtimes`) plus a 2×2 **Key Concepts** walkthrough explaining every primitive.
  - **Skills** (`Workspace`): compact dot-matrix inventory with an inner **By Agent | By Machine** view pivot (`By Machine` queries SSH peers via `skilldeck status --json` in parallel — zero daemon, zero open ports), source/issue filters, type-to-search, and a right-hand **Skill Inspector** with `SKILL.md` preview and quick open/sync actions.
  - **Configuration** (`Settings`): guided visual editor for `skills.toml` organized into four focused sub-tabs (**Machines & Rules**, **Repo-Linked Skills**, **External Packs**, **Agent Paths**) with plain-English helper callouts, live tier/agent pills, toggle switches, and inline add/remove forms.
  - **Raw skills.toml** (`Settings`): dedicated full-page, read-only monospace preview of your live manifest with one-click reveal in Finder/file manager.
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
