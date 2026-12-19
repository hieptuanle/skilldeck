# Concepts & Mental Model

`skilldeck` is a **CLI + native desktop app** that keeps AI agent skills (`SKILL.md` folders) synchronized across multiple **machines** and multiple **AI runtimes** from **one declarative Git repository**.

This guide walks through every concept, how they connect to each other, and exactly what you can change.

---

## 1. The Big Picture — How Everything Connects

`skilldeck` has **no central server and no background daemon**. Instead, **Git** is the sync backbone and **SSH** is used on-demand for live fleet inspection:

```text
  ┌──────────────────────────────────────────────────────────────────────┐
  │  YOUR SKILLS REPO (Private Git repo, e.g. ~/projects/my-skills)      │
  │                                                                      │
  │   skills.toml             ← Routing rules: hosts, tiers, agents      │
  │   skills/common/*         ← Portable skills (every machine)          │
  │   skills/personal/*       ← Private skills (personal machines only)  │
  │   skills/local-only/*     ← Desktop-only skills (laptops only)       │
  └──────────────────────────┬───────────────────────────────────────────┘
                             │
           Other Git repos   │   git pull / push (every 15 min via launchd/systemd/cron)
         ([[repo_skills]]) ──┼─────────────────────────────────────────────────────────┐
                             ▼                                                         ▼
          ┌──────────────────────────────────┐                      ┌──────────────────────────────────┐
          │  MACHINE A (e.g. macOS Laptop)   │  ◀── SSH status ──▶  │  MACHINE B (e.g. Linux Server)   │
          │  Matches: [hosts.laptop]         │   (`status --json`)  │  Matches: [hosts.server]         │
          │  Allowed tiers:                  │                      │  Allowed tiers:                  │
          │    common, personal, local-only  │                      │    common ONLY                   │
          └────────────────┬─────────────────┘                      └────────────────┬─────────────────┘
                           │                                                         │
             Symlinks into agent dirs                                 Direct folder mount (no symlinks)
                           ▼                                                         ▼
           ~/.claude/skills/*   (Claude)                             Hermes `skills.external_dirs`
           ~/.codex/skills/*    (Codex)                              OpenClaw `skills.load.extraDirs`
           ~/.gemini/skills/*   (Gemini/Agy)
           ~/.grok/skills/*     (Grok)
           ~/.agents/skills/*   (Universal)
```

---

## 2. Core Concepts Explained

### A. Skill
- **What it is:** A folder containing a `SKILL.md` file (YAML frontmatter `name` + `description`, plus markdown instructions and optional `scripts/` or `references/`).
- **How it works:** AI agents read only the short `name` + `description` at startup and load the full instructions only when a task matches.
- **What you can change:** Edit `SKILL.md` in its source repository, then commit & push. Every synced machine picks up the update automatically on its next pull.

### B. Skills Repository & `skills.toml`
- **What it is:** Your single Git repository (for example `~/projects/my-skills`) that you clone onto every machine. It holds:
  1. `skills/<tier>/<skill-name>/` — skills owned directly by this repo (auto-discovered by folder; no registration needed).
  2. `skills.toml` — the single configuration file declaring **agent paths**, **machines**, **repo-linked skills**, and **external packs**.
- **How `skilldeck` finds it:** Checks `--repo <path>` → `$SKILLDECK_REPO` → `~/.config/skilldeck/config.toml` (`repo = "..."`) → `./skills.toml` → `~/projects/skills`.
- **What you can change:** Anything in `skills.toml` (via the **Configuration** screen in `skilldeck gui`, the CLI, or your text editor). Because `skills.toml` lives in Git, changing a rule on one machine and pushing applies it everywhere.

### C. Skill Sources (Where Skills Come From)
`skilldeck` classifies every skill it sees into one of five sources so you always know who owns it:

| Source | Where the files live | Managed by `skilldeck`? | How updates travel |
| --- | --- | --- | --- |
| **`in-repo`** | `<skills-repo>/skills/<tier>/<name>/` | Yes | `git pull` on your skills repo |
| **`repo-skill`** | Another Git repo declared in `[[repo_skills]]` | Yes | Uses `local_path` directly if cloned on this machine; otherwise sparse-clones just that subfolder into `~/.cache/skilldeck/repos/<name>/` |
| **`external`** | 3rd-party GitHub pack declared in `[[external]]` | Yes (`--external`) | Installed/updated via `npx skills add <owner/repo> -g -y` |
| **`linked-repo`** | Symlinked from another local Git repo (outside `skills.toml`) | Discovered (read-only) | Managed by that project's own CLI/setup |
| **`local`** | Real directory created locally in an agent folder | Discovered (read-only) | Machine-local only (not synced) |

