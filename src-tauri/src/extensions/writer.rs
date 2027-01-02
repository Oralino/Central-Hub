//! Plans and applies writes to other tools' configs (T-005, always-hard area).
//! `plan` re-reads the file, builds the new bytes and a masked diff, and returns a preview;
//! nothing is written. `apply` (called only from the owner's "Back up and save") checks the
//! file is byte-for-byte what the plan saw, backs it up, writes atomically and verifies.
//! Plugin install and uninstall run the tool's own CLI after backing up its config files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use super::jsonfile::{JsonDoc, line_diff, section_diff};
use super::mask::{MASK, mask_args, mask_url};
use super::model::{
    Applied, ArgInput, Change, McpForm, McpSpec, Plan, SecretField, SecretInput, Tool, Transport,
};
use super::roots::{PARKED_KEY, Roots};

/// Backups kept per config file (owner decision 2026-12-09: hub backups folder, last 20).
pub const KEEP_BACKUPS: usize = 20;
/// A preview older than this must be made again.
pub const PLAN_TTL: Duration = Duration::from_secs(15 * 60);
/// How long Codex waits for a server on this PC to start. Its own limit is shorter than the first
/// download of an npx or uvx package can take, and the server is then missing from the reply (T-211).
const CODEX_START_SECS: u64 = 120;
const CLI_TIMEOUT: Duration = Duration::from_secs(180);

/// What applying a plan does.
/// Debug is written by hand below so file bytes (which can hold secrets) never print.
#[derive(Clone)]
pub enum Action {
    WriteFile {
        tool: Tool,
        path: PathBuf,
        display: String,
        /// Exact bytes the plan saw; `None` means the file must still not exist.
        expected: Option<Vec<u8>>,
        /// New bytes; `None` deletes the file (undo of a file the hub created).
        new_bytes: Option<Vec<u8>>,
        /// Sections shown in the diff, reused when this change is undone.
        sections: Vec<Vec<String>>,
        message: String,
    },
    /// Moves a skill folder or agent file into or out of `.hub-disabled` (T-008).
    Move {
        from: PathBuf,
        to: PathBuf,
        from_display: String,
        to_display: String,
        message: String,
    },
    RunCli {
        tool: Tool,
        program: PathBuf,
        args: Vec<String>,
        backup_files: Vec<PathBuf>,
        message: String,
    },
}

impl std::fmt::Debug for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Action::WriteFile { display, .. } => write!(f, "WriteFile({display})"),
            Action::RunCli { program, .. } => write!(f, "RunCli({})", program.display()),
            Action::Move {
                from_display,
                to_display,
                ..
            } => {
                write!(f, "Move({from_display} -> {to_display})")
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct Pending {
    pub action: Action,
    pub created: Instant,
    /// For an Undo: the change it undoes, whose record is dropped once applied.
    pub consumes: Option<String>,
}

/// What Undo needs: the file, its backup, and a fingerprint of what the hub wrote.
#[derive(Debug, Clone)]
/// Saved in the hub's app data (`undo.json`) so Undo survives a restart (T-008). Holds paths,
/// a fingerprint and a label only, never file contents.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct UndoRecord {
    pub tool: Tool,
    pub path: PathBuf,
    pub display: String,
    pub backup: Option<PathBuf>,
    pub written: Option<(usize, u64)>,
    pub sections: Vec<Vec<String>>,
    pub label: String,
    /// For a skill or agent move: (where it was, where it went).
    #[serde(default)]
    pub moved: Option<(PathBuf, PathBuf)>,
    #[serde(default)]
    pub created: u64,
}

/// Builds the preview and the action for a change. Reads files fresh; writes nothing.
pub fn plan(
    change: &Change,
    roots: &Roots,
    backups_dir: &Path,
    undo: &HashMap<String, UndoRecord>,
) -> Result<(Plan, Action), String> {
    match change {
        Change::SetEnabled { id, enabled } => plan_set_enabled(roots, backups_dir, id, *enabled),
        Change::AddMcp { tool, spec } => plan_add(roots, backups_dir, *tool, spec),
        Change::EditMcp { id, spec } => plan_edit(roots, backups_dir, id, spec),
        Change::RemoveMcp { id } => plan_remove(roots, backups_dir, id),
        Change::UpdateMcp { id, from, to } => plan_update(roots, backups_dir, id, from, to),
        Change::InstallPlugin { tool, target } => plan_install(roots, backups_dir, *tool, target),
        Change::UninstallPlugin { id } => plan_uninstall(roots, backups_dir, id),
        Change::RestoreBackup { backup_id } => {
            super::backups::plan_restore(roots, backups_dir, backup_id)
        }
        Change::Undo { change_id } => {
            let rec = undo
                .get(change_id)
                .ok_or("That change can't be undone any more. Its record has expired; use Backups instead.")?;
            match &rec.moved {
                Some((from, to)) => super::moves::plan_move_back(roots, rec, from, to),
                None => plan_undo(rec, backups_dir, roots),
            }
        }
    }
}

// ---------- where an MCP server lives ----------

/// A located MCP server: which file and which key holds it.
struct McpLoc {
    tool: Tool,
    /// Key of the map holding the server: "mcpServers" or the parked key.
    map_key: &'static str,
    name: String,
}

fn parse_id(id: &str) -> Result<(Tool, &str, &str), String> {
    let mut parts = id.splitn(3, ':');
    let tool = match parts.next() {
        Some("claudeCode") => Tool::ClaudeCode,
        Some("antigravity") => Tool::Antigravity,
        Some("codex") => Tool::Codex,
        Some("grok") => Tool::Grok,
        Some("claudeAi") => Tool::ClaudeAi,
        _ => return Err("Unknown extension. Rescan and try again.".into()),
    };
    let kind = parts
        .next()
        .ok_or("Unknown extension. Rescan and try again.")?;
    let name = parts
        .next()
        .ok_or("Unknown extension. Rescan and try again.")?;
    Ok((tool, kind, name))
}

fn locate_mcp(roots: &Roots, id: &str) -> Result<(McpLoc, JsonDoc), String> {
    let (tool, kind, name) = parse_id(id)?;
    if kind != "mcp" || name.contains('/') {
        return Err(read_only_msg(tool));
    }
    match tool {
        Tool::ClaudeCode => {
            let path = roots.claude_json();
            let doc = JsonDoc::read(&path, &roots.display(&path), None)?;
            for map_key in ["mcpServers", PARKED_KEY] {
                if doc.value.get(map_key).and_then(|m| m.get(name)).is_some() {
                    let loc = McpLoc {
                        tool,
                        map_key,
                        name: name.to_string(),
                    };
                    return Ok((loc, doc));
                }
            }
            Err(format!(
                "{name} isn't in {} any more. Rescan.",
                roots.display(&roots.claude_json())
            ))
        }
        Tool::Antigravity => {
            let path = roots.agy_mcp();
            let doc = JsonDoc::read(&path, &roots.display(&path), None)?;
            if doc
                .value
                .get("mcpServers")
                .and_then(|m| m.get(name))
                .is_some()
            {
                let loc = McpLoc {
                    tool,
                    map_key: "mcpServers",
                    name: name.to_string(),
                };
                return Ok((loc, doc));
            }
            Err(format!(
                "{name} isn't in {} any more. Rescan.",
                roots.display(&roots.agy_mcp())
            ))
        }
        _ => Err(read_only_msg(tool)),
    }
}

