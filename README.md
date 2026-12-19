# skilldeck

Unified AI agent skills manager across coding agents and machines — single-binary CLI + native [GPUI](https://www.gpui.rs/) desktop matrix.

Reads one declarative `skills.toml` in your skills repository (combining host profiles, agent target directories, `[[repo_skills]]` sparse/local git repos, and `[[external]]` packs) while auto-discovering in-repo skills under `skills/<tier>/*/SKILL.md`.

## Features

- **Single manifest (`skills.toml`)** — see [skills.example.toml](skills.example.toml) for the full schema.
- **Native GPUI visual matrix (`skilldeck gui`)**:
  - **By Agent view**: rows = every discovered skill (`in-repo`, `repo-skill`, `external`, `linked-repo`, `local`), columns = configured agents (`agents`, `claude`, `codex`, `gemini`, `grok`, plus local consumers like OpenClaw / Hermes).
  - **By Host view**: queries configured SSH peers (`skilldeck status --json`) in parallel — zero daemon, zero open ports.
  - **Filters & search**: filter by source, tier, `Issues only`, or type anywhere to search.
  - **Inspector drawer**: click any skill for its parsed `SKILL.md` description, origin, canonical path, per-agent symlink status, markdown preview, and quick open/sync actions.
- **Full CLI (`--no-default-features` for headless servers)**:
  - `skilldeck sync [--pull] [--prune] [--external] [--replace-real] [--dry-run]`
  - `skilldeck doctor [--json]`
  - `skilldeck status [--json] [--all]`
  - `skilldeck service install [--interval 900] | uninstall`
  - `skilldeck gui`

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

### 3. Sync & inspect

```bash
skilldeck doctor
skilldeck sync --pull --prune
skilldeck status --all
skilldeck gui
```

## Contributing & Secret Protection

This repository ships tracked git hooks in `.githooks/` (`pre-commit` and `pre-push`) that run [`gitleaks`](https://github.com/gitleaks/gitleaks) plus a built-in fallback regex scanner before any commit or push. Enable them once per clone:

```bash
git config core.hooksPath .githooks
```

## License

MIT — see [LICENSE](LICENSE).
