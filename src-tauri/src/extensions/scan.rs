//! Scanners: one per tool, each turning that tool's own files into `Extension` rows.
//! Called by `list_extensions` and by the writer to check what exists. Read-only; a file
//! that can't be read becomes a warning, never a crash. Secret values stay in Rust: rows
//! only carry names, counts and masked command or host names.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::mask::{looks_like_token, mask_url};
use super::model::{Extension, Inventory, Kind, Tool, ToolStatus};
use super::roots::{PARKED_KEY, Roots};

/// Hub sharing settings: extension id -> worker tools it is passed to.
pub type Shares = BTreeMap<String, Vec<Tool>>;

/// Note added to an enabled Claude Code MCP server when Grok loads `~/.claude.json` itself.
pub const GROK_FROM_CLAUDE: &str = "Grok gets it from Claude Code";

/// Scans every tool and applies the hub's sharing settings.
pub fn scan(roots: &Roots, shares: &Shares) -> Inventory {
    let mut warnings = Vec::new();
    let mut exts = Vec::new();
    let claude_installed = roots.claude_dir().is_dir() || roots.claude_json().is_file();
    let agy_installed = roots.gemini_config().is_dir();
    let codex_installed = roots.codex_dir().is_dir();
    let grok_installed = roots.grok_exe().is_file();

    if claude_installed {
        scan_claude(roots, &mut exts, &mut warnings);
    }
    if agy_installed {
        scan_antigravity(roots, &mut exts, &mut warnings);
    }
    if codex_installed {
        scan_codex(roots, &mut exts, &mut warnings);
    }
    let (grok_loads_claude, grok_mcps) = if grok_installed {
        scan_grok(roots, &mut exts, &mut warnings)
    } else {
        (false, HashSet::new())
    };

    if grok_installed && grok_loads_claude {
        for e in &mut exts {
            if e.tool == Tool::ClaudeCode
                && e.kind == Kind::Mcp
                && e.parent.is_none()
                && e.enabled
                && !e.read_only
                && !grok_mcps.contains(&e.name.to_lowercase())
            {
                e.provides.push(GROK_FROM_CLAUDE.into());
            }
        }
    }

    // Ids must be unique for the UI; suffix any repeat.
    let mut seen = HashSet::new();
    for e in &mut exts {
        let mut id = e.id.clone();
        let mut n = 2;
        while !seen.insert(id.clone()) {
            id = format!("{}#{n}", e.id);
            n += 1;
        }
        e.id = id;
        if e.shareable {
            let mut with: Vec<Tool> = shares
                .get(&e.id)
                .map(|t| {
                    t.iter()
                        .copied()
                        .filter(|t| {
                            *t != e.tool
                                && !(e.tool == Tool::ClaudeCode
                                    && *t == Tool::Grok
                                    && grok_installed
                                    && grok_loads_claude)
                        })
                        .collect()
                })
                .unwrap_or_default();
            with.sort();
            with.dedup();
            e.shared_with = with;
        }
    }
    exts.sort_by(|a, b| {
        (a.tool, a.parent.is_some(), a.name.to_lowercase()).cmp(&(
            b.tool,
            b.parent.is_some(),
            b.name.to_lowercase(),
        ))
    });

    let connectors = exts.iter().any(|e| e.tool == Tool::ClaudeAi);
    Inventory {
        extensions: exts,
        tools: vec![
            status(Tool::ClaudeCode, claude_installed),
            status(Tool::Antigravity, agy_installed),
            status(Tool::Codex, codex_installed),
            status(Tool::Grok, grok_installed),
            ToolStatus {
                tool: Tool::ClaudeAi,
                installed: connectors,
                note: Some("Read-only; managed on claude.ai".into()),
            },
        ],
        warnings,
    }
}

fn status(tool: Tool, installed: bool) -> ToolStatus {
    ToolStatus {
        tool,
        installed,
        note: (!installed).then(|| "Not installed".to_string()),
    }
}

/// Reads a JSON file; missing is `None`, unreadable is a warning.
fn read_json(path: &Path, roots: &Roots, warnings: &mut Vec<String>) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    match serde_json::from_slice(body) {
        Ok(v) => Some(v),
        Err(e) => {
            warnings.push(format!(
                "Couldn't read {}: not valid JSON ({e}).",
                roots.display(path)
            ));
            None
        }
    }
}