fn read_only_msg(tool: Tool) -> String {
    match tool {
        Tool::Codex => {
            "Central can add, remove and turn off Codex servers, but not change this. Edit it in Codex."
                .into()
        }
        Tool::Grok => {
            "Central can add, remove and turn off Grok MCP servers, but not change this. Manage it in Grok."
                .into()
        }
        Tool::ClaudeAi => "claude.ai connectors are managed on claude.ai.".into(),
        _ => "This item is read-only here. Use Show in folder to change it.".into(),
    }
}

fn subtitle(tool: Tool) -> String {
    match tool {
        Tool::ClaudeCode => "Claude Code reads this file when a new session starts.".into(),
        Tool::Antigravity => "Antigravity reads this file on its next start.".into(),
        Tool::Codex => "Codex reads this file when a chat's next reply starts.".into(),
        Tool::Grok => "Grok reads this file when a new session starts.".into(),
        _ => String::new(),
    }
}

// ---------- the edit form ----------

/// Masked starting values for the edit form.
pub fn mcp_form(roots: &Roots, id: &str) -> Result<McpForm, String> {
    let (loc, doc) = locate_mcp(roots, id)?;
    let entry = &doc.value[loc.map_key][&loc.name];
    let (url_key, url) = entry_url(entry);
    let transport = if url_key.is_some() && entry.get("command").is_none() {
        Transport::Http
    } else {
        Transport::Stdio
    };
    let args = string_list(entry.get("args"));
    let (url, url_masked) = match url {
        Some(u) => {
            let (m, masked) = mask_url(&u);
            (Some(m), masked)
        }
        None => (None, false),
    };
    let fields = |key: &str| -> Vec<SecretField> {
        entry
            .get(key)
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .map(|(k, v)| SecretField {
                        key: k.clone(),
                        has_value: !v.is_null(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    Ok(McpForm {
        name: loc.name.clone(),
        transport,
        command: entry
            .get("command")
            .and_then(Value::as_str)
            .map(str::to_string),
        args: mask_args(&args),
        url,
        url_masked,
        env: fields("env"),
        headers: fields("headers"),
    })
}

fn entry_url(entry: &Value) -> (Option<&'static str>, Option<String>) {
    for k in ["url", "serverUrl", "httpUrl"] {
        if let Some(u) = entry.get(k).and_then(Value::as_str) {
            return (Some(k), Some(u.to_string()));
        }
    }
    (None, None)
}

fn string_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|i| {
                    i.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| i.to_string())
                })
                .collect()
        })
        .unwrap_or_default()
}

// ---------- building entries ----------

pub(super) fn valid_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 64 {
        return Err("Enter a name of 1 to 64 characters.".into());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("Use only letters, digits, - and _ in the name.".into());
    }
    Ok(())
}

fn no_mask(s: &str) -> Result<(), String> {
    if s.contains(MASK) {
        Err("A field still holds •••••. Type the real value, or put the line back where it was to keep the stored one.".into())
    } else {
        Ok(())
    }
}

/// Builds the server entry for `spec`, starting from `old` (edit) so fields the form doesn't
/// cover are kept, and resolving "keep" inputs against it.
/// `old_name` is the current name on edit: an unchanged name is not re-validated, so servers
/// named outside the hub's rules (dots, spaces) can still be edited.
fn build_entry(
    tool: Tool,
    spec: &McpSpec,
    old: Option<&Value>,
    old_name: Option<&str>,
) -> Result<Value, String> {
    if old_name != Some(spec.name.as_str()) {
        valid_name(&spec.name)?;
    }
    let mut e: Map<String, Value> = old.and_then(Value::as_object).cloned().unwrap_or_default();
    let old_args = string_list(old.and_then(|o| o.get("args")));
    let old_masked: Vec<bool> = mask_args(&old_args).iter().map(|f| f.masked).collect();
    let resolve_secrets =
        |inputs: &[SecretInput], key: &str| -> Result<Map<String, Value>, String> {
            let old_map = old.and_then(|o| o.get(key)).and_then(Value::as_object);
            let mut out = Map::new();
            for i in inputs {
                let k = i.key.trim();
                if k.is_empty() {
                    return Err("Every variable and header needs a name.".into());
                }
                if out.contains_key(k) {
                    return Err(format!("{k} is listed twice."));
                }
                let v = match &i.value {
                    Some(v) => {
                        no_mask(v)?;
                        Value::String(v.clone())
                    }
                    None => old_map
                        .and_then(|m| m.get(k))
                        .cloned()
                        .ok_or_else(|| format!("There's no stored value for {k}. Enter one."))?,
                };
                out.insert(k.to_string(), v);
            }
            Ok(out)
        };
    match spec.transport {
        Transport::Stdio => {
            let cmd = spec.command.as_deref().map(str::trim).unwrap_or("");
            if cmd.is_empty() {
                return Err("Enter the command that starts the server.".into());
            }
            no_mask(cmd)?;
            let mut args = Vec::new();
            for a in &spec.args {
                match a {
                    // Only hidden arguments can be kept; visible ones are always sent as text.
                    ArgInput::Keep(i) if old_masked.get(*i) == Some(&true) => {
                        args.push(Value::String(old_args[*i].clone()))
                    }
                    ArgInput::Keep(_) => {
                        return Err(
                            "A hidden argument to keep no longer exists. Open the form again."
                                .into(),
                        );
                    }
                    ArgInput::Set(s) => {
                        no_mask(s)?;
                        args.push(Value::String(s.clone()));
                    }
                }
            }
            for k in ["url", "serverUrl", "httpUrl", "headers"] {
                e.remove(k);
            }
            if tool == Tool::ClaudeCode {
                e.insert("type".into(), json!("stdio"));
            }
            e.insert("command".into(), Value::String(cmd.to_string()));
            e.insert("args".into(), Value::Array(args));
            let env = resolve_secrets(&spec.env, "env")?;
            if !env.is_empty() || tool == Tool::ClaudeCode {
                e.insert("env".into(), Value::Object(env));
            } else {
                e.remove("env");
            }
        }
        Transport::Http => {
            let (old_key, old_url) = old.map(entry_url).unwrap_or((None, None));
            let url = if spec.url_keep {
                old_url.ok_or("There's no stored URL to keep. Enter one.")?
            } else {
                let u = spec.url.as_deref().map(str::trim).unwrap_or("");
                no_mask(u)?;
                if !(u.starts_with("http://") || u.starts_with("https://")) {
                    return Err("Enter a URL that starts with http:// or https://.".into());
                }
                u.to_string()
            };
            for k in ["command", "args", "env", "url", "serverUrl", "httpUrl"] {
                e.remove(k);
            }
            if spec.sse && tool != Tool::ClaudeCode {
                return Err(format!(
                    "{} can't use this server: it only offers the older SSE connection.",
                    tool.label()
                ));
            }
            let old_type = e.get("type").and_then(Value::as_str);
            if tool == Tool::ClaudeCode && !matches!(old_type, Some("http" | "sse")) {
                e.insert("type".into(), json!(if spec.sse { "sse" } else { "http" }));
            }
            // `agy mcp add` writes `serverUrl` (checked 2026-12-29, T-211).
            let new_key = if tool == Tool::Antigravity {
                "serverUrl"
            } else {
                "url"
            };
            e.insert(old_key.unwrap_or(new_key).into(), Value::String(url));
            let headers = resolve_secrets(&spec.headers, "headers")?;
            if headers.is_empty() {
                e.remove("headers");
            } else {
                e.insert("headers".into(), Value::Object(headers));
            }
        }
    }
    Ok(Value::Object(e))
}

