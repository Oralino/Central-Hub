//! "Available to hub agents on": which MCP servers the hub passes to other tools' workers.
//! Stored in the hub's own `extensions.json` (names only, no secrets). The servers reach a
//! worker only through `worker_mcp_config`, written per job for that worker process
//! (for Claude Code, an `--mcp-config` file); other tools' configs are never edited for this.

use std::path::Path;

use serde_json::{Map, Value, json};

use super::model::{Kind, Tool};
use super::roots::Roots;
use super::scan::Shares;
use super::writer::raw_mcp_entry;

/// Reads the sharing settings; a missing or broken file means nothing is shared.
pub fn load(path: &Path) -> Shares {
    crate::store::io::load_or_default::<Value>(path)
        .get("shared")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// Saves the sharing settings (hub's own file, so no preview or backup).
pub fn save(path: &Path, shares: &Shares) -> Result<(), String> {
    let body =
        serde_json::to_vec_pretty(&json!({ "shared": shares })).map_err(|e| e.to_string())?;
    crate::store::io::write_atomic_verified(path, &body)
        .map_err(|e| format!("Couldn't save sharing settings: {e}"))
}

/// Updates one extension's sharing. Only MCP servers can be shared, and never with the
/// tool they already belong to.
pub fn set(
    shares: &mut Shares,
    id: &str,
    kind: Kind,
    own: Tool,
    tools: &[Tool],
) -> Result<(), String> {
    if kind != Kind::Mcp {
        return Err("Only MCP servers can be shared with other tools' agents for now.".into());
    }
    let mut list: Vec<Tool> = tools
        .iter()
        .copied()
        .filter(|t| {
            *t != own
                && matches!(
                    t,
                    Tool::ClaudeCode | Tool::Antigravity | Tool::Codex | Tool::Grok
                )
                // Grok already loads `~/.claude.json` directly, so never duplicate Claude Code's servers onto it.
                && !(own == Tool::ClaudeCode && *t == Tool::Grok)
        })
        .collect();
    list.sort();
    list.dedup();
    if list.is_empty() {
        shares.remove(id);
    } else {
        shares.insert(id.to_string(), list);
    }
    Ok(())
}

/// The MCP config for one worker of `target`: every server shared with that tool and
/// turned on in its own tool, in Claude Code's `mcpServers` format. Holds real values, so
/// the job runner writes it to a per-job file and deletes it when the worker ends.
pub fn worker_mcp_config(roots: &Roots, shares: &Shares, target: Tool) -> Value {
    let mut servers = Map::new();
    for (id, tools) in shares {
        if !tools.contains(&target) {
            continue;
        }
        let Ok((tool, name, entry, on)) = raw_mcp_entry(roots, id) else {
            continue;
        };
        if !on {
            continue;
        }
        let mut key = name.clone();
        if servers.contains_key(&key) {
            key = format!("{name}-{}", tool.key());
        }
        servers.insert(key, to_claude_format(&entry));
    }
    json!({ "mcpServers": servers })
}

/// Converts an Antigravity or Claude Code entry to Claude Code's format.
fn to_claude_format(entry: &Value) -> Value {
    let mut out = Map::new();
    if let Some(cmd) = entry.get("command") {
        out.insert("type".into(), json!("stdio"));
        out.insert("command".into(), cmd.clone());
        out.insert(
            "args".into(),
            entry.get("args").cloned().unwrap_or(json!([])),
        );
        out.insert("env".into(), entry.get("env").cloned().unwrap_or(json!({})));
    } else if let Some(url) = ["url", "serverUrl", "httpUrl"]
        .iter()
        .find_map(|k| entry.get(*k))
    {
        let kind = match entry.get("type").and_then(Value::as_str) {
            Some("sse") => "sse",
            _ => "http",
        };
        out.insert("type".into(), json!(kind));
        out.insert("url".into(), url.clone());
        if let Some(h) = entry.get("headers").or_else(|| entry.get("http_headers")) {
            out.insert("headers".into(), h.clone());
        }
    }
    Value::Object(out)
}