/// Short lines describing an MCP server without revealing values.
pub fn mcp_provides(entry: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(cmd) = entry.get("command").and_then(Value::as_str) {
        let base = Path::new(cmd)
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        let base = if looks_like_token(&base) {
            "•••••".to_string()
        } else {
            base
        };
        out.push(format!("Command: {base}"));
        let args = entry
            .get("args")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        if args > 0 {
            out.push(format!(
                "{args} argument{}",
                if args == 1 { "" } else { "s" }
            ));
        }
    } else if let Some(url) = ["url", "serverUrl", "httpUrl"]
        .iter()
        .find_map(|k| entry.get(*k).and_then(Value::as_str))
    {
        let masked = mask_url(url).0;
        let host = masked
            .split("://")
            .nth(1)
            .unwrap_or(&masked)
            .split('/')
            .next()
            .unwrap_or("");
        out.push(format!("URL: {host}"));
    }
    for (key, label) in [("env", "environment variable"), ("headers", "header")] {
        let n = entry
            .get(key)
            .and_then(Value::as_object)
            .map(|m| m.len())
            .unwrap_or(0);
        if n > 0 {
            out.push(format!("{n} {label}{}", if n == 1 { "" } else { "s" }));
        }
    }
    out
}

/// An MCP server row the owner can manage.
fn mcp_row(tool: Tool, name: &str, entry: &Value, defined_in: String, enabled: bool) -> Extension {
    let mut e = Extension::new(
        format!("{}:mcp:{name}", tool.key()),
        name.into(),
        Kind::Mcp,
        tool,
        defined_in,
    );
    e.provides = mcp_provides(entry);
    e.description = entry.get("description").and_then(Value::as_str).map(clip);
    e.enabled = enabled;
    e.read_only = false;
    e.can_toggle = true;
    e.can_edit = true;
    e.can_remove = true;
    e.shareable = true;
    e
}