/// Replaces key `old` with `new` (and its value) in place, keeping the map's order.
fn rename_in_place(
    map: &Map<String, Value>,
    old: &str,
    new: &str,
    value: Value,
) -> Map<String, Value> {
    map.iter()
        .map(|(k, v)| {
            if k == old {
                (new.to_string(), value.clone())
            } else {
                (k.clone(), v.clone())
            }
        })
        .collect()
}

// ---------- plans ----------

#[allow(clippy::too_many_arguments)]
pub(super) fn file_plan(
    title: String,
    tool: Tool,
    doc: &JsonDoc,
    roots: &Roots,
    backups_dir: &Path,
    new_value: &Value,
    sections: Vec<Vec<String>>,
    message: String,
) -> (Plan, Action) {
    let display = roots.display(&doc.path);
    let diff = section_diff(&doc.value, new_value, &sections);
    let mut notes = Vec::new();
    if doc.rewrites_other_lines(new_value) {
        notes.push("Spacing elsewhere in this file will be rewritten in the same style; the values stay the same.".into());
    }
    let backups = match &doc.original {
        Some(_) => vec![roots.display(&backup_path(backups_dir, tool, &doc.path, "<time>"))],
        None => {
            notes.push(
                "This file doesn't exist yet, so there's nothing to back up. The hub creates it."
                    .into(),
            );
            Vec::new()
        }
    };
    let plan = Plan {
        plan_id: String::new(),
        file_label: "File to change".into(),
        title,
        subtitle: subtitle(tool),
        files: vec![display.clone()],
        diff,
        command: None,
        backups,
        notes,
    };
    let action = Action::WriteFile {
        tool,
        path: doc.path.clone(),
        display,
        expected: doc.original.clone(),
        new_bytes: Some(doc.render(new_value)),
        sections,
        message,
    };
    (plan, action)
}

