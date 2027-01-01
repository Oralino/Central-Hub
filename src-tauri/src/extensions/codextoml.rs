//! Edits MCP servers and plugins in Codex's and Grok's `config.toml` (T-211, T-230). Keeps every
//! untouched byte of the owner's file, comments and layout included, and re-parses the result to
//! prove nothing else changed. Called by `writer`.

use serde_json::{Map, Value};

use super::mask::{MASK, mask_args, mask_url};
use super::model::Tool;

/// The file with `entry` added as `[mcp_servers.<name>]`. `entry` is what `writer::build_entry`
/// made; `name` is already checked to be a bare TOML key.
pub fn append_server(
    tool: Tool,
    original: &str,
    name: &str,
    entry: &Value,
) -> Result<String, String> {
    let before = parse(tool, original)?;
    if before
        .get("mcp_servers")
        .and_then(|m| m.get(name))
        .is_some()
    {
        return Err(format!(
            "{} already has a server called {name}. Pick another name.",
            tool.label()
        ));
    }
    let newline = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = original.to_string();
    if !out.trim_start_matches('\u{feff}').is_empty() {
        if !out.ends_with('\n') {
            out.push_str(newline);
        }
        out.push_str(newline);
    }
    out.push_str(&render(tool, name, entry).replace('\n', newline));

    let mut expected = before;
    let servers = expected
        .entry("mcp_servers")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    let added = toml::Value::try_from(toml_entry(tool, entry)).map_err(|e| e.to_string())?;
    match servers.as_table_mut() {
        Some(t) => t.insert(name.to_string(), added),
        None => return Err(cant_change(tool)),
    };
    // `mcp_servers = { ... }` on one line can't be added to from outside: then this parse fails.
    match parse(tool, &out) {
        Ok(after) if after == expected => Ok(out),
        _ => Err(cant_change(tool)),
    }
}

fn cant_change(tool: Tool) -> String {
    let label = tool.label();
    format!(
        "{label}'s config.toml lists its servers in a way Central can't change safely. Nothing was changed. Make this change in {label} itself."
    )
}

fn parse(tool: Tool, text: &str) -> Result<toml::Table, String> {
    toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| {
        format!(
            "{}'s config.toml isn't valid TOML, so Central left it alone. Fix it, then try again.",
            tool.label()
        )
    })
}

/// The file with `[<table>.<name>]`, a server or a plugin, turned on or off through the tool's own
/// `enabled` key. Only that one line changes; as in `append_server`, a parse proves it. Called by
/// `writer::plan_set_enabled`.
pub fn set_enabled(
    tool: Tool,
    original: &str,
    table: &str,
    name: &str,
    enabled: bool,
) -> Result<String, String> {
    let mut expected = parse(tool, original)?;
    let in_disabled_list = tool == Tool::Grok
        && table == "mcp_servers"
        && expected
            .get("disabled_mcp_servers")
            .and_then(toml::Value::as_array)
            .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(name)));
    let server = expected
        .get_mut(table)
        .and_then(|m| m.get_mut(name))
        .and_then(toml::Value::as_table_mut)
        .ok_or_else(|| {
            format!(
                "{name} isn't in {}'s config any more. Rescan.",
                tool.label()
            )
        })?;
    let now = server
        .get("enabled")
        .and_then(toml::Value::as_bool)
        .unwrap_or(true)
        && !in_disabled_list;
    if now == enabled {
        let state = if enabled { "on" } else { "off" };
        return Err(format!("{name} is already {state}."));
    }
    if enabled && in_disabled_list {
        return Err(format!(
            "{name} is listed under disabled_mcp_servers in Grok's config.toml. Turn it on in Grok with /mcps."
        ));
    }
    server.insert("enabled".into(), toml::Value::Boolean(enabled));

    let mut lines: Vec<String> = original.split_inclusive('\n').map(str::to_string).collect();
    let head = header(&lines, table, name).ok_or_else(|| cant_change(tool))?;
    let newline = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let line = format!("enabled = {enabled}{newline}");
    let old = lines[head + 1..]
        .iter()
        .take_while(|l| !l.trim_start().starts_with('['))
        .position(|l| {
            l.trim_start()
                .strip_prefix("enabled")
                .is_some_and(|rest| rest.trim_start().starts_with('='))
        });
    match old {
        Some(i) => lines[head + 1 + i] = line,
        None => {
            if !lines[head].ends_with('\n') {
                lines[head].push_str(newline);
            }
            lines.insert(head + 1, line);
        }
    }
    let out = lines.concat();
    match parse(tool, &out) {
        Ok(after) if after == expected => Ok(out),
        _ => Err(cant_change(tool)),
    }
}

