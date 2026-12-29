//! Adds an MCP server to Codex's `config.toml` (T-211). Append-only: the owner's file keeps every
//! byte it has, comments and layout included, and the new tables go at the end. The result is
//! parsed again to prove that nothing but the new server changed. Called by `writer::plan_add`.

use serde_json::{Map, Value};

use super::mask::{MASK, mask_args, mask_url};

/// The file with `entry` added as `[mcp_servers.<name>]`. `entry` is what `writer::build_entry`
/// made; `name` is already checked to be a bare TOML key.
pub fn append_server(original: &str, name: &str, entry: &Value) -> Result<String, String> {
    let before = parse(original)?;
    if before
        .get("mcp_servers")
        .and_then(|m| m.get(name))
        .is_some()
    {
        return Err(format!(
            "Codex already has a server called {name}. Pick another name."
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
    out.push_str(&render(name, entry).replace('\n', newline));

    let mut expected = before;
    let servers = expected
        .entry("mcp_servers")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    let added = toml::Value::try_from(codex_entry(entry)).map_err(|e| e.to_string())?;
    match servers.as_table_mut() {
        Some(t) => t.insert(name.to_string(), added),
        None => return Err(CANT_ADD.into()),
    };
    // `mcp_servers = { ... }` on one line can't be added to from outside: then this parse fails.
    match parse(&out) {
        Ok(after) if after == expected => Ok(out),
        _ => Err(CANT_ADD.into()),
    }
}

const CANT_ADD: &str = "Codex's config.toml lists its servers in a way Central can't change safely. Nothing was changed. Make this change in Codex itself.";

fn parse(text: &str) -> Result<toml::Table, String> {
    toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| {
        "Codex's config.toml isn't valid TOML, so Central left it alone. Fix it, then try again."
            .into()
    })
}

/// The file with `[<table>.<name>]`, a server or a plugin, turned on or off through Codex's own `enabled` key. Only
/// that one line changes; as in `append_server`, a parse proves it. Called by
/// `writer::plan_set_enabled`.
pub fn set_enabled(
    original: &str,
    table: &str,
    name: &str,
    enabled: bool,
) -> Result<String, String> {
    let mut expected = parse(original)?;
    let server = expected
        .get_mut(table)
        .and_then(|m| m.get_mut(name))
        .and_then(toml::Value::as_table_mut)
        .ok_or_else(|| format!("{name} isn't in Codex's config any more. Rescan."))?;
    let now = server
        .get("enabled")
        .and_then(toml::Value::as_bool)
        .unwrap_or(true);
    if now == enabled {
        let state = if enabled { "on" } else { "off" };
        return Err(format!("{name} is already {state}."));
    }
    server.insert("enabled".into(), toml::Value::Boolean(enabled));

    let mut lines: Vec<String> = original.split_inclusive('\n').map(str::to_string).collect();
    let head = header(&lines, table, name).ok_or(CANT_ADD)?;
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
    match parse(&out) {
        Ok(after) if after == expected => Ok(out),
        _ => Err(CANT_ADD.into()),
    }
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
pub fn set_arg(original: &str, name: &str, from: &str, to: &str) -> Result<String, String> {
    let mut expected = parse(original)?;
    let arg = expected
        .get_mut("mcp_servers")
        .and_then(|m| m.get_mut(name))
        .and_then(|s| s.get_mut("args"))
        .and_then(toml::Value::as_array_mut)
        .and_then(|a| a.iter_mut().find(|v| v.as_str() == Some(from)))
        .ok_or_else(|| format!("{name} changed in Codex's config. Rescan."))?;
    *arg = toml::Value::String(to.to_string());
    let mut lines: Vec<String> = original.split_inclusive('\n').map(str::to_string).collect();
    let head = header(&lines, "mcp_servers", name).ok_or(CANT_ADD)?;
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
    match parse(&out) {
        Ok(after) if after == expected => Ok(out),
        _ => Err(CANT_ADD.into()),
    }
}

/// The added lines for the preview, with env, header and secret-looking values hidden.
pub fn preview(name: &str, entry: &Value) -> String {
    let mut e = entry.as_object().cloned().unwrap_or_default();
    for key in ["env", "headers"] {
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
    render(name, &Value::Object(e))
}

/// Codex's names for the fields: headers are `http_headers`, and there is no `type`.
fn codex_entry(entry: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in entry.as_object().into_iter().flatten() {
        match k.as_str() {
            "type" => {}
            "headers" => {
                out.insert("http_headers".into(), v.clone());
            }
            _ => {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

fn render(name: &str, entry: &Value) -> String {
    // A JSON string is a valid one-line TOML string; the toml crate would write some values over
    // several lines, whose line endings then change with the file's. `append_server` checks it.
    let quote = |s: &str| Value::String(s.to_string()).to_string();
    let mut head = format!("[mcp_servers.{name}]\n");
    let mut tables = String::new();
    for (k, v) in codex_entry(entry) {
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
        let new = append_server(old, "pg", &entry).unwrap();
        assert!(new.starts_with(old));
        assert!(!new.replace("\r\n", "").contains('\n'));
        let t: toml::Table = toml::from_str(&new).unwrap();
        assert_eq!(t["mcp_servers"]["pg"]["args"][1].as_str(), Some("a\"b\\c"));
        assert_eq!(t["mcp_servers"]["pg"]["env"]["A.B"].as_str(), Some("v\nw"));
        assert_eq!(t["mcp_servers"]["docs"]["command"].as_str(), Some("npx"));
    }

    #[test]
    fn an_online_server_uses_codex_header_names_and_an_empty_file_works() {
        let entry = json!({"type": "http", "url": "https://x.dev/mcp", "headers": {"X-Key": "s"}});
        let t: toml::Table = toml::from_str(&append_server("", "x", &entry).unwrap()).unwrap();
        let x = &t["mcp_servers"]["x"];
        assert_eq!(x["url"].as_str(), Some("https://x.dev/mcp"));
        assert_eq!(x["http_headers"]["X-Key"].as_str(), Some("s"));
        assert!(x.get("type").is_none());
    }

    #[test]
    fn a_taken_name_an_inline_table_and_broken_toml_are_refused() {
        let entry = json!({"command": "x", "args": []});
        let taken = "[mcp_servers.pg]\ncommand = 'a'\n";
        assert!(
            append_server(taken, "pg", &entry)
                .unwrap_err()
                .contains("already")
        );
        let inline = "mcp_servers = { a = { command = 'a' } }\n";
        assert_eq!(append_server(inline, "pg", &entry).unwrap_err(), CANT_ADD);
        assert!(append_server("a = = 1", "pg", &entry).is_err());
    }

    #[test]
    fn a_server_is_turned_off_and_on_by_one_line() {
        let old = "# mine\n[mcp_servers.a]\ncommand = 'x'\n\n[mcp_servers.a.env]\nK = 'v'\n\n[mcp_servers.\"b.c\"] # note\r\nurl = 'https://b.dev'";
        let off = set_enabled(old, "mcp_servers", "a", false).unwrap();
        assert_eq!(off.replace("enabled = false\r\n", ""), old);
        assert!(
            set_enabled(&off, "mcp_servers", "a", false)
                .unwrap_err()
                .contains("already off")
        );
        let on = set_enabled(&off, "mcp_servers", "a", true).unwrap();
        assert_eq!(on.replace("enabled = true\r\n", ""), old);
        let plugin = "[plugins.\"x@y\"]\nenabled = true\n";
        let off = set_enabled(plugin, "plugins", "x@y", false).unwrap();
        assert_eq!(off.lines().nth(1), Some("enabled = false"));
        let b = set_enabled(old, "mcp_servers", "b.c", false).unwrap();
        let t: toml::Table = toml::from_str(&b).unwrap();
        assert_eq!(t["mcp_servers"]["b.c"]["enabled"].as_bool(), Some(false));
        assert!(set_enabled(old, "mcp_servers", "zz", false).is_err());
        // Not under its own header: refused, not guessed at.
        assert!(
            set_enabled(
                "[mcp_servers]\na = { command = 'x' }\n",
                "mcp_servers",
                "a",
                false
            )
            .is_err()
        );
    }

    #[test]
    fn a_version_is_replaced_in_that_server_only() {
        let old = "[mcp_servers.a]\nargs = ['x@1.0']\n\n[mcp_servers.b] # b\r\nargs = [\n  \"-y\",\n  \"x@1.0\", # pin\n]\n";
        let new = set_arg(old, "b", "x@1.0", "x@1.1").unwrap();
        assert_eq!(new, old.replace("\"x@1.0\"", "\"x@1.1\""));
        assert!(set_arg(old, "b", "y@1.0", "y@2").is_err());
    }

    #[test]
    fn the_preview_hides_values() {
        let entry = json!({"command": "x", "args": [], "env": {"TOKEN": "hush"}});
        let p = preview("pg", &entry);
        assert!(p.contains("TOKEN") && p.contains(MASK) && !p.contains("hush"));
    }
}