fn path(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

fn plan_set_enabled(
    roots: &Roots,
    backups_dir: &Path,
    id: &str,
    enabled: bool,
) -> Result<(Plan, Action), String> {
    let (tool, kind, name) = parse_id(id)?;
    let verb = if enabled { "Turn on" } else { "Turn off" };
    let done = if enabled { "Turned on" } else { "Turned off" };
    match (tool, kind) {
        (Tool::Codex, "mcp" | "plugin") | (Tool::Grok, "mcp") => {
            let (display, original, text) = read_toml(roots, tool)?;
            let table = if kind == "mcp" {
                "mcp_servers"
            } else {
                "plugins"
            };
            let new = super::codextoml::set_enabled(tool, &text, table, name, enabled)?;
            Ok(toml_plan(
                roots,
                backups_dir,
                tool,
                display,
                original,
                (format!("{verb} {name}"), format!("{done} {name}.")),
                // No lines around it: a neighbour could hold a secret.
                line_diff(&text, &new, 0),
                new,
                name,
            ))
        }
        (Tool::Grok, "plugin") => {
            Err("Central doesn't manage Grok plugins. Manage them in Grok with /plugins.".into())
        }
        (Tool::ClaudeCode | Tool::Antigravity, "mcp") => {
            let (loc, doc) = locate_mcp(roots, id)?;
            let mut v = doc.value.clone();
            let sections = if tool == Tool::ClaudeCode {
                let currently_on = loc.map_key == "mcpServers";
                if currently_on == enabled {
                    return Err(format!(
                        "{name} is already {}.",
                        if enabled { "on" } else { "off" }
                    ));
                }
                let (from, to) = if enabled {
                    (PARKED_KEY, "mcpServers")
                } else {
                    ("mcpServers", PARKED_KEY)
                };
                if v.get(to).and_then(|m| m.get(name)).is_some() {
                    return Err(format!(
                        "Another {name} is already in {to}. Rename or remove one first."
                    ));
                }
                let entry = v[from]
                    .as_object_mut()
                    .and_then(|m| m.shift_remove(name))
                    .ok_or("Server not found. Rescan.")?;
                if !v.get(to).is_some_and(Value::is_object) {
                    v[to] = json!({});
                }
                v[to]
                    .as_object_mut()
                    .unwrap()
                    .insert(name.to_string(), entry);
                if v[PARKED_KEY].as_object().is_some_and(Map::is_empty) {
                    v.as_object_mut().unwrap().shift_remove(PARKED_KEY);
                }
                vec![path(&["mcpServers"]), path(&[PARKED_KEY])]
            } else {
                let entry = v["mcpServers"][name]
                    .as_object_mut()
                    .ok_or("Server not found. Rescan.")?;
                let disabled = entry
                    .get("disabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if disabled != enabled {
                    return Err(format!(
                        "{name} is already {}.",
                        if enabled { "on" } else { "off" }
                    ));
                }
                if enabled {
                    entry.shift_remove("disabled");
                } else {
                    entry.insert("disabled".into(), json!(true));
                }
                vec![path(&["mcpServers", name])]
            };
            let mut out = file_plan(
                format!("{verb} {name}"),
                tool,
                &doc,
                roots,
                backups_dir,
                &v,
                sections,
                format!("{done} {name}."),
            );
            if tool == Tool::ClaudeCode && !enabled {
                out.0.notes.push(format!(
                    "Claude Code has no off switch for user MCP servers, so the hub moves the entry to \"{PARKED_KEY}\" in the same file. Turn on moves it back."
                ));
            }
            Ok(out)
        }
        (Tool::ClaudeCode, "plugin") => {
            let p = roots.claude_settings();
            let doc = JsonDoc::read(&p, &roots.display(&p), None)?;
            let mut v = doc.value.clone();
            if !v.get("enabledPlugins").is_some_and(Value::is_object) {
                v["enabledPlugins"] = json!({});
            }
            let cur = v["enabledPlugins"]
                .get(name)
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if cur == enabled {
                return Err(format!(
                    "{name} is already {}.",
                    if enabled { "on" } else { "off" }
                ));
            }
            v["enabledPlugins"][name] = json!(enabled);
            let short = name.split('@').next().unwrap_or(name);
            Ok(file_plan(
                format!("{verb} {short}"),
                tool,
                &doc,
                roots,
                backups_dir,
                &v,
                vec![path(&["enabledPlugins"])],
                format!("{done} {short}."),
            ))
        }
        (Tool::Antigravity, "plugin") => {
            let p = roots.agy_config();
            let doc = JsonDoc::read(&p, &roots.display(&p), Some(json!({})))?;
            let mut v = doc.value.clone();
            if !v.get("plugins").is_some_and(Value::is_object) {
                v["plugins"] = json!({});
            }
            if !v["plugins"].get(name).is_some_and(Value::is_object) {
                v["plugins"][name] = json!({});
            }
            let cur = v["plugins"][name]
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            if cur == enabled {
                return Err(format!(
                    "{name} is already {}.",
                    if enabled { "on" } else { "off" }
                ));
            }
            v["plugins"][name]["enabled"] = json!(enabled);
            Ok(file_plan(
                format!("{verb} {name}"),
                tool,
                &doc,
                roots,
                backups_dir,
                &v,
                vec![path(&["plugins", name])],
                format!("{done} {name}."),
            ))
        }
        (Tool::ClaudeCode, "skill" | "agent") | (Tool::Antigravity, "skill")
            if !name.contains('/') =>
        {
            super::moves::plan_toggle(roots, id, enabled)
        }
        _ => Err(
            if matches!(tool, Tool::Codex | Tool::Grok | Tool::ClaudeAi) {
                read_only_msg(tool)
            } else {
                format!(
                    "{} has no off switch for this. Use Show in folder to change it.",
                    tool.label()
                )
            },
        ),
    }
}

fn mcp_file(roots: &Roots, tool: Tool) -> Result<JsonDoc, String> {
    match tool {
        Tool::ClaudeCode => {
            let p = roots.claude_json();
            JsonDoc::read(&p, &roots.display(&p), None)
        }
        Tool::Antigravity => {
            if !roots.gemini_config().is_dir() {
                return Err("Antigravity isn't installed.".into());
            }
            let p = roots.agy_mcp();
            JsonDoc::read(&p, &roots.display(&p), Some(json!({"mcpServers": {}})))
        }
        // `plan_add_codex` handles Codex's TOML before this is reached.
        Tool::Codex | Tool::Grok => Err(read_only_msg(tool)),
        Tool::ClaudeAi => Err("claude.ai connectors are managed on claude.ai.".into()),
        Tool::Hub => Err("The hub has no MCP servers of its own.".into()),
    }
}

fn exists_anywhere(v: &Value, name: &str) -> bool {
    ["mcpServers", PARKED_KEY]
        .iter()
        .any(|k| v.get(*k).and_then(|m| m.get(name)).is_some())
}

fn plan_add(
    roots: &Roots,
    backups_dir: &Path,
    tool: Tool,
    spec: &McpSpec,
) -> Result<(Plan, Action), String> {
    if spec.args.iter().any(|a| matches!(a, ArgInput::Keep(_)))
        || spec.url_keep
        || spec
            .env
            .iter()
            .chain(&spec.headers)
            .any(|s| s.value.is_none())
    {
        return Err("A new server has no stored values to keep. Fill in every field.".into());
    }
    let entry = build_entry(tool, spec, None, None)?;
    if matches!(tool, Tool::Codex | Tool::Grok) {
        let mut entry = entry;
        if tool == Tool::Codex && spec.transport == Transport::Stdio {
            entry["startup_timeout_sec"] = json!(CODEX_START_SECS);
        }
        return plan_add_toml(roots, backups_dir, tool, &spec.name, &entry);
    }
    let doc = mcp_file(roots, tool)?;
    if exists_anywhere(&doc.value, &spec.name) {
        return Err(format!(
            "{} already has a server called {}. Pick another name.",
            tool.label(),
            spec.name
        ));
    }
    let mut v = doc.value.clone();
    if !v.get("mcpServers").is_some_and(Value::is_object) {
        v["mcpServers"] = json!({});
    }
    v["mcpServers"][&spec.name] = entry;
    Ok(file_plan(
        format!("Add {} to {}", spec.name, tool.label()),
        tool,
        &doc,
        roots,
        backups_dir,
        &v,
        vec![path(&["mcpServers", &spec.name])],
        format!("Added {}.", spec.name),
    ))
}

/// Codex and Grok keep their servers in TOML, so both share `codextoml`: the new server goes at
/// the end of the file, and the preview shows only the masked added lines (T-211, T-230).
fn plan_add_toml(
    roots: &Roots,
    backups_dir: &Path,
    tool: Tool,
    name: &str,
    entry: &Value,
) -> Result<(Plan, Action), String> {
    let (display, original, text) = read_toml(roots, tool)?;
    if tool == Tool::Grok
        && super::scan::grok_loads_claude_mcps(roots)
        && claude_has_active_mcp(roots, name)
    {
        return Err(format!(
            "Grok already loads {name} from Claude Code ({}). Change it in Claude Code, or pick another name.",
            roots.display(&roots.claude_json())
        ));
    }
    let new = super::codextoml::append_server(tool, &text, name, entry)?;
    let diff = super::codextoml::preview(tool, name, entry)
        .lines()
        .map(|l| super::model::DiffLine {
            kind: super::model::DiffKind::Add,
            text: l.to_string(),
        })
        .collect();
    Ok(toml_plan(
        roots,
        backups_dir,
        tool,
        display,
        original,
        (
            format!("Add {name} to {}", tool.label()),
            format!("Added {name}."),
        ),
        diff,
        new,
        name,
    ))
}

/// True when `~/.claude.json` has an active user-level MCP server matching `name`.
fn claude_has_active_mcp(roots: &Roots, name: &str) -> bool {
    let Ok(bytes) = std::fs::read(roots.claude_json()) else {
        return false;
    };
    let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let Ok(v) = serde_json::from_slice::<Value>(body) else {
        return false;
    };
    v.get("mcpServers")
        .and_then(Value::as_object)
        .is_some_and(|m| m.keys().any(|k| k.eq_ignore_ascii_case(name)))
}

type TomlFile = (String, Option<Vec<u8>>, String);

fn toml_path(roots: &Roots, tool: Tool) -> PathBuf {
    if tool == Tool::Grok {
        roots.grok_config()
    } else {
        roots.codex_config()
    }
}

/// Codex's or Grok's config as shown to the owner, its exact bytes (`None`: no file yet) and text.
fn read_toml(roots: &Roots, tool: Tool) -> Result<TomlFile, String> {
    let installed = if tool == Tool::Grok {
        roots.grok_exe().is_file()
    } else {
        roots.codex_dir().is_dir()
    };
    if !installed {
        return Err(format!(
            "{} isn't installed. Install it, then rescan.",
            tool.label()
        ));
    }
    let path = toml_path(roots, tool);
    let display = roots.display(&path);
    let original = read_opt(&path)?;
    let text = std::str::from_utf8(original.as_deref().unwrap_or_default())
        .map_err(|_| format!("{display} isn't plain text, so Central left it alone."))?
        .to_string();
    Ok((display, original, text))
}

/// The preview and write of a changed Codex or Grok config. `words` are title and done message.
#[allow(clippy::too_many_arguments)]
fn toml_plan(
    roots: &Roots,
    backups_dir: &Path,
    tool: Tool,
    display: String,
    original: Option<Vec<u8>>,
    words: (String, String),
    diff: Vec<super::model::DiffLine>,
    new: String,
    name: &str,
) -> (Plan, Action) {
    let path = toml_path(roots, tool);
    let mut notes = Vec::new();
    let mut backups = Vec::new();
    if original.is_some() {
        backups.push(roots.display(&backup_path(backups_dir, tool, &path, "<time>")));
    } else {
        notes.push(
            "This file doesn't exist yet, so there's nothing to back up. The hub creates it."
                .into(),
        );
    }
    let plan = Plan {
        plan_id: String::new(),
        file_label: "File to change".into(),
        title: words.0,
        subtitle: subtitle(tool),
        files: vec![display.clone()],
        diff,
        command: None,
        backups,
        notes,
    };
    let action = Action::WriteFile {
        tool,
        path,
        display,
        expected: original,
        new_bytes: Some(new.into_bytes()),
        sections: vec![vec!["mcp_servers".into(), name.to_string()]],
        message: words.1,
    };
    (plan, action)
}

/// Removes `[mcp_servers.<name>]` from `~/.grok/config.toml` through `codextoml::remove_server`,
/// keeping comments and unrelated settings and backing up the file first (T-230).
fn plan_remove_grok(
    roots: &Roots,
    backups_dir: &Path,
    name: &str,
) -> Result<(Plan, Action), String> {
    let (display, original, text) = read_toml(roots, Tool::Grok)?;
    let entry = toml::from_str::<toml::Table>(text.trim_start_matches('\u{feff}'))
        .ok()
        .and_then(|t| serde_json::to_value(t.get("mcp_servers")?.get(name)?).ok())
        .ok_or_else(|| format!("{name} isn't in Grok's config any more. Rescan."))?;
    let new = super::codextoml::remove_server(Tool::Grok, &text, name)?;
    let diff = super::codextoml::preview(Tool::Grok, name, &entry)
        .lines()
        .map(|l| super::model::DiffLine {
            kind: super::model::DiffKind::Del,
            text: l.to_string(),
        })
        .collect();
    let mut out = toml_plan(
        roots,
        backups_dir,
        Tool::Grok,
        display,
        original,
        (format!("Remove {name}"), format!("Removed {name}.")),
        diff,
        new,
        name,
    );
    out.0
        .notes
        .push("Undo puts it back from the backup.".into());
    Ok(out)
}

/// Codex's own `codex mcp remove`: it edits its TOML in place, which Central only appends to.
fn plan_remove_codex(
    roots: &Roots,
    backups_dir: &Path,
    name: &str,
) -> Result<(Plan, Action), String> {
    valid_name(name)?;
    let codex = crate::providers::openai::find_codex_program()
        .ok_or("Couldn't find the codex command. Remove the server in Codex.")?;
    let path = roots.codex_config();
    let mut args: Vec<String> = codex
        .prefix
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    args.extend(["mcp".into(), "remove".into(), name.to_string()]);
    let plan = Plan {
        plan_id: String::new(),
        file_label: "File to change".into(),
        title: format!("Remove {name}"),
        subtitle: "Codex does this itself; the hub runs its command.".into(),
        files: vec![roots.display(&path)],
        diff: Vec::new(),
        command: Some(format!("codex mcp remove {name}")),
        backups: vec![roots.display(&backup_path(backups_dir, Tool::Codex, &path, "<time>"))],
        notes: vec!["Undo isn't offered for this one. The backup holds the old file.".into()],
    };
    let action = Action::RunCli {
        tool: Tool::Codex,
        program: codex.program,
        args,
        backup_files: vec![path],
        message: format!("Removed {name}."),
    };
    Ok((plan, action))
}

fn plan_edit(
    roots: &Roots,
    backups_dir: &Path,
    id: &str,
    spec: &McpSpec,
) -> Result<(Plan, Action), String> {
    let (loc, doc) = locate_mcp(roots, id)?;
    let old = doc.value[loc.map_key][&loc.name].clone();
    let entry = build_entry(loc.tool, spec, Some(&old), Some(&loc.name))?;
    let mut v = doc.value.clone();
    if spec.name != loc.name && exists_anywhere(&v, &spec.name) {
        return Err(format!(
            "There's already a server called {}. Pick another name.",
            spec.name
        ));
    }
    let map = v[loc.map_key].as_object().cloned().unwrap_or_default();
    v[loc.map_key] = Value::Object(rename_in_place(&map, &loc.name, &spec.name, entry));
    if v == doc.value {
        return Err("Nothing changed.".into());
    }
    let sections = if spec.name == loc.name {
        vec![path(&[loc.map_key, &loc.name])]
    } else {
        vec![path(&[loc.map_key])]
    };
    Ok(file_plan(
        format!("Edit {}", loc.name),
        loc.tool,
        &doc,
        roots,
        backups_dir,
        &v,
        sections,
        format!("Saved {}.", spec.name),
    ))
}

fn plan_remove(roots: &Roots, backups_dir: &Path, id: &str) -> Result<(Plan, Action), String> {
    if let Ok((Tool::Codex, "mcp", name)) = parse_id(id) {
        return plan_remove_codex(roots, backups_dir, name);
    }
    if let Ok((Tool::Grok, "mcp", name)) = parse_id(id) {
        return plan_remove_grok(roots, backups_dir, name);
    }
    let (loc, doc) = locate_mcp(roots, id)?;
    let mut v = doc.value.clone();
    v[loc.map_key]
        .as_object_mut()
        .and_then(|m| m.shift_remove(&loc.name));
    if loc.map_key == PARKED_KEY && v[PARKED_KEY].as_object().is_some_and(Map::is_empty) {
        v.as_object_mut().unwrap().shift_remove(PARKED_KEY);
    }
    let mut out = file_plan(
        format!("Remove {}", loc.name),
        loc.tool,
        &doc,
        roots,
        backups_dir,
        &v,
        vec![path(&[loc.map_key, &loc.name])],
        format!("Removed {}.", loc.name),
    );
    out.0
        .notes
        .push("Undo puts it back from the backup.".into());
    Ok(out)
}

/// Replaces one argument, a package with its version (T-212). The preview shows that change only.
fn plan_update(
    roots: &Roots,
    backups_dir: &Path,
    id: &str,
    from: &str,
    to: &str,
) -> Result<(Plan, Action), String> {
    let (tool, _, name) = parse_id(id)?;
    let words = (format!("Update {name}"), format!("Updated {name} to {to}."));
    if matches!(tool, Tool::Codex | Tool::Grok) {
        let (display, original, text) = read_toml(roots, tool)?;
        let new = super::codextoml::set_arg(tool, &text, name, from, to)?;
        let line = |kind, text: &str| super::model::DiffLine {
            kind,
            text: text.to_string(),
        };
        let diff = vec![
            line(super::model::DiffKind::Del, from),
            line(super::model::DiffKind::Add, to),
        ];
        return Ok(toml_plan(
            roots,
            backups_dir,
            tool,
            display,
            original,
            words,
            diff,
            new,
            name,
        ));
    }
    let (loc, doc) = locate_mcp(roots, id)?;
    let mut v = doc.value.clone();
    let arg = v[loc.map_key][&loc.name]["args"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|x| x.as_str() == Some(from)))
        .ok_or_else(|| format!("{name} changed since. Rescan and try again."))?;
    *arg = json!(to);
    Ok(file_plan(
        words.0,
        tool,
        &doc,
        roots,
        backups_dir,
        &v,
        vec![path(&[loc.map_key, &loc.name])],
        words.1,
    ))
}

