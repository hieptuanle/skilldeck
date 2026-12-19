//! Stdio JSON-RPC 2.0 MCP server (`skilldeck mcp`).
//!
//! Speaks newline-delimited JSON-RPC over stdin/stdout so any MCP client
//! (Claude Code, Codex, Antigravity, Cursor, OpenClaw, Hermes) can inspect
//! and manage skills with typed tool schemas and read-only annotations.

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use serde_json::{Value, json};

use skilldeck_core::manifest::{ExternalPack, Manifest, RepoSkill};
use skilldeck_core::ops::{self, ListFilter};
use skilldeck_core::remote;
use skilldeck_core::scanner;
use skilldeck_core::sync::{self, SyncOptions};

const PROTOCOL_VERSION: &str = "2024-11-05";

pub fn run_stdio(repo_dir: &Path, host_override: Option<&str>) -> Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("parse error: {e}") }
                });
                writeln!(out, "{err}")?;
                out.flush()?;
                continue;
            }
        };

        if let Some(resp) = handle_message(&req, repo_dir, host_override) {
            writeln!(out, "{resp}")?;
            out.flush()?;
        }
    }
    Ok(())
}

pub fn handle_message(req: &Value, repo_dir: &Path, host_override: Option<&str>) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // Notifications (no id) require no response.
    if id.is_none() {
        return None;
    }
    let id = id.unwrap();

    let result = match method {
        "initialize" => {
            let client_ver = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or(PROTOCOL_VERSION);
            Ok(json!({
                "protocolVersion": client_ver,
                "capabilities": {
                    "tools": { "listChanged": false },
                    "resources": { "subscribe": false, "listChanged": false }
                },
                "serverInfo": {
                    "name": "skilldeck",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            Ok(dispatch_tool(name, &args, repo_dir, host_override))
        }
        "resources/list" => Ok(list_resources(repo_dir, host_override)),
        "resources/read" => {
            let uri = params.get("uri").and_then(|v| v.as_str()).unwrap_or("");
            read_resource(uri, repo_dir, host_override)
        }
        _ => Err((-32601, format!("method not found: {method}"))),
    };

    Some(match result {
        Ok(res) => json!({ "jsonrpc": "2.0", "id": id, "result": res }),
        Err((code, msg)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": msg }
        }),
    })
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_skills",
            "description": "List AI agent skills on this host with optional filters by source (in-repo, repo-skill, external, linked-repo, local), tier (common, personal, local-only), agent/consumer name, issues_only, or search query.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": { "type": "string", "enum": ["in-repo", "repo-skill", "external", "linked-repo", "local"] },
                    "tier": { "type": "string" },
                    "agent": { "type": "string", "description": "Filter to skills active in this agent or consumer (e.g. claude, codex, gemini, grok, agents)." },
                    "issues_only": { "type": "boolean" },
                    "query": { "type": "string", "description": "Substring match against skill name, description, or origin." }
                }
            },
            "annotations": { "readOnlyHint": true, "idempotentHint": true }
        },
        {
            "name": "get_skill",
            "description": "Return full details for a single skill: source, tier, origin, canonical path, per-agent link targets, consumer mount status, and SKILL.md content.",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" }
                }
            },
            "annotations": { "readOnlyHint": true, "idempotentHint": true }
        },
        {
            "name": "doctor",
            "description": "Check all configured agent directories for broken symlinks, missing links, missing sources, and real-directory conflicts.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": true, "idempotentHint": true }
        },
        {
            "name": "fleet_status",
            "description": "Return skill inventory for the local host and all configured SSH peers defined in skills.toml [hosts.*].",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": true, "idempotentHint": true }
        },
        {
            "name": "sync_skills",
            "description": "Sync skills from skills.toml to configured agent directories (locally or on a named SSH peer host). Supports dry_run, pull, prune, external, and replace_real.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "host": { "type": "string", "description": "Optional remote peer name from [hosts.*] to run sync on over SSH." },
                    "pull": { "type": "boolean", "default": false },
                    "prune": { "type": "boolean", "default": true },
                    "external": { "type": "boolean", "default": false },
                    "replace_real": { "type": "boolean", "default": false },
                    "dry_run": { "type": "boolean", "default": false }
                }
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "add_repo_skill",
            "description": "Add or update a [[repo_skills]] entry in skills.toml pointing to a skill hosted in another git repository (with optional local_path override and automatic sync).",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "tier": { "type": "string", "default": "common" },
                    "repo": { "type": "string", "description": "Git repository URL for sparse checkout." },
                    "path": { "type": "string", "description": "Subdirectory path inside the git repository containing SKILL.md." },
                    "branch": { "type": "string" },
                    "local_path": { "type": "string", "description": "Optional local checkout path (preferred when present on disk)." },
                    "sync": { "type": "boolean", "default": false, "description": "Run sync immediately after updating skills.toml." }
                }
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "add_external_pack",
            "description": "Add or update an [[external]] 3rd-party skill pack in skills.toml (installed via npx skills).",
            "inputSchema": {
                "type": "object",
                "required": ["source"],
                "properties": {
                    "source": { "type": "string", "description": "Repository slug or URL, e.g. owner/repo." },
                    "enabled": { "type": "boolean", "default": true },
                    "tiers": { "type": "array", "items": { "type": "string" } },
                    "sync": { "type": "boolean", "default": false }
                }
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "remove_skill_entry",
            "description": "Remove a [[repo_skills]] entry (by name) or [[external]] pack (by source) from skills.toml.",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "sync": { "type": "boolean", "default": false, "description": "Also prune stale symlinks after removal." }
                }
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true }
        },
        {
            "name": "set_skill_tier",
            "description": "Move an in-repo skill directory (skills/<old>/<name> -> skills/<new>/<name>) or change a [[repo_skills]] entry's tier in skills.toml.",
            "inputSchema": {
                "type": "object",
                "required": ["name", "tier"],
                "properties": {
                    "name": { "type": "string" },
                    "tier": { "type": "string" },
                    "sync": { "type": "boolean", "default": false }
                }
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true }
        }
    ])
}