fn scan_claude(roots: &Roots, exts: &mut Vec<Extension>, warnings: &mut Vec<String>) {
    let cj_path = roots.claude_json();
    let cj_display = roots.display(&cj_path);
    if let Some(cj) = read_json(&cj_path, roots, warnings) {
        for (key, enabled) in [("mcpServers", true), (PARKED_KEY, false)] {
            if let Some(map) = cj.get(key).and_then(Value::as_object) {
                for (name, entry) in map {
                    let mut e = mcp_row(Tool::ClaudeCode, name, entry, cj_display.clone(), enabled);
                    e.reveal = Some(cj_path.clone());
                    e.can_reveal = true;
                    exts.push(e);
                }
            }
        }
        if let Some(projects) = cj.get("projects").and_then(Value::as_object) {
            for (proj, cfg) in projects {
                if let Some(map) = cfg.get("mcpServers").and_then(Value::as_object) {
                    for (name, entry) in map {
                        let mut e = Extension::new(
                            format!("claudeCode:mcp@{proj}:{name}"),
                            name.clone(),
                            Kind::Mcp,
                            Tool::ClaudeCode,
                            format!("{cj_display} (project {proj})"),
                        );
                        e.provides = mcp_provides(entry);
                        e.read_only_reason = Some(format!(
                            "Project scope: only Claude Code sessions in {proj} use it. Change it from that project."
                        ));
                        exts.push(e);
                    }
                }
            }
        }
        if let Some(list) = cj.get("claudeAiMcpEverConnected").and_then(Value::as_array) {
            for name in list.iter().filter_map(Value::as_str) {
                let short = name.strip_prefix("claude.ai ").unwrap_or(name);
                let mut e = Extension::new(
                    format!("claudeAi:connector:{short}"),
                    short.into(),
                    Kind::Connector,
                    Tool::ClaudeAi,
                    "claude.ai account".into(),
                );
                e.description = Some(format!(
                    "claude.ai connector, available to Claude Code as \"{name}\"."
                ));
                e.provides = vec!["Connected to Claude Code at least once".into()];
                e.read_only_reason = Some(
                    "Managed on claude.ai. Connect, disconnect or change it in claude.ai settings."
                        .into(),
                );
                exts.push(e);
            }
        }
    }

    // Plugins: installed list plus on/off from settings.json.
    let settings = read_json(&roots.claude_settings(), roots, warnings);
    let enabled_map = settings
        .as_ref()
        .and_then(|s| s.get("enabledPlugins"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let ip_path = roots.claude_installed_plugins();
    if let Some(ip) = read_json(&ip_path, roots, warnings)
        && let Some(plugins) = ip.get("plugins").and_then(Value::as_object)
    {
        {
            for (key, installs) in plugins {
                let first = installs
                    .as_array()
                    .and_then(|a| a.first())
                    .cloned()
                    .unwrap_or(Value::Null);
                let install_path = first
                    .get("installPath")
                    .and_then(Value::as_str)
                    .map(PathBuf::from);
                let enabled = enabled_map
                    .get(key)
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let (name, marketplace) = key.split_once('@').unwrap_or((key.as_str(), ""));
                let mut e = Extension::new(
                    format!("claudeCode:plugin:{key}"),
                    name.into(),
                    Kind::Plugin,
                    Tool::ClaudeCode,
                    roots.display(&roots.claude_settings()),
                );
                e.enabled = enabled;
                e.read_only = false;
                e.can_toggle = true;
                e.can_remove = true;
                if let Some(v) = first.get("version").and_then(Value::as_str) {
                    e.provides.push(format!("Version {v}"));
                }
                if !marketplace.is_empty() {
                    e.provides.push(format!("From marketplace {marketplace}"));
                }
                if let Some(dir) = &install_path {
                    let manifest = read_json(
                        &dir.join(".claude-plugin").join("plugin.json"),
                        roots,
                        warnings,
                    )
                    .or_else(|| read_json(&dir.join("plugin.json"), roots, warnings));
                    e.description = manifest
                        .as_ref()
                        .and_then(|m| m.get("description"))
                        .and_then(Value::as_str)
                        .map(clip);
                    plugin_contents(
                        roots,
                        dir,
                        Tool::ClaudeCode,
                        name,
                        enabled,
                        &mut e,
                        exts,
                        warnings,
                    );
                    e.reveal = Some(dir.clone());
                    e.can_reveal = dir.exists();
                }
                exts.push(e);
            }
        }
    }

    // Skills and agents in ~/.claude, plus turned-off ones in ~/.claude/.hub-disabled (T-008).
    for (base, enabled) in [(roots.claude_dir(), true), (roots.claude_disabled(), false)] {
        for (dir, name, desc, path) in skill_dirs(&base.join("skills")) {
            if name == "synced" && enabled {
                continue;
            }
            let mut e = Extension::new(
                format!("claudeCode:skill:{name}"),
                name,
                Kind::Skill,
                Tool::ClaudeCode,
                roots.display(&path),
            );
            e.description = desc;
            toggleable(&mut e, enabled, dir);
            exts.push(e);
        }
    }
    let synced = roots.claude_dir().join("skills").join("synced");
    for bucket in subdirs(&synced) {
        for (dir, name, desc, path) in skill_dirs(&bucket) {
            let mut e = Extension::new(
                format!("claudeAi:skill:{name}"),
                name,
                Kind::Skill,
                Tool::ClaudeAi,
                roots.display(&path),
            );
            e.description = desc;
            e.read_only_reason =
                Some("Synced from claude.ai. Manage it in claude.ai settings.".into());
            e.reveal = Some(dir);
            e.can_reveal = true;
            exts.push(e);
        }
    }
    for (base, enabled) in [(roots.claude_dir(), true), (roots.claude_disabled(), false)] {
        for (path, name, desc, model) in agent_files(&base.join("agents")) {
            let mut e = Extension::new(
                format!("claudeCode:agent:{name}"),
                name,
                Kind::Agent,
                Tool::ClaudeCode,
                roots.display(&path),
            );
            e.description = desc;
            if let Some(m) = model {
                e.provides.push(format!("Model: {m}"));
            }
            toggleable(&mut e, enabled, path);
            exts.push(e);
        }
    }
}

/// Skills and agents can be turned off by moving them to `.hub-disabled` (T-008, moves.rs).
fn toggleable(e: &mut Extension, enabled: bool, reveal: PathBuf) {
    e.enabled = enabled;
    e.read_only = false;
    e.read_only_reason = None;
    e.can_toggle = true;
    e.reveal = Some(reveal);
    e.can_reveal = true;
}

fn scan_antigravity(roots: &Roots, exts: &mut Vec<Extension>, warnings: &mut Vec<String>) {
    let mcp_path = roots.agy_mcp();
    if let Some(cfg) = read_json(&mcp_path, roots, warnings)
        && let Some(map) = cfg.get("mcpServers").and_then(Value::as_object)
    {
        {
            for (name, entry) in map {
                let disabled = entry
                    .get("disabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let mut e = mcp_row(
                    Tool::Antigravity,
                    name,
                    entry,
                    roots.display(&mcp_path),
                    !disabled,
                );
                e.reveal = Some(mcp_path.clone());
                e.can_reveal = true;
                exts.push(e);
            }
        }
    }
    let config = read_json(&roots.agy_config(), roots, warnings);
    for dir in subdirs(&roots.gemini_config().join("plugins")) {
        let Some(manifest) = read_json(&dir.join("plugin.json"), roots, warnings) else {
            continue;
        };
        let folder = dir
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        let name = manifest
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&folder)
            .to_string();
        let enabled = config
            .as_ref()
            .and_then(|c| c.get("plugins"))
            .and_then(|p| p.get(&name))
            .and_then(|p| p.get("enabled"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mut e = Extension::new(
            format!("antigravity:plugin:{name}"),
            name.clone(),
            Kind::Plugin,
            Tool::Antigravity,
            roots.display(&dir),
        );
        e.description = manifest
            .get("description")
            .and_then(Value::as_str)
            .map(clip);
        e.enabled = enabled;
        e.read_only = false;
        e.can_toggle = true;
        e.can_remove = true;
        if let Some(v) = manifest.get("version").and_then(Value::as_str) {
            e.provides.push(format!("Version {v}"));
        }
        plugin_contents(
            roots,
            &dir,
            Tool::Antigravity,
            &name,
            enabled,
            &mut e,
            exts,
            warnings,
        );
        e.reveal = Some(dir.clone());
        e.can_reveal = true;
        exts.push(e);
    }
    for (base, enabled) in [(roots.gemini_config(), true), (roots.agy_disabled(), false)] {
        for (dir, name, desc, path) in skill_dirs(&base.join("skills")) {
            let mut e = Extension::new(
                format!("antigravity:skill:{name}"),
                name,
                Kind::Skill,
                Tool::Antigravity,
                roots.display(&path),
            );
            e.description = desc;
            toggleable(&mut e, enabled, dir);
            exts.push(e);
        }
    }
}

/// Codex: servers can be added, removed and turned off (T-211), not edited.
fn scan_codex(roots: &Roots, exts: &mut Vec<Extension>, warnings: &mut Vec<String>) {
    let path = roots.codex_config();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let table: toml::Table = match toml::from_str(&text) {
        Ok(t) => t,
        Err(_) => {
            warnings.push(format!(
                "Couldn't read {}: not valid TOML.",
                roots.display(&path)
            ));
            return;
        }
    };
    scan_codex_plugins(&table, &roots.display(&path), exts);
    if let Some(servers) = table.get("mcp_servers").and_then(|v| v.as_table()) {
        for (name, entry) in servers {
            let json = serde_json::to_value(entry).unwrap_or(Value::Null);
            let mut e = Extension::new(
                format!("codex:mcp:{name}"),
                name.clone(),
                Kind::Mcp,
                Tool::Codex,
                roots.display(&path),
            );
            e.provides = mcp_provides(&json);
            e.enabled = json.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            e.read_only = false;
            e.can_toggle = true;
            e.can_remove = true;
            e.reveal = Some(path.clone());
            e.can_reveal = true;
            exts.push(e);
        }
    }
}

/// Codex's plugins, as its config lists them (T-212). Those that came with the app can be turned
/// off, not removed: Codex would put them back.
fn scan_codex_plugins(table: &toml::Table, shown: &str, exts: &mut Vec<Extension>) {
    for (key, v) in table
        .get("plugins")
        .and_then(|v| v.as_table())
        .into_iter()
        .flatten()
    {
        let (name, market) = key.split_once('@').unwrap_or((key, ""));
        let mut e = Extension::new(
            format!("codex:plugin:{key}"),
            name.to_string(),
            Kind::Plugin,
            Tool::Codex,
            shown.to_string(),
        );
        e.enabled = v.get("enabled").and_then(|b| b.as_bool()).unwrap_or(true);
        e.read_only = false;
        e.can_toggle = true;
        e.can_remove = !matches!(market, "openai-bundled" | "openai-primary-runtime");
        if !e.can_remove {
            e.description = Some("Comes with the Codex app.".into());
        }
        exts.push(e);
    }
}

/// True when Grok reads `~/.claude.json` for MCP servers (the default unless `[compat.claude] mcps = false`).
/// Called by `scan`, `discover` and `writer::plan_add`.
pub fn grok_loads_claude_mcps(roots: &Roots) -> bool {
    let Ok(text) = std::fs::read_to_string(roots.grok_config()) else {
        return true;
    };
    let Ok(table) = toml::from_str::<toml::Table>(text.trim_start_matches('\u{feff}')) else {
        return true;
    };
    grok_compat_flag(&table, "claude", "mcps")
}

/// Reads `[compat.<vendor>].<key>` from Grok's `config.toml`; Grok defaults every cell to `true`.
fn grok_compat_flag(table: &toml::Table, vendor: &str, key: &str) -> bool {
    table
        .get("compat")
        .and_then(toml::Value::as_table)
        .and_then(|c| c.get(vendor))
        .and_then(toml::Value::as_table)
        .and_then(|v| v.get(key))
        .and_then(toml::Value::as_bool)
        .unwrap_or(true)
}

/// Grok Build: MCP servers in `~/.grok/config.toml` can be added, removed, turned off and shared;
/// skills and plugins are listed read-only, leaving out Claude Code's own folders (T-230).
/// Returns `(loads_claude_mcps, lowercase_mcp_names)`.
fn scan_grok(
    roots: &Roots,
    exts: &mut Vec<Extension>,
    warnings: &mut Vec<String>,
) -> (bool, HashSet<String>) {
    let path = roots.grok_config();
    let table: Option<toml::Table> = match std::fs::read_to_string(&path) {
        Ok(text) => match toml::from_str(text.trim_start_matches('\u{feff}')) {
            Ok(t) => Some(t),
            Err(_) => {
                warnings.push(format!(
                    "Couldn't read {}: not valid TOML.",
                    roots.display(&path)
                ));
                None
            }
        },
        Err(_) => None,
    };

    let loads_claude = table
        .as_ref()
        .is_none_or(|t| grok_compat_flag(t, "claude", "mcps"));
    let loads_cursor_skills = table
        .as_ref()
        .is_none_or(|t| grok_compat_flag(t, "cursor", "skills"));

    let mut grok_mcps = HashSet::new();
    if let Some(table) = &table {
        let disabled_mcps: HashSet<&str> = table
            .get("disabled_mcp_servers")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
            .collect();
        if let Some(servers) = table.get("mcp_servers").and_then(toml::Value::as_table) {
            for (name, entry) in servers {
                let json = serde_json::to_value(entry).unwrap_or(Value::Null);
                grok_mcps.insert(name.to_lowercase());
                let mut e = Extension::new(
                    format!("grok:mcp:{name}"),
                    name.clone(),
                    Kind::Mcp,
                    Tool::Grok,
                    roots.display(&path),
                );
                e.provides = mcp_provides(&json);
                e.description = json.get("description").and_then(Value::as_str).map(clip);
                e.enabled = json.get("enabled").and_then(Value::as_bool).unwrap_or(true)
                    && !disabled_mcps.contains(name.as_str());
                e.read_only = false;
                e.can_toggle = true;
                e.can_remove = true;
                e.shareable = true;
                e.reveal = Some(path.clone());
                e.can_reveal = true;
                exts.push(e);
            }
        }
    }

    scan_grok_skills(roots, table.as_ref(), loads_cursor_skills, exts);
    scan_grok_plugins(roots, table.as_ref(), exts, warnings);
    (loads_claude, grok_mcps)
}

/// Scans Grok's user-level skill and command folders per its manual (`08-skills.md`), skipping
/// `~/.claude/` (already listed under Claude Code) and respecting `[skills]` paths/ignore/disabled.
fn scan_grok_skills(
    roots: &Roots,
    table: Option<&toml::Table>,
    loads_cursor_skills: bool,
    exts: &mut Vec<Extension>,
) {
    let skills_cfg = table
        .and_then(|t| t.get("skills"))
        .and_then(toml::Value::as_table);
    let str_list = |key: &str| -> Vec<String> {
        skills_cfg
            .and_then(|s| s.get(key))
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
            .map(str::to_string)
            .collect()
    };
    let ignore: Vec<PathBuf> = str_list("ignore")
        .into_iter()
        .map(|p| expand_home(&roots.home, &p))
        .collect();
    let disabled: HashSet<String> = str_list("disabled")
        .into_iter()
        .map(|n| norm_skill_name(&n))
        .collect();
    let extra_paths: Vec<PathBuf> = str_list("paths")
        .into_iter()
        .map(|p| expand_home(&roots.home, &p))
        .collect();

    let claude_dir = roots.claude_dir();
    let is_skipped =
        |p: &Path| p.starts_with(&claude_dir) || ignore.iter().any(|ig| p.starts_with(ig));

    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |name: String, desc: Option<String>, md: PathBuf, reveal: PathBuf| {
        if is_skipped(&reveal) || is_skipped(&md) {
            return;
        }
        let norm = norm_skill_name(&name);
        if !seen.insert(norm.clone()) {
            return;
        }
        let mut e = Extension::new(
            format!("grok:skill:{name}"),
            name,
            Kind::Skill,
            Tool::Grok,
            roots.display(&md),
        );
        e.description = desc;
        e.enabled = !disabled.contains(&norm);
        e.read_only_reason = Some(
            "Read-only here. Manage Grok skills in Grok with /skills or Show in folder.".into(),
        );
        e.reveal = Some(reveal);
        e.can_reveal = true;
        exts.push(e);
    };

    // Priority order from Grok's manual: ~/.grok, ~/.agents, ~/.cursor (leaving out ~/.claude),
    // then [skills].paths, then ~/.grok/bundled/skills. Within each dir, skills/ beats commands/.
    let mut homes: Vec<(PathBuf, bool)> = vec![
        (roots.grok_dir(), false),
        (roots.home.join(".agents"), false),
    ];
    if loads_cursor_skills {
        homes.push((roots.home.join(".cursor"), true));
    }
    for (base, is_cursor) in homes {
        for (dir, name, desc, md) in nested_skill_dirs(&base.join("skills"), 0) {
            if is_cursor && is_cursor_default_skill(&name) {
                continue;
            }
            push(name, desc, md, dir);
        }
        for (md, name, desc) in command_files(&base.join("commands")) {
            if is_cursor && is_cursor_default_skill(&name) {
                continue;
            }
            push(name, desc, md.clone(), md);
        }
    }
    for p in extra_paths {
        if p.is_file() && p.file_name().is_some_and(|f| f == "SKILL.md") {
            if let Some(parent) = p.parent() {
                let fm = frontmatter(&p);
                let folder = parent
                    .file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_default();
                let name = fm.get("name").cloned().unwrap_or(folder);
                if !name.is_empty() {
                    push(
                        name,
                        fm.get("description").map(|s| clip(s)),
                        p.clone(),
                        parent.to_path_buf(),
                    );
                }
            }
        } else if p.is_dir() {
            for (dir, name, desc, md) in nested_skill_dirs(&p, 0) {
                push(name, desc, md, dir);
            }
        }
    }
    for (dir, name, desc, md) in nested_skill_dirs(&roots.grok_dir().join("bundled/skills"), 0) {
        push(name, desc, md, dir);
    }
}

/// Scans Grok's own user plugins in `~/.grok/plugins/` as read-only rows (skipping `~/.claude/plugins/`).
fn scan_grok_plugins(
    roots: &Roots,
    table: Option<&toml::Table>,
    exts: &mut Vec<Extension>,
    warnings: &mut Vec<String>,
) {
    let plugins_cfg = table
        .and_then(|t| t.get("plugins"))
        .and_then(toml::Value::as_table);
    let names = |key: &str| -> HashSet<String> {
        plugins_cfg
            .and_then(|p| p.get(key))
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
            .map(|s| s.rsplit('/').next().unwrap_or(s).to_string())
            .collect()
    };
    let enabled_set = names("enabled");
    let disabled_set = names("disabled");
    for dir in subdirs(&roots.grok_dir().join("plugins")) {
        let manifest = read_json(&dir.join(".grok-plugin/plugin.json"), roots, warnings)
            .or_else(|| read_json(&dir.join(".claude-plugin/plugin.json"), roots, warnings))
            .or_else(|| read_json(&dir.join("plugin.json"), roots, warnings));
        let folder = dir
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        let name = manifest
            .as_ref()
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(&folder)
            .to_string();
        let enabled = enabled_set.contains(&name) && !disabled_set.contains(&name);
        let mut e = Extension::new(
            format!("grok:plugin:{name}"),
            name,
            Kind::Plugin,
            Tool::Grok,
            roots.display(&dir),
        );
        e.description = manifest
            .as_ref()
            .and_then(|m| m.get("description"))
            .and_then(Value::as_str)
            .map(clip);
        e.enabled = enabled;
        e.read_only_reason =
            Some("Central doesn't manage Grok plugins. Manage them in Grok with /plugins.".into());
        e.reveal = Some(dir);
        e.can_reveal = true;
        exts.push(e);
    }
}

fn expand_home(home: &Path, raw: &str) -> PathBuf {
    if raw == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

fn norm_skill_name(name: &str) -> String {
    name.trim().to_lowercase().replace([' ', '_'], "-")
}

fn is_cursor_default_skill(name: &str) -> bool {
    matches!(
        norm_skill_name(name).as_str(),
        "shell" | "canvas" | "statusline"
    )
}

/// Recursively finds skill folders containing `SKILL.md`, up to 6 levels deep (for Grok's nested skills).
fn nested_skill_dirs(dir: &Path, depth: usize) -> Vec<(PathBuf, String, Option<String>, PathBuf)> {
    if depth > 6 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for d in subdirs(dir) {
        if d.file_name()
            .and_then(|f| f.to_str())
            .is_some_and(|n| matches!(n, ".hub-disabled" | ".git"))
        {
            continue;
        }
        let md = d.join("SKILL.md");
        if md.is_file() {
            let fm = frontmatter(&md);
            if let Some(folder) = d.file_name().map(|f| f.to_string_lossy().to_string()) {
                let name = fm.get("name").cloned().unwrap_or(folder);
                out.push((d.clone(), name, fm.get("description").map(|s| clip(s)), md));
            }
        }
        out.extend(nested_skill_dirs(&d, depth + 1));
    }
    out
}

/// Direct `*.md` slash-command files inside a `commands/` folder: (path, name, description).
fn command_files(dir: &Path) -> Vec<(PathBuf, String, Option<String>)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "md"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let fm = frontmatter(&p);
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let name = fm.get("name").cloned().unwrap_or(stem);
            (p, name, fm.get("description").map(|s| clip(s)))
        })
        .collect()
}

/// Adds a plugin's skills, agents and MCP servers as child rows and counts them on the plugin.
#[allow(clippy::too_many_arguments)]
fn plugin_contents(
    roots: &Roots,
    dir: &Path,
    tool: Tool,
    plugin: &str,
    enabled: bool,
    parent: &mut Extension,
    exts: &mut Vec<Extension>,
    warnings: &mut Vec<String>,
) {
    let reason = format!("Part of the {plugin} plugin. Turn the plugin on or off to change it.");
    let mut child =
        |kind: Kind, name: String, desc: Option<String>, path: PathBuf, reveal: PathBuf| {
            let kind_key = match kind {
                Kind::Skill => "skill",
                Kind::Agent => "agent",
                _ => "mcp",
            };
            let mut e = Extension::new(
                format!("{}:{kind_key}:{plugin}/{name}", tool.key()),
                name,
                kind,
                tool,
                roots.display(&path),
            );
            e.description = desc;
            e.parent = Some(plugin.to_string());
            e.enabled = enabled;
            e.read_only_reason = Some(reason.clone());
            e.reveal = Some(reveal);
            e.can_reveal = true;
            exts.push(e);
        };
    let skills = skill_dirs(&dir.join("skills"));
    let agents = agent_files(&dir.join("agents"));
    let mut mcp_names = Vec::new();
    for file in ["mcp_config.json", ".mcp.json"] {
        let p = dir.join(file);
        if let Some(v) = read_json(&p, roots, warnings) {
            let map = v
                .get("mcpServers")
                .and_then(Value::as_object)
                .or_else(|| v.as_object());
            if let Some(map) = map {
                for (name, entry) in map {
                    if entry.is_object() && !mcp_names.contains(name) {
                        mcp_names.push(name.clone());
                        child(Kind::Mcp, name.clone(), None, p.clone(), p.clone());
                    }
                }
            }
            break;
        }
    }
    for (label, n) in [("skill", skills.len()), ("agent", agents.len())] {
        if n > 0 {
            parent
                .provides
                .push(format!("{n} {label}{}", if n == 1 { "" } else { "s" }));
        }
    }
    for m in &mcp_names {
        parent.provides.push(format!("MCP server: {m}"));
    }
    for (sdir, name, desc, path) in skills {
        child(Kind::Skill, name, desc, path, sdir);
    }
    for (path, name, desc, _) in agents {
        child(Kind::Agent, name, desc, path.clone(), path);
    }
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// Skill folders (those holding a SKILL.md): (folder, name, description, SKILL.md path).
fn skill_dirs(dir: &Path) -> Vec<(PathBuf, String, Option<String>, PathBuf)> {
    subdirs(dir)
        .into_iter()
        .filter_map(|d| {
            let md = d.join("SKILL.md");
            if !md.is_file() {
                return None;
            }
            let fm = frontmatter(&md);
            let folder = d.file_name()?.to_string_lossy().to_string();
            let name = fm.get("name").cloned().unwrap_or(folder);
            Some((d, name, fm.get("description").map(|s| clip(s)), md))
        })
        .collect()
}

/// Agent markdown files: (path, name, description, model).
fn agent_files(dir: &Path) -> Vec<(PathBuf, String, Option<String>, Option<String>)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "md"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let fm = frontmatter(&p);
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let name = fm.get("name").cloned().unwrap_or(stem);
            (
                p,
                name,
                fm.get("description").map(|s| clip(s)),
                fm.get("model").cloned(),
            )
        })
        .collect()
}