/// Finds a program on PATH (with PATHEXT), for `claude`.
pub(super) fn find_on_path(name: &str) -> Option<PathBuf> {
    let exts: Vec<String> = std::env::var("PATHEXT")
        .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
        .split(';')
        .map(|e| e.to_ascii_lowercase())
        .collect();
    std::env::split_paths(&std::env::var_os("PATH")?).find_map(|dir| {
        exts.iter()
            .map(|e| dir.join(format!("{name}{e}")))
            .find(|p| p.is_file())
    })
}

fn cli_for(roots: &Roots, tool: Tool) -> Result<PathBuf, String> {
    match tool {
        Tool::ClaudeCode => {
            find_on_path("claude").ok_or("Couldn't find the claude command on PATH.".into())
        }
        Tool::Antigravity => {
            let p = roots.agy_exe();
            if p.is_file() {
                Ok(p)
            } else {
                find_on_path("agy").ok_or("Couldn't find Antigravity's agy command.".into())
            }
        }
        _ => Err(read_only_msg(tool)),
    }
}

fn plugin_backup_files(roots: &Roots, tool: Tool) -> Vec<PathBuf> {
    let files = match tool {
        Tool::ClaudeCode => vec![roots.claude_settings(), roots.claude_installed_plugins()],
        Tool::Codex => vec![roots.codex_config()],
        _ => vec![roots.agy_config()],
    };
    files.into_iter().filter(|p| p.is_file()).collect()
}