/// Removes `[mcp_servers.<name>]` and any `[mcp_servers.<name>.*]` subtables while preserving
/// comments, key order and unrelated settings; re-parses to prove only that server left.
/// Called by `writer::plan_remove_grok`.
pub fn remove_server(tool: Tool, original: &str, name: &str) -> Result<String, String> {
    let mut expected = parse(tool, original)?;
    let existed = expected
        .get_mut("mcp_servers")
        .and_then(toml::Value::as_table_mut)
        .and_then(|m| m.remove(name))
        .is_some();
    if !existed {
        return Err(format!(
            "{name} isn't in {}'s config any more. Rescan.",
            tool.label()
        ));
    }
    let mut expected_no_empty = expected.clone();
    if expected_no_empty
        .get("mcp_servers")
        .and_then(toml::Value::as_table)
        .is_some_and(toml::Table::is_empty)
    {
        expected_no_empty.remove("mcp_servers");
    }

    let lines: Vec<String> = original.split_inclusive('\n').map(str::to_string).collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0;
    let mut removed = false;
    while i < lines.len() {
        if is_server_section(&lines[i], name) {
            removed = true;
            let start = i;
            i += 1;
            while i < lines.len() && !is_table_header(&lines[i]) {
                i += 1;
            }
            // Keep any leading comment block that introduces the next section rather than this one.
            let last_body = (start..i)
                .rev()
                .find(|&j| {
                    let t = lines[j].trim();
                    !t.is_empty() && !t.starts_with('#')
                })
                .unwrap_or(start);
            let next_comment =
                ((last_body + 1)..i).find(|&j| lines[j].trim_start().starts_with('#'));
            if let Some(c) = next_comment {
                let had_blank = out.last().is_some_and(|l| l.trim().is_empty());
                if !had_blank && !out.is_empty() && c > last_body + 1 {
                    out.push(lines[c - 1].clone());
                }
                out.extend_from_slice(&lines[c..i]);
            } else if i == lines.len() {
                while out.last().is_some_and(|l| l.trim().is_empty()) {
                    out.pop();
                }
            } else if out.is_empty() {
                // Drop leading blank lines if the removed server was at the top of the file.
            } else if !out.last().is_some_and(|l| l.trim().is_empty())
                && i > start + 1
                && lines[i - 1].trim().is_empty()
            {
                out.push(lines[i - 1].clone());
            }
        } else {
            out.push(lines[i].clone());
            i += 1;
        }
    }
    if !removed {
        return Err(cant_change(tool));
    }
    let result = out.concat();
    match parse(tool, &result) {
        Ok(after) if after == expected || after == expected_no_empty => Ok(result),
        _ => Err(cant_change(tool)),
    }
}

/// True when `line` is a TOML table header (`[...]` or `[[...]]`), not a multiline array item.
fn is_table_header(line: &str) -> bool {
    let t = line.trim_start_matches('\u{feff}').trim();
    t.starts_with('[') && toml::from_str::<toml::Table>(t).is_ok()
}

/// True when `line` opens `[mcp_servers.<name>]` or any `[mcp_servers.<name>.*]` subtable.
fn is_server_section(line: &str, name: &str) -> bool {
    let t = line.trim_start_matches('\u{feff}').trim();
    if !t.starts_with('[') {
        return false;
    }
    toml::from_str::<toml::Table>(t).ok().is_some_and(|tbl| {
        tbl.get("mcp_servers")
            .and_then(toml::Value::as_table)
            .is_some_and(|m| m.contains_key(name))
    })
}