fn tool_ok(val: Value) -> Value {
    let text = serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string());
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false
    })
}

fn tool_err(msg: impl Into<String>) -> Value {
    json!({
        "content": [{ "type": "text", "text": msg.into() }],
        "isError": true
    })
}

fn dispatch_tool(
    name: &str,
    args: &Value,
    repo_dir: &Path,
    host_override: Option<&str>,
) -> Value {
    let res: Result<Value> = (|| match name {
        "list_skills" => {
            let manifest = Manifest::load(repo_dir)?;
            let snap = scanner::scan_local(&manifest, repo_dir, host_override);
            let source = match args.get("source").and_then(|v| v.as_str()) {
                Some(s) if !s.is_empty() => Some(ops::parse_source_kind(s)?),
                _ => None,
            };
            let filter = ListFilter {
                source,
                tier: args.get("tier").and_then(|v| v.as_str()).map(String::from),
                agent: args.get("agent").and_then(|v| v.as_str()).map(String::from),
                issues_only: args
                    .get("issues_only")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                query: args.get("query").and_then(|v| v.as_str()).map(String::from),
            };
            let rows: Vec<Value> = ops::filter_skills(&snap, &filter)
                .into_iter()
                .map(|s| {
                    let agents: Vec<&str> = s
                        .cells
                        .iter()
                        .filter(|(_, c)| c.status.is_present())
                        .map(|(k, _)| k.as_str())
                        .collect();
                    json!({
                        "name": s.name,
                        "source": s.source.label(),
                        "tier": s.tier,
                        "origin": s.origin,
                        "active_agents": agents,
                        "has_issue": s.has_issue(),
                        "description": s.description,
                    })
                })
                .collect();
            Ok(json!({
                "host": snap.host,
                "count": rows.len(),
                "total": snap.skills.len(),
                "skills": rows
            }))
        }
        "get_skill" => {
            let want = args
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing required argument 'name'"))?;
            let manifest = Manifest::load(repo_dir)?;
            let snap = scanner::scan_local(&manifest, repo_dir, host_override);
            let rec = snap
                .skills
                .into_iter()
                .find(|s| s.name == want)
                .ok_or_else(|| anyhow::anyhow!("skill '{want}' not found"))?;
            Ok(serde_json::to_value(rec)?)
        }
        "doctor" => {
            let manifest = Manifest::load(repo_dir)?;
            let snap = scanner::scan_local(&manifest, repo_dir, host_override);
            Ok(json!({
                "host": snap.host,
                "healthy": snap.issues.is_empty(),
                "skill_count": snap.skills.len(),
                "issues": snap.issues
            }))
        }
        "fleet_status" => {
            let manifest = Manifest::load(repo_dir)?;
            let local = scanner::scan_local(&manifest, repo_dir, host_override);
            let peers = manifest.peer_hosts(&local.host);
            let peer_res = remote::fetch_all_peers(&peers);
            Ok(json!({
                "local": local,
                "peers": peer_res.into_iter().map(|(n, _, r)| json!({
                    "host": n,
                    "ok": r.is_ok(),
                    "snapshot": r.as_ref().ok(),
                    "error": r.as_ref().err().map(|e| format!("{e:#}")),
                })).collect::<Vec<_>>()
            }))
        }
        "sync_skills" => {
            let pull = args.get("pull").and_then(|v| v.as_bool()).unwrap_or(false);
            let prune = args.get("prune").and_then(|v| v.as_bool()).unwrap_or(true);
            let external = args
                .get("external")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let replace_real = args
                .get("replace_real")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let dry_run = args
                .get("dry_run")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            if let Some(target_host) = args.get("host").and_then(|v| v.as_str()) {
                let manifest = Manifest::load(repo_dir)?;
                let (self_host, _) = manifest.detect_host(host_override);
                if target_host != self_host {
                    let peer = manifest
                        .hosts
                        .get(target_host)
                        .ok_or_else(|| anyhow::anyhow!("unknown host '{target_host}'"))?;
                    let mut argv = vec!["sync"];
                    if pull {
                        argv.push("--pull");
                    }
                    if prune {
                        argv.push("--prune");
                    }
                    if external {
                        argv.push("--external");
                    }
                    if replace_real {
                        argv.push("--replace-real");
                    }
                    if dry_run {
                        argv.push("--dry-run");
                    }
                    let out = remote::run_ssh(peer, &argv, Duration::from_secs(120))?;
                    return Ok(json!({ "host": target_host, "output": out }));
                }
            }

            let opts = SyncOptions {
                pull,
                prune,
                external,
                replace_real,
                dry_run,
                host_override: host_override.map(String::from),
            };
            let rep = sync::run_sync(repo_dir, &opts)?;
            Ok(json!({
                "host": rep.host,
                "linked_slots": rep.linked_slots,
                "actions": rep.actions,
                "warnings": rep.warnings,
                "backup_dir": rep.backup_dir.map(|p| p.display().to_string())
            }))
        }
        "add_repo_skill" => {
            let entry = RepoSkill {
                name: args
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                tier: args
                    .get("tier")
                    .and_then(|v| v.as_str())
                    .unwrap_or("common")
                    .to_string(),
                repo: args.get("repo").and_then(|v| v.as_str()).map(String::from),
                path: args.get("path").and_then(|v| v.as_str()).map(String::from),
                branch: args
                    .get("branch")
                    .and_then(|v| v.as_str())
                    .map(String::from),
                local_path: args
                    .get("local_path")
                    .and_then(|v| v.as_str())
                    .map(String::from),
            };
            let m = ops::add_repo_skill(repo_dir, entry)?;
            let do_sync = args.get("sync").and_then(|v| v.as_bool()).unwrap_or(false);
            let synced = if do_sync {
                Some(
                    sync::run_sync(
                        repo_dir,
                        &SyncOptions {
                            prune: true,
                            host_override: host_override.map(String::from),
                            ..Default::default()
                        },
                    )?
                    .actions,
                )
            } else {
                None
            };
            Ok(json!({ "mutation": m, "sync_actions": synced }))
        }
        "add_external_pack" => {
            let tiers = args
                .get("tiers")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let pack = ExternalPack {
                source: args
                    .get("source")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                enabled: args
                    .get("enabled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
                tiers,
            };
            let m = ops::add_external_pack(repo_dir, pack)?;
            let do_sync = args.get("sync").and_then(|v| v.as_bool()).unwrap_or(false);
            let synced = if do_sync {
                Some(
                    sync::run_sync(
                        repo_dir,
                        &SyncOptions {
                            external: true,
                            host_override: host_override.map(String::from),
                            ..Default::default()
                        },
                    )?
                    .actions,
                )
            } else {
                None
            };
            Ok(json!({ "mutation": m, "sync_actions": synced }))
        }
        "remove_skill_entry" => {
            let target = args
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing required argument 'name'"))?;
            let m = ops::remove_entry(repo_dir, target)?;
            let do_sync = args.get("sync").and_then(|v| v.as_bool()).unwrap_or(false);
            let synced = if do_sync {
                Some(
                    sync::run_sync(
                        repo_dir,
                        &SyncOptions {
                            prune: true,
                            host_override: host_override.map(String::from),
                            ..Default::default()
                        },
                    )?
                    .actions,
                )
            } else {
                None
            };
            Ok(json!({ "mutation": m, "sync_actions": synced }))
        }
        "set_skill_tier" => {
            let target = args
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing required argument 'name'"))?;
            let tier = args
                .get("tier")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing required argument 'tier'"))?;
            let m = ops::set_skill_tier(repo_dir, target, tier)?;
            let do_sync = args.get("sync").and_then(|v| v.as_bool()).unwrap_or(false);
            let synced = if do_sync {
                Some(
                    sync::run_sync(
                        repo_dir,
                        &SyncOptions {
                            prune: true,
                            host_override: host_override.map(String::from),
                            ..Default::default()
                        },
                    )?
                    .actions,
                )
            } else {
                None
            };
            Ok(json!({ "mutation": m, "sync_actions": synced }))
        }
        other => anyhow::bail!("unknown tool '{other}'"),
    })();

    match res {
        Ok(v) => tool_ok(v),
        Err(e) => tool_err(format!("{e:#}")),
    }
}

fn list_resources(repo_dir: &Path, host_override: Option<&str>) -> Value {
    let mut resources = vec![json!({
        "uri": "skilldeck://manifest",
        "name": "skills.toml",
        "description": "Unified skilldeck manifest (agents, hosts, repo_skills, external)",
        "mimeType": "application/toml"
    })];
    if let Ok(manifest) = Manifest::load(repo_dir) {
        let snap = scanner::scan_local(&manifest, repo_dir, host_override);
        for s in snap.skills {
            resources.push(json!({
                "uri": format!("skilldeck://skill/{}", s.name),
                "name": s.name,
                "description": s.description,
                "mimeType": "text/markdown"
            }));
        }
    }
    json!({ "resources": resources })
}

fn read_resource(
    uri: &str,
    repo_dir: &Path,
    host_override: Option<&str>,
) -> std::result::Result<Value, (i32, String)> {
    if uri == "skilldeck://manifest" {
        let text = fs::read_to_string(repo_dir.join("skills.toml"))
            .map_err(|e| (-32603, format!("failed to read skills.toml: {e}")))?;
        return Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "application/toml",
                "text": text
            }]
        }));
    }
    if let Some(name) = uri.strip_prefix("skilldeck://skill/") {
        let manifest = Manifest::load(repo_dir)
            .map_err(|e| (-32603, format!("failed to load manifest: {e:#}")))?;
        let snap = scanner::scan_local(&manifest, repo_dir, host_override);
        let rec = snap
            .skills
            .into_iter()
            .find(|s| s.name == name)
            .ok_or_else(|| (-32602, format!("skill '{name}' not found")))?;
        return Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "text/markdown",
                "text": rec.preview
            }]
        }));
    }
    Err((-32602, format!("unknown resource URI: {uri}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn mcp_initialize_and_tools_list() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("skilldeck-mcp-test-{nanos}"));
        fs::create_dir_all(dir.join("skills/common/demo")).unwrap();
        fs::write(
            dir.join("skills/common/demo/SKILL.md"),
            "---\nname: demo\ndescription: Hello\n---\nBody\n",
        )
        .unwrap();
        fs::write(
            dir.join("skills.toml"),
            "[agents]\nclaude = \"~/.claude/skills\"\n[hosts.default]\nmatch = \"*\"\ntiers = [\"common\"]\nagents = []\n",
        )
        .unwrap();

        let init = handle_message(
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}),
            &dir,
            Some("default"),
        )
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "skilldeck");

        let tools = handle_message(
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
            &dir,
            Some("default"),
        )
        .unwrap();
        assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 9);

        let call = handle_message(
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_skill","arguments":{"name":"demo"}}}),
            &dir,
            Some("default"),
        )
        .unwrap();
        assert_eq!(call["result"]["isError"], false);

        let _ = fs::remove_dir_all(&dir);
    }
}