fn cli_plan(
    roots: &Roots,
    backups_dir: &Path,
    tool: Tool,
    title: String,
    args: Vec<String>,
    message: String,
) -> Result<(Plan, Action), String> {
    let files = plugin_backup_files(roots, tool);
    // Codex may run through node, which isn't what the owner would type.
    let (program, name, args, typed) = if tool == Tool::Codex {
        let c = crate::providers::openai::find_codex_program()
            .ok_or("Couldn't find the codex command.")?;
        let typed = args.join(" ");
        let prefix = c.prefix.iter().map(|p| p.to_string_lossy().to_string());
        let all: Vec<String> = prefix.chain(args).collect();
        (c.program, "codex".to_string(), all, typed)
    } else {
        let program = cli_for(roots, tool)?;
        let name = program
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let typed = args.join(" ");
        (program, name, args, typed)
    };
    let shown = format!("{name} {typed}");
    let plan = Plan {
        plan_id: String::new(),
        file_label: "File to change".into(),
        title,
        subtitle: format!("{} does this itself; the hub runs its command.", tool.label()),
        files: files.iter().map(|p| roots.display(p)).collect(),
        diff: Vec::new(),
        command: Some(shown),
        backups: files.iter().map(|p| roots.display(&backup_path(backups_dir, tool, p, "<time>"))).collect(),
        notes: vec![
            "It may download files. Plugin files themselves are not backed up, so Undo isn't offered; uninstall instead.".into(),
        ],
    };
    let action = Action::RunCli {
        tool,
        program,
        args,
        backup_files: files,
        message,
    };
    Ok((plan, action))
}

fn plan_install(
    roots: &Roots,
    backups_dir: &Path,
    tool: Tool,
    target: &str,
) -> Result<(Plan, Action), String> {
    let t = target.trim();
    if t.is_empty() || t.len() > 300 || t.starts_with('-') || t.chars().any(char::is_control) {
        return Err("Enter a plugin name (name@marketplace) or a folder path.".into());
    }
    let args = match tool {
        Tool::ClaudeCode => vec!["plugin".into(), "install".into(), t.to_string()],
        Tool::Antigravity => vec!["plugin".into(), "install".into(), t.to_string()],
        Tool::Codex => vec!["plugin".into(), "add".into(), t.to_string()],
        Tool::Grok => {
            return Err(
                "Central doesn't manage Grok plugins. Manage them in Grok with /plugins.".into(),
            );
        }
        _ => return Err(read_only_msg(tool)),
    };
    cli_plan(
        roots,
        backups_dir,
        tool,
        format!("Install {t}"),
        args,
        format!("Installed {t}."),
    )
}

fn plan_uninstall(roots: &Roots, backups_dir: &Path, id: &str) -> Result<(Plan, Action), String> {
    let (tool, kind, name) = parse_id(id)?;
    if tool == Tool::Grok {
        return Err(
            "Central doesn't manage Grok plugins. Manage them in Grok with /plugins.".into(),
        );
    }
    if kind != "plugin" || tool == Tool::ClaudeAi {
        return Err(read_only_msg(tool));
    }
    let short = name.split('@').next().unwrap_or(name);
    cli_plan(
        roots,
        backups_dir,
        tool,
        format!("Uninstall {short}"),
        vec![
            "plugin".into(),
            if tool == Tool::Codex {
                "remove"
            } else {
                "uninstall"
            }
            .into(),
            name.to_string(),
        ],
        format!("Uninstalled {short}."),
    )
}