/// The line of `[<table>.<name>]`, written in any of TOML's ways.
fn header(lines: &[String], table: &str, name: &str) -> Option<usize> {
    let quoted = Value::String(name.to_string()).to_string();
    let headers = [
        format!("[{table}.{name}]"),
        format!("[{table}.{quoted}]"),
        format!("[{table}.'{name}']"),
    ];
    lines.iter().position(|l| {
        let l = l.trim_start_matches('\u{feff}').trim();
        headers.iter().any(|h| {
            l.strip_prefix(h.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.trim_start().starts_with('#'))
        })
    })
}

/// The file with one argument of a server replaced, for a version update (T-212). Only that text
/// changes, and a parse proves it. Called by `writer::plan_update`.
pub fn set_arg(
    tool: Tool,
    original: &str,
    name: &str,
    from: &str,
    to: &str,
) -> Result<String, String> {
    let mut expected = parse(tool, original)?;
    let arg = expected
        .get_mut("mcp_servers")
        .and_then(|m| m.get_mut(name))
        .and_then(|s| s.get_mut("args"))
        .and_then(toml::Value::as_array_mut)
        .and_then(|a| a.iter_mut().find(|v| v.as_str() == Some(from)))
        .ok_or_else(|| format!("{name} changed in {}'s config. Rescan.", tool.label()))?;
    *arg = toml::Value::String(to.to_string());
    let mut lines: Vec<String> = original.split_inclusive('\n').map(str::to_string).collect();
    let head = header(&lines, "mcp_servers", name).ok_or_else(|| cant_change(tool))?;
    let quote = |s: &str| [Value::String(s.to_string()).to_string(), format!("'{s}'")];
    let new = Value::String(to.to_string()).to_string();
    let own = lines[head + 1..]
        .iter_mut()
        .take_while(|l| !l.trim_start().starts_with('['));
    for line in own {
        if let Some(old) = quote(from).iter().find(|q| line.contains(q.as_str())) {
            *line = line.replacen(old.as_str(), &new, 1);
            break;
        }
    }
    let out = lines.concat();
    match parse(tool, &out) {
        Ok(after) if after == expected => Ok(out),
        _ => Err(cant_change(tool)),
    }
}

/// The added or removed lines for the preview, with env, header and secret-looking values hidden.
pub fn preview(tool: Tool, name: &str, entry: &Value) -> String {
    let mut e = Map::new();
    for (k, v) in entry.as_object().into_iter().flatten() {
        if matches!(
            k.as_str(),
            "command"
                | "args"
                | "url"
                | "env"
                | "headers"
                | "http_headers"
                | "enabled"
                | "startup_timeout_sec"
        ) {
            e.insert(k.clone(), v.clone());
        }
    }
    for key in ["env", "headers", "http_headers"] {
        if let Some(m) = e.get_mut(key).and_then(Value::as_object_mut) {
            for (_, v) in m.iter_mut() {
                *v = Value::String(MASK.into());
            }
        }
    }
    if let Some(u) = e.get("url").and_then(Value::as_str) {
        let masked = mask_url(u).0;
        e.insert("url".into(), Value::String(masked));
    }
    if let Some(args) = e.get("args").and_then(Value::as_array) {
        let args: Vec<String> = args
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let shown = mask_args(&args)
            .into_iter()
            .map(|f| Value::String(f.value))
            .collect();
        e.insert("args".into(), Value::Array(shown));
    }
    render(tool, name, &Value::Object(e))
}