- **Why `[[repo_skills]]` exists:** When a skill belongs tightly to another project (e.g. a transcription tool or a devops repo), you don't want to copy-paste it into your skills repo. Declaring it in `[[repo_skills]]` keeps the other repo as the single source of truth while still syncing it to every machine.

### D. Trust Tiers (`common`, `personal`, `local-only`)
- **What it is:** A security and portability boundary that controls **which machines are allowed to receive which skills**:
  - **`common`** — Safe, portable skills that can live on laptops, workstations, and work/cloud servers.
  - **`personal`** — Private workflows (finance, family, personal tools) allowed on your own devices, excluded from shared/work servers.
  - **`local-only`** — Desktop-specific skills (macOS tools, GUI/terminal multiplexers, video rendering) that make no sense on headless servers or chat bots.
- **How it interacts:** Each `[hosts.<name>]` profile in `skills.toml` lists `tiers = [...]`. When `skilldeck sync` runs on a machine, it **only links skills whose tier is enabled for that host**.
- **What you can change:**
  - Move a skill between tiers (`skilldeck set-tier <name> <tier>`, or inline in **Configuration**).
  - Toggle which tiers a machine accepts (in **Configuration → Machines & Rules**).

### E. Machines (`[hosts.*]`) & Multi-Machine Connection
- **What it is:** A profile in `skills.toml` for each computer or server you run agents on.
- **How a machine knows which profile it is:** `skilldeck` checks the local hostname against each host's `match` wildcard (e.g. `*laptop*`, `*server*`), falling back to `[hosts.default]`.
- **How machines connect to each other (two separate channels):**
  1. **Syncing files (Git — asynchronous):** Each machine runs `skilldeck sync --pull --prune` on its own schedule (`launchd` on macOS, `systemd --user` on Linux, or `cron` on servers). Machines do **not** push files directly to each other; they all pull from the same Git remote.
  2. **Viewing fleet status & remote actions (SSH — on-demand):** If a host has `ssh = "alias"` configured, `skilldeck status --all`, `skilldeck --on <host> ...`, and the **By Machine** view in `skilldeck gui` run `ssh -o BatchMode=yes <alias> skilldeck status --json` in parallel to fetch live state without opening any ports.

### F. Coding Agents vs Mounted Bots (How Skills Reach AI Runtimes)
Different AI runtimes discover skills differently:

1. **Coding Agents (`[agents]` + `hosts.<name>.agents`):**
   - Claude Code (`~/.claude/skills`), Codex (`~/.codex/skills`), Gemini/Antigravity (`~/.gemini/skills`), Grok (`~/.grok/skills`), Universal (`~/.agents/skills`).
   - `skilldeck sync` creates **symlinks** inside each enabled agent directory pointing to the skill's canonical folder (`in-repo`, `local_path`, or sparse cache). Editing a skill updates every agent instantly.
2. **Mounted Bots (`hosts.<name>.consumers`):**
   - Sandboxed or containment-strict bots like **OpenClaw** (`skills.load.extraDirs`) and **Hermes** (`skills.external_dirs`) reject symlinks or mount directories into Docker containers where symlinks break.
   - Instead of symlinking, those bots point directly at the **real tier folders** (`<skills-repo>/skills/common`, etc.). Declaring them under `consumers = [...]` lets `skilldeck` verify and display them alongside your coding agents.

---

## 3. Quick Reference — What Should I Change?

| What you want to do | Where to do it | What happens next |
| --- | --- | --- |
| See which agents or machines have a skill | **Skills** screen → toggle **By Agent** or **By Machine** | Live scan locally + SSH status from peers |
| Understand how your setup routes skills | **Overview** screen | Live topology diagram of your `skills.toml` |
| Allow/block a tier (`personal`, `local-only`) on a machine | **Configuration → Machines & Rules** | Updates `[hosts.<name>].tiers` in `skills.toml` |
| Enable/disable a coding agent on a machine | **Configuration → Machines & Rules** | Updates `[hosts.<name>].agents` in `skills.toml` |
| Pull a skill from another Git repo without copying it | **Configuration → Repo-Linked Skills** (or `skilldeck add-repo`) | Adds `[[repo_skills]]` entry; next sync links `local_path` or sparse-clones it |
| Add/pause a 3rd-party skill pack | **Configuration → External Packs** (or `skilldeck add-external`) | Updates `[[external]]` in `skills.toml` |
| Change a skill's trust tier | `skilldeck set-tier <name> <tier>` (or in **Configuration**) | Moves `skills/<old>/<name>` → `skills/<new>/<name>` or updates `[[repo_skills]]` |
| Apply edits across all machines | Commit & push your skills repo, then click **Sync Now** (or wait for the timer) | Each machine pulls `skills.toml` and reconciles its symlinks |