fn plan_undo(
    rec: &UndoRecord,
    backups_dir: &Path,
    roots: &Roots,
) -> Result<(Plan, Action), String> {
    // Undo records are read from disk: only act on files the hub writes.
    let known = super::backups::managed_files(roots)
        .into_iter()
        .map(|(_, p, _)| p)
        .chain([
            roots.claude_installed_plugins(),
            roots.codex_config(),
            roots.grok_config(),
        ])
        .any(|p| p == rec.path);
    let backup_ok = rec
        .backup
        .as_ref()
        .is_none_or(|b| b.starts_with(backups_dir));
    if !known || !backup_ok {
        return Err(
            "This undo record points outside the files the hub manages, so it was ignored.".into(),
        );
    }
    let current = read_opt(&rec.path)?;
    if fingerprint(current.as_deref()) != rec.written {
        let hint = rec
            .backup
            .as_ref()
            .map(|b| format!(" The backup is at {}.", b.display()))
            .unwrap_or_default();
        return Err(format!(
            "{} changed after the hub wrote it, so Undo would lose those changes.{hint}",
            rec.display
        ));
    }
    let restored = match &rec.backup {
        Some(b) => Some(std::fs::read(b).map_err(|e| format!("Couldn't read the backup: {e}."))?),
        None => None,
    };
    let is_toml = rec.path.extension().is_some_and(|e| e == "toml");
    let parse = |b: Option<&[u8]>| -> Value {
        if is_toml {
            return b
                .and_then(|b| std::str::from_utf8(b).ok())
                .and_then(|t| toml::from_str::<toml::Table>(t.trim_start_matches('\u{feff}')).ok())
                .and_then(|t| serde_json::to_value(t).ok())
                .unwrap_or(Value::Null);
        }
        b.and_then(|b| serde_json::from_slice(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)).ok())
            .unwrap_or(Value::Null)
    };
    let (before, after) = (parse(current.as_deref()), parse(restored.as_deref()));
    let diff = if before.is_null() && after.is_null() {
        line_diff("", "", 3)
    } else {
        section_diff(&before, &after, &rec.sections)
    };
    let mut notes = Vec::new();
    if restored.is_none() {
        notes.push("The hub created this file, so Undo deletes it.".into());
    }
    let plan = Plan {
        plan_id: String::new(),
        file_label: "File to change".into(),
        title: format!("Undo: {}", rec.label),
        subtitle: "Restores the file as it was before the hub changed it.".into(),
        files: vec![rec.display.clone()],
        diff,
        command: None,
        backups: if current.is_some() {
            vec![
                backup_path(backups_dir, rec.tool, &rec.path, "<time>")
                    .display()
                    .to_string(),
            ]
        } else {
            Vec::new()
        },
        notes,
    };
    let action = Action::WriteFile {
        tool: rec.tool,
        path: rec.path.clone(),
        display: rec.display.clone(),
        expected: current,
        new_bytes: restored,
        sections: rec.sections.clone(),
        message: format!("Undid: {}.", rec.label.trim_end_matches('.')),
    };
    Ok((plan, action))
}

// ---------- applying ----------

fn read_opt(p: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(p) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Couldn't read {}: {e}.", p.display())),
    }
}

/// Length and hash of file contents, to tell whether a file is still what the hub wrote.
/// FNV-1a, so the value stays the same across builds: undo records are saved to disk (T-008).
pub fn fingerprint(b: Option<&[u8]>) -> Option<(usize, u64)> {
    b.map(|b| {
        let h = b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| {
            (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3)
        });
        (b.len(), h)
    })
}

/// Seconds since 1970, for undo records.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `<backups>/<tool>/<file name>.<stamp>.bak`
pub fn backup_path(backups_dir: &Path, tool: Tool, file: &Path, stamp: &str) -> PathBuf {
    let name = file
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
    backups_dir
        .join(tool.key())
        .join(format!("{name}.{stamp}.bak"))
}