/// Each tool's names for the fields: Codex uses `http_headers`, Grok uses `headers`; neither
/// writes `type`.
fn toml_entry(tool: Tool, entry: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in entry.as_object().into_iter().flatten() {
        match k.as_str() {
            "type" => {}
            "headers" if tool == Tool::Codex => {
                out.insert("http_headers".into(), v.clone());
            }
            _ => {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

fn render(tool: Tool, name: &str, entry: &Value) -> String {
    // A JSON string is a valid one-line TOML string; the toml crate would write some values over
    // several lines, whose line endings then change with the file's. `append_server` checks it.
    let quote = |s: &str| Value::String(s.to_string()).to_string();
    let mut head = format!("[mcp_servers.{name}]\n");
    let mut tables = String::new();
    for (k, v) in toml_entry(tool, entry) {
        match v {
            Value::String(s) => head.push_str(&format!("{k} = {}\n", quote(&s))),
            Value::Array(a) => {
                let items: Vec<String> = a.iter().filter_map(Value::as_str).map(quote).collect();
                head.push_str(&format!("{k} = [{}]\n", items.join(", ")));
            }
            Value::Object(m) => {
                tables.push_str(&format!("\n[mcp_servers.{name}.{k}]\n"));
                for (key, value) in &m {
                    let value = value.as_str().unwrap_or_default();
                    tables.push_str(&format!("{} = {}\n", quote(key), quote(value)));
                }
            }
            Value::Number(n) => head.push_str(&format!("{k} = {n}\n")),
            Value::Bool(b) => head.push_str(&format!("{k} = {b}\n")),
            _ => {}
        }
    }
    head + &tables
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_owners_file_keeps_every_byte_and_gains_one_server() {
        let old = "# mine\r\nmodel = 'x'\r\n\r\n[mcp_servers.docs]\r\ncommand = 'npx' # keep\r\nargs = []";
        let entry = json!({"command": "npx", "args": ["-y", "a\"b\\c"], "env": {"A.B": "v\nw"}});
        let new = append_server(Tool::Codex, old, "pg", &entry).unwrap();
        assert!(new.starts_with(old));
        assert!(!new.replace("\r\n", "").contains('\n'));
        let t: toml::Table = toml::from_str(&new).unwrap();
        assert_eq!(t["mcp_servers"]["pg"]["args"][1].as_str(), Some("a\"b\\c"));
        assert_eq!(t["mcp_servers"]["pg"]["env"]["A.B"].as_str(), Some("v\nw"));
        assert_eq!(t["mcp_servers"]["docs"]["command"].as_str(), Some("npx"));
    }

    #[test]
    fn online_servers_use_each_tools_header_key_and_an_empty_file_works() {
        let entry = json!({"type": "http", "url": "https://x.dev/mcp", "headers": {"X-Key": "s"}});
        let t: toml::Table =
            toml::from_str(&append_server(Tool::Codex, "", "x", &entry).unwrap()).unwrap();
        let x = &t["mcp_servers"]["x"];
        assert_eq!(x["url"].as_str(), Some("https://x.dev/mcp"));
        assert_eq!(x["http_headers"]["X-Key"].as_str(), Some("s"));
        assert!(x.get("type").is_none());

        let g: toml::Table =
            toml::from_str(&append_server(Tool::Grok, "", "x", &entry).unwrap()).unwrap();
        let gx = &g["mcp_servers"]["x"];
        assert_eq!(gx["url"].as_str(), Some("https://x.dev/mcp"));
        assert_eq!(gx["headers"]["X-Key"].as_str(), Some("s"));
        assert!(gx.get("http_headers").is_none());
        assert!(gx.get("type").is_none());
    }

    #[test]
    fn a_taken_name_an_inline_table_and_broken_toml_are_refused() {
        let entry = json!({"command": "x", "args": []});
        let taken = "[mcp_servers.pg]\ncommand = 'a'\n";
        assert!(
            append_server(Tool::Codex, taken, "pg", &entry)
                .unwrap_err()
                .contains("already")
        );
        let inline = "mcp_servers = { a = { command = 'a' } }\n";
        assert_eq!(
            append_server(Tool::Codex, inline, "pg", &entry).unwrap_err(),
            cant_change(Tool::Codex)
        );
        assert!(append_server(Tool::Codex, "a = = 1", "pg", &entry).is_err());
    }

    #[test]
    fn a_server_is_turned_off_and_on_by_one_line() {
        let old = "# mine\n[mcp_servers.a]\ncommand = 'x'\n\n[mcp_servers.a.env]\nK = 'v'\n\n[mcp_servers.\"b.c\"] # note\r\nurl = 'https://b.dev'";
        let off = set_enabled(Tool::Codex, old, "mcp_servers", "a", false).unwrap();
        assert_eq!(off.replace("enabled = false\r\n", ""), old);
        assert!(
            set_enabled(Tool::Codex, &off, "mcp_servers", "a", false)
                .unwrap_err()
                .contains("already off")
        );
        let on = set_enabled(Tool::Codex, &off, "mcp_servers", "a", true).unwrap();
        assert_eq!(on.replace("enabled = true\r\n", ""), old);
        let plugin = "[plugins.\"x@y\"]\nenabled = true\n";
        let off = set_enabled(Tool::Codex, plugin, "plugins", "x@y", false).unwrap();
        assert_eq!(off.lines().nth(1), Some("enabled = false"));
        let b = set_enabled(Tool::Codex, old, "mcp_servers", "b.c", false).unwrap();
        let t: toml::Table = toml::from_str(&b).unwrap();
        assert_eq!(t["mcp_servers"]["b.c"]["enabled"].as_bool(), Some(false));
        assert!(set_enabled(Tool::Codex, old, "mcp_servers", "zz", false).is_err());
        // Not under its own header: refused, not guessed at.
        assert!(
            set_enabled(
                Tool::Codex,
                "[mcp_servers]\na = { command = 'x' }\n",
                "mcp_servers",
                "a",
                false
            )
            .is_err()
        );
    }

    #[test]
    fn removing_a_server_drops_its_subtables_and_keeps_comments_and_order() {
        let old = "# top comment\nmodel = 'grok-4.5'\n\n# keep comment\n[mcp_servers.keep]\ncommand = 'npx'\nargs = ['keep']\n\n[mcp_servers.drop]\ncommand = 'npx'\nargs = ['drop']\n\n[mcp_servers.drop.env]\nTOKEN = 'secret'\n\n# next comment\n[mcp_servers.after]\nurl = 'https://after.example.com/mcp'\n";
        let after = remove_server(Tool::Grok, old, "drop").unwrap();
        assert!(after.contains("# top comment"));
        assert!(after.contains("# keep comment"));
        assert!(after.contains("# next comment"));
        assert!(!after.contains("drop") && !after.contains("secret"));
        let t: toml::Table = toml::from_str(&after).unwrap();
        assert_eq!(t["model"].as_str(), Some("grok-4.5"));
        assert!(t["mcp_servers"].get("drop").is_none());
        assert_eq!(t["mcp_servers"]["keep"]["command"].as_str(), Some("npx"));
        assert_eq!(
            t["mcp_servers"]["after"]["url"].as_str(),
            Some("https://after.example.com/mcp")
        );
        // Removing the only server leaves the rest of the file valid.
        let only = "# keep\n[mcp_servers.one]\ncommand = 'x'\n";
        let cleaned = remove_server(Tool::Grok, only, "one").unwrap();
        assert_eq!(cleaned.trim(), "# keep");
        // Inline server table is refused safely.
        assert!(remove_server(Tool::Grok, "[mcp_servers]\na = { command = 'x' }\n", "a").is_err());
    }

    #[test]
    fn a_version_is_replaced_in_that_server_only() {
        let old = "[mcp_servers.a]\nargs = ['x@1.0']\n\n[mcp_servers.b] # b\r\nargs = [\n  \"-y\",\n  \"x@1.0\", # pin\n]\n";
        let new = set_arg(Tool::Codex, old, "b", "x@1.0", "x@1.1").unwrap();
        assert_eq!(new, old.replace("\"x@1.0\"", "\"x@1.1\""));
        assert!(set_arg(Tool::Codex, old, "b", "y@1.0", "y@2").is_err());
    }

    #[test]
    fn the_preview_hides_values() {
        let entry = json!({"command": "x", "args": [], "env": {"TOKEN": "hush"}});
        let p = preview(Tool::Codex, "pg", &entry);
        assert!(p.contains("TOKEN") && p.contains(MASK) && !p.contains("hush"));
        let g = preview(
            Tool::Grok,
            "api",
            &json!({"url": "https://x.dev/mcp?key=hush", "headers": {"Authorization": "Bearer hush"}}),
        );
        assert!(g.contains("[mcp_servers.api.headers]") && !g.contains("hush"));
    }
}