/// Top-level `key: value` pairs of a markdown file's YAML frontmatter. Handles quoted values
/// and folded (`>`/`|`) blocks; enough for name, description and model.
pub fn frontmatter(path: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        return out;
    };
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return out;
    }
    let mut current: Option<(String, String)> = None;
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        let indented = line.starts_with(' ') || line.starts_with('\t');
        if indented {
            if let Some((_, v)) = current.as_mut() {
                if !v.is_empty() {
                    v.push(' ');
                }
                v.push_str(line.trim());
            }
            continue;
        }
        if let Some((k, v)) = current.take() {
            out.insert(k, v);
        }
        if let Some((k, v)) = line.split_once(':') {
            let v = v.trim();
            let v = if v == ">" || v == "|" || v == ">-" || v == "|-" {
                ""
            } else {
                v
            };
            current = Some((k.trim().to_string(), unquote(v)));
        }
    }
    if let Some((k, v)) = current {
        out.insert(k, v);
    }
    out
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    if v.len() >= 2
        && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\'')))
    {
        v[1..v.len() - 1].replace("\\\"", "\"")
    } else {
        v.to_string()
    }
}

/// One-line description, at most 300 characters.
fn clip(s: &str) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 300 {
        format!("{}…", one.chars().take(299).collect::<String>())
    } else {
        one
    }
}