/// UTC time as `2026-12-09T14-32-05Z` (sorts by time, valid in file names).
pub fn stamp(now: SystemTime) -> String {
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil-from-days (Howard Hinnant), days since 1970-01-01.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}-{:02}-{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Copies `file` into the backups folder, then keeps only the newest `KEEP_BACKUPS`.
pub fn make_backup(
    backups_dir: &Path,
    tool: Tool,
    file: &Path,
    bytes: &[u8],
) -> Result<PathBuf, String> {
    let base = stamp(SystemTime::now());
    let mut dest = backup_path(backups_dir, tool, file, &base);
    let mut n = 2;
    while dest.exists() {
        dest = backup_path(backups_dir, tool, file, &format!("{base}~{n:02}"));
        n += 1;
    }
    let dir = dest.parent().expect("backup path has a parent");
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Couldn't create the backups folder: {e}. Nothing was changed."))?;
    crate::store::io::write_synced(&dest, bytes)
        .map_err(|e| format!("Couldn't write the backup: {e}. Nothing was changed."))?;
    if std::fs::read(&dest).ok().as_deref() != Some(bytes) {
        return Err("The backup didn't read back correctly. Nothing was changed.".into());
    }
    prune_backups(dir, file);
    Ok(dest)
}

fn prune_backups(dir: &Path, file: &Path) {
    let name = file
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let prefix = format!("{name}.");
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .map(|f| f.to_string_lossy().to_string())
                        .is_some_and(|f| {
                            f.starts_with(&prefix)
                                && f.ends_with(".bak")
                                && f[prefix.len()..].starts_with(|c: char| c.is_ascii_digit())
                        })
                })
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    if found.len() > KEEP_BACKUPS {
        for old in &found[..found.len() - KEEP_BACKUPS] {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// `store::io::write_atomic` for another tool's config, so it never reads a half-written one.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::store::io::write_atomic(path, bytes).map_err(|e| format!("{e} The file wasn't changed."))
}

/// Applies a planned action. Returns the result and, for file writes, the undo record.
pub fn apply(
    action: &Action,
    backups_dir: &Path,
    roots: &Roots,
) -> Result<(Applied, Option<UndoRecord>), String> {
    match action {
        Action::WriteFile {
            tool,
            path,
            display,
            expected,
            new_bytes,
            sections,
            message,
        } => {
            let current = read_opt(path)?;
            if current != *expected {
                return Err(format!(
                    "{display} changed since the preview (another program wrote to it). Nothing was changed. Preview the change again."
                ));
            }
            let backup = match &current {
                Some(b) => Some(make_backup(backups_dir, *tool, path, b)?),
                None => None,
            };
            match new_bytes {
                Some(bytes) => {
                    write_atomic(path, bytes)?;
                    if read_opt(path)?.as_deref() != Some(bytes.as_slice()) {
                        let at = backup
                            .as_ref()
                            .map(|b| format!(" The backup is at {}.", roots.display(b)))
                            .unwrap_or_default();
                        return Err(format!(
                            "{display} was written, but another program changed it straight after. Check it in the tool.{at}"
                        ));
                    }
                }
                None => std::fs::remove_file(path)
                    .map_err(|e| format!("Couldn't delete {display}: {e}."))?,
            }
            let backups = backup.iter().map(|b| roots.display(b)).collect();
            let rec = UndoRecord {
                tool: *tool,
                path: path.clone(),
                display: display.clone(),
                backup,
                written: fingerprint(new_bytes.as_deref()),
                sections: sections.clone(),
                label: message.clone(),
                moved: None,
                created: now_secs(),
            };
            Ok((
                Applied {
                    change_id: String::new(),
                    message: message.clone(),
                    backups,
                    undoable: true,
                },
                Some(rec),
            ))
        }
        Action::Move {
            from,
            to,
            from_display,
            to_display,
            message,
        } => {
            super::moves::do_move(from, to, from_display, to_display)?;
            let rec = UndoRecord {
                tool: super::moves::tool_of(roots, to),
                path: to.clone(),
                display: to_display.clone(),
                backup: None,
                written: None,
                sections: Vec::new(),
                label: message.clone(),
                moved: Some((from.clone(), to.clone())),
                created: now_secs(),
            };
            Ok((
                Applied {
                    change_id: String::new(),
                    message: message.clone(),
                    backups: Vec::new(),
                    undoable: true,
                },
                Some(rec),
            ))
        }
        Action::RunCli {
            tool,
            program,
            args,
            backup_files,
            message,
        } => {
            let mut backups = Vec::new();
            for f in backup_files {
                if let Some(b) = read_opt(f)? {
                    backups.push(roots.display(&make_backup(backups_dir, *tool, f, &b)?));
                }
            }
            run_cli(program, args, &roots.home)?;
            Ok((
                Applied {
                    change_id: String::new(),
                    message: message.clone(),
                    backups,
                    undoable: false,
                },
                None,
            ))
        }
    }
}

/// Runs a tool's CLI without a window, stdin closed, with a timeout that kills its whole
/// process tree. Only the last line of its error output is shown (never the full output).
fn run_cli(program: &Path, args: &[String], cwd: &Path) -> Result<(), String> {
    // Counted as a use of the tool, so it is never updated in the middle of this (T-132).
    let _tool = crate::tools::gate::enter(program, &[])
        .map_err(|e| format!("Couldn't start {}: {e}.", program.display()))?;
    let mut cmd = Command::new(program);
    // Keeps agy's background updater, and the console window it flashes, from starting (T-123).
    crate::providers::process::add_tool_env(&mut cmd, program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Couldn't start {}: {e}.", program.display()))?;
    // Readers report through channels so a grandchild that keeps the pipes open can't
    // block us after the command itself has exited.
    let read = |r: Option<Box<dyn std::io::Read + Send>>| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut r) = r {
                let _ = r.read_to_string(&mut s);
            }
            let _ = tx.send(s);
        });
        rx
    };
    let out_t = read(
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
    );
    let err_t = read(
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
    );
    let deadline = Instant::now() + CLI_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() > deadline => {
                kill_tree(&mut child);
                return Err("The command took longer than 3 minutes and was stopped. Check the tool's own plugin list.".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(format!("Lost track of the command: {e}.")),
        }
    };
    if status.success() {
        return Ok(());
    }
    let grace = Duration::from_secs(5);
    let err = err_t.recv_timeout(grace).unwrap_or_default();
    let out = out_t.recv_timeout(grace).unwrap_or_default();
    let last_line = |t: &str| {
        t.lines()
            .map(str::trim)
            .rfind(|l| !l.is_empty())
            .map(str::to_string)
    };
    let last = last_line(&err)
        .or_else(|| last_line(&out))
        .unwrap_or_else(|| "no output".into());
    let last: String = mask_text(&last).chars().take(300).collect();
    Err(format!("The command failed: {last}"))
}

/// Masks URLs with secrets and token-like words in a line of tool output.
pub(super) fn mask_text(line: &str) -> String {
    line.split(' ')
        .map(|w| {
            if w.contains("://") {
                mask_url(w).0
            } else if crate::extensions::mask::looks_like_token(w) {
                MASK.to_string()
            } else {
                w.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Ends a process and everything it started, for one that no job holds.
pub(super) fn kill_pid_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .status();
    }
    #[cfg(not(windows))]
    let _ = pid;
}

fn kill_tree(child: &mut std::process::Child) {
    kill_pid_tree(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

/// The address of an online server as the tool has it stored, and whether it sends headers. Called by `signin`; it never goes to
/// the UI.
pub(super) fn online_url(roots: &Roots, tool: Tool, name: &str) -> Result<(String, bool), String> {
    let entry = stored_entry(roots, tool, name)?;
    let has_headers = ["headers", "http_headers"]
        .iter()
        .any(|k| entry[*k].as_object().is_some_and(|h| !h.is_empty()));
    entry_url(&entry)
        .1
        .map(|url| (url, has_headers))
        .ok_or_else(|| format!("{name} runs on this PC, so it has no sign-in."))
}

/// A server as `tool` has it stored, secrets included: for use in the core only.
pub(super) fn stored_entry(roots: &Roots, tool: Tool, name: &str) -> Result<Value, String> {
    let entry = if matches!(tool, Tool::Codex | Tool::Grok) {
        let text = read_opt(&toml_path(roots, tool))?.unwrap_or_default();
        toml::from_str::<toml::Table>(String::from_utf8_lossy(&text).trim_start_matches('\u{feff}'))
            .ok()
            .and_then(|t| serde_json::to_value(t.get("mcp_servers")?.get(name)?).ok())
            .ok_or_else(|| format!("{name} isn't in {}'s config any more.", tool.label()))?
    } else {
        raw_mcp_entry(roots, &format!("{}:mcp:{name}", tool.key()))?.2
    };
    Ok(entry)
}

/// The unmasked entry of an MCP server and whether it is on. Only for building a worker's
/// MCP config file (share.rs); the value never goes to the UI.
pub fn raw_mcp_entry(roots: &Roots, id: &str) -> Result<(Tool, String, Value, bool), String> {
    if let Ok((Tool::Grok, "mcp", name)) = parse_id(id)
        && !name.contains('/')
    {
        let text = read_opt(&roots.grok_config())?.unwrap_or_default();
        let table = toml::from_str::<toml::Table>(
            String::from_utf8_lossy(&text).trim_start_matches('\u{feff}'),
        )
        .map_err(|_| "Grok's config.toml isn't valid TOML.".to_string())?;
        let entry = table
            .get("mcp_servers")
            .and_then(|m| m.get(name))
            .and_then(|v| serde_json::to_value(v).ok())
            .ok_or_else(|| format!("{name} isn't in Grok's config any more."))?;
        let in_disabled = table
            .get("disabled_mcp_servers")
            .and_then(toml::Value::as_array)
            .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(name)));
        let on = entry
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true)
            && !in_disabled;
        return Ok((Tool::Grok, name.to_string(), entry, on));
    }
    let (loc, doc) = locate_mcp(roots, id)?;
    let entry = doc.value[loc.map_key][&loc.name].clone();
    let on = loc.map_key == "mcpServers"
        && !entry
            .get("disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    Ok((loc.tool, loc.name, entry, on))
}
