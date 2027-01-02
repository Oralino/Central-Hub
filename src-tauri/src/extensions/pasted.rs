//! Reads what the owner pastes into "Add your own" (T-212): an address, a command line such as
//! `claude mcp add ...`, or a JSON or TOML config. Nothing is run: the text becomes the same kind of
//! entry the catalogue has, and goes through the same review. Keys in it come back as form values,
//! apart from the entry, so they are masked there and never part of `shown`.
//! Called by `discover::read_pasted_extension`.

use std::collections::BTreeMap;

use serde_json::Value;

use super::catalogue::{
    Entry, Input, InstallOption, Pair, Piece, Runs, Trust, has_control_or_bidi, is_local_http,
    is_secret_name, valid_env_name, valid_exact_version,
};
use super::mask::looks_like_token;
use super::model::{Kind, Tool};
use super::plugins;

const MAX_TEXT: usize = 50_000;
const MAX_SERVERS: usize = 30;
const HELP: &str = "Central can't read that. Paste a server's address, the command from its instructions, or its JSON.";

/// One server or plugin found in the text.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub entry: Entry,
    pub values: BTreeMap<String, String>,
}

/// A server as written, before it becomes an entry.
#[derive(Default)]
struct Raw {
    name: Option<String>,
    url: Option<String>,
    sse: bool,
    command: Option<String>,
    args: Vec<String>,
    env: Vec<(String, String)>,
    headers: Vec<(String, String)>,
}

/// Everything the text holds, or a sentence saying what to paste instead.
pub fn read(text: &str) -> Result<Vec<Found>, String> {
    let text = text.trim().trim_start_matches('\u{feff}');
    if text.is_empty() {
        return Err("Paste a link, a command or JSON.".into());
    }
    if text.len() > MAX_TEXT {
        return Err("That's too long. Paste just the part about the server.".into());
    }
    let raws = if let Some(found) = from_json(text) {
        found?
    } else if text.contains("[mcp_servers.") {
        let table: toml::Table = toml::from_str(text).map_err(|_| "That TOML isn't complete.")?;
        let v = serde_json::to_value(table).map_err(|e| e.to_string())?;
        from_map(&v["mcp_servers"])
    } else if is_address(text) {
        vec![Raw {
            url: Some(text.to_string()),
            ..Raw::default()
        }]
    } else {
        let words = split(text)?;
        if let Some(plugin) = plugin(&words) {
            return plugin.map(|p| vec![p]);
        }
        vec![from_command(&words)?]
    };
    if raws.is_empty() {
        return Err(HELP.into());
    }
    if raws.len() > MAX_SERVERS {
        return Err(format!(
            "That holds more than {MAX_SERVERS} servers. Paste fewer."
        ));
    }
    raws.into_iter().map(build).collect()
}

fn is_address(s: &str) -> bool {
    (s.starts_with("https://") || s.starts_with("http://")) && !s.contains(char::is_whitespace)
}

// ---------- JSON ----------

/// `None` when the text isn't JSON at all.
fn from_json(text: &str) -> Option<Result<Vec<Raw>, String>> {
    let starts = text.starts_with(['{', '"']);
    if !starts {
        return None;
    }
    // Instructions often show just `"name": { ... }`, without the braces around it.
    let wrapped = format!("{{{}}}", text.trim_end_matches(','));
    let v: Value = match serde_json::from_str(text).or_else(|_| serde_json::from_str(&wrapped)) {
        Ok(v) => v,
        Err(_) => return Some(Err("That JSON isn't complete. Copy all of it.".into())),
    };
    let map = ["mcpServers", "servers", "context_servers", "mcp_servers"]
        .iter()
        .find_map(|k| v.get(*k).or_else(|| v["mcp"].get(*k)))
        .unwrap_or(&v);
    if is_server(map) {
        return Some(Ok(vec![from_entry(None, map)]));
    }
    Some(Ok(from_map(map)))
}

fn is_server(v: &Value) -> bool {
    ["command", "url", "serverUrl", "httpUrl"]
        .iter()
        .any(|k| v[*k].is_string())
}

fn from_map(map: &Value) -> Vec<Raw> {
    map.as_object()
        .into_iter()
        .flatten()
        .filter(|(_, v)| is_server(v))
        .map(|(name, v)| from_entry(Some(name), v))
        .collect()
}

fn from_entry(name: Option<&str>, v: &Value) -> Raw {
    let pairs = |keys: &[&str]| -> Vec<(String, String)> {
        keys.iter()
            .filter_map(|k| v[*k].as_object())
            .flatten()
            .map(|(k, v)| {
                let text = v.as_str().map_or_else(|| v.to_string(), str::to_string);
                (k.clone(), text)
            })
            .collect()
    };
    Raw {
        name: name.map(str::to_string),
        url: ["url", "serverUrl", "httpUrl"]
            .iter()
            .find_map(|k| v[*k].as_str())
            .map(str::to_string),
        sse: v["type"] == "sse" || v["transport"] == "sse",
        command: v["command"].as_str().map(str::to_string),
        args: v["args"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| a.as_str().map_or_else(|| a.to_string(), str::to_string))
            .collect(),
        env: pairs(&["env"]),
        headers: pairs(&["headers", "http_headers"]),
    }
}

// ---------- commands ----------

/// Splits a command line the way a shell does: quotes, and `\`, `^` or a backtick at a line's end.
fn split(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') if matches!(chars.peek(), Some('"' | '\\')) => {
                word.get_or_insert_default().extend(chars.next());
            }
            (Some(_), c) => word.get_or_insert_default().push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, '\\' | '^' | '`') if matches!(chars.peek(), Some('\n' | '\r')) => {
                while chars.next_if(|c| c.is_whitespace()).is_some() {}
                words.extend(word.take());
            }
            (None, '\n') => {
                return Err("Paste one command at a time.".into());
            }
            (None, c) if c.is_whitespace() => words.extend(word.take()),
            // A backslash outside quotes is a Windows path here, not an escape.
            (None, c) => word.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return Err("A quote in that command isn't closed. Copy all of it.".into());
    }
    words.extend(word);
    if words
        .first()
        .is_some_and(|w| matches!(w.as_str(), "$" | ">"))
    {
        words.remove(0);
    }
    // Chained or piped commands would do more than the owner sees in the review.
    if words
        .iter()
        .any(|w| matches!(w.as_str(), "&&" | "||" | "|" | ";" | "&" | ">" | "<" | ">>"))
    {
        return Err("Paste one command at a time.".into());
    }
    Ok(words)
}

fn tool_of(program: &str) -> Option<Tool> {
    match program.trim_end_matches(".exe") {
        "claude" | "/plugin" => Some(Tool::ClaudeCode),
        "codex" => Some(Tool::Codex),
        "agy" => Some(Tool::Antigravity),
        "grok" => Some(Tool::Grok),
        _ => None,
    }
}

/// `claude plugin install x@y`, `/plugin install x@y`, `codex plugin add x@y`, `agy plugin install x`.
fn plugin(words: &[String]) -> Option<Result<Found, String>> {
    let tool = tool_of(words.first()?)?;
    let rest = if words[0] == "/plugin" {
        &words[1..]
    } else {
        words[1..].strip_prefix(&["plugin".to_string()])?
    };
    if tool == Tool::Grok {
        return Some(Err(
            "Central doesn't install Grok plugins. Run that command in a terminal, or use /plugins in Grok."
                .into(),
        ));
    }
    let target = match rest {
        [verb, target] if matches!(verb.as_str(), "install" | "add" | "i") => target,
        _ => {
            return Some(Err(
                "Central can only read a plugin install command, such as claude plugin install name@marketplace.".into(),
            ));
        }
    };
    let ok = target.split('@').count() <= 2 && target.split('@').all(plugins::valid_name);
    if !ok {
        return Some(Err("That isn't a plugin name Central can use.".into()));
    }
    let name = target.split('@').next().unwrap_or(target);
    Some(Ok(Found {
        entry: entry(Kind::Plugin, name, plugins::option(tool, target)),
        values: BTreeMap::new(),
    }))
}

fn from_command(words: &[String]) -> Result<Raw, String> {
    let is_add = words.first().is_some_and(|w| tool_of(w).is_some())
        && words.get(1).is_some_and(|w| w == "mcp");
    if is_add {
        return match words.get(2).map(String::as_str) {
            Some("add") => from_add(&words[3..]),
            Some("add-json") => {
                // Flags such as `-s user` come first; the name is the word right before the JSON.
                let at = words[3..].iter().position(|w| w.starts_with('{'));
                match at.filter(|i| *i > 0).map(|i| &words[2 + i..=3 + i]) {
                    Some([name, json]) if words.len() == 4 + at.unwrap_or(0) => {
                        let v = serde_json::from_str(json).map_err(|_| HELP)?;
                        Ok(from_entry(Some(name), &v))
                    }
                    _ => Err(HELP.into()),
                }
            }
            _ => Err("Paste the command that adds the server (mcp add).".into()),
        };
    }
    // `KEY=value npx ...` sets variables first.
    let env: Vec<(String, String)> = words
        .iter()
        .map_while(|w| {
            let (k, v) = w.split_once('=')?;
            (!k.is_empty() && valid_env_name(k)).then(|| (k.to_string(), v.to_string()))
        })
        .collect();
    let mut words = words[env.len()..].to_vec();
    if words.len() > 2
        && matches!(words[0].to_lowercase().as_str(), "cmd" | "cmd.exe")
        && words[1].eq_ignore_ascii_case("/c")
    {
        words.drain(..2);
    }
    // One word that isn't a program anyone runs is more likely a name or a sentence.
    let known = [
        "npx", "uvx", "docker", "node", "python", "python3", "py", "uv", "bunx", "bun", "deno",
        "pnpm", "yarn", "dotnet", "dnx", "java", "podman", "go", "pipx",
    ];
    let program = words.first().cloned().unwrap_or_default();
    let base = program
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_lowercase();
    let is_path = program.contains(['/', '\\']) || base.ends_with(".exe");
    if !(is_path || known.contains(&base.trim_end_matches(".cmd"))) {
        return Err(HELP.into());
    }
    Ok(Raw {
        command: Some(program),
        args: words[1..].to_vec(),
        env,
        ..Raw::default()
    })
}

/// The flags of the three tools' `mcp add`. Where the settings go (`--scope`) is Central's choice.
fn from_add(words: &[String]) -> Result<Raw, String> {
    let mut raw = Raw::default();
    let mut plain: Vec<String> = Vec::new();
    let mut it = words.iter();
    while let Some(w) = it.next() {
        if w == "--" {
            plain.extend(it.by_ref().cloned());
            break;
        }
        // After the name and the command, everything belongs to the server. An address takes no
        // arguments, so flags may follow it.
        let has_command = plain.get(1).is_some_and(|p| !is_address(p));
        if !w.starts_with('-') || has_command {
            plain.push(w.clone());
            continue;
        }
        let (flag, inline) = match w.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (w.as_str(), None),
        };
        let mut value = || {
            inline
                .clone()
                .or_else(|| it.next().cloned())
                .ok_or_else(|| format!("{flag} has no value. Copy all of the command."))
        };
        match flag {
            "-t" | "--transport" | "--type" => raw.sse = value()? == "sse",
            "-s" | "--scope" => {
                value()?;
            }
            "-e" | "--env" => {
                let v = value()?;
                let (k, v) = v.split_once('=').ok_or("--env needs NAME=value.")?;
                raw.env.push((k.into(), v.into()));
            }
            "-H" | "--header" => {
                let v = value()?;
                let (k, v) = v.split_once(':').ok_or("--header needs Name: value.")?;
                raw.headers.push((k.trim().into(), v.trim().into()));
            }
            "--url" => raw.url = Some(value()?),
            other => {
                return Err(format!(
                    "Central doesn't know {other}. Fill in the details by hand."
                ));
            }
        }
    }
    let mut plain = plain.into_iter();
    raw.name = Some(plain.next().ok_or(HELP)?);
    if raw.url.is_none() {
        let next = plain.next().ok_or(HELP)?;
        if is_address(&next) {
            raw.url = Some(next);
            // Nothing may be dropped without the owner knowing.
            if let Some(extra) = plain.next() {
                return Err(format!(
                    "Central doesn't know what \"{}\" after the address means. Fill in the details by hand.",
                    clean(&extra)
                ));
            }
        } else {
            raw.command = Some(next);
            raw.args = plain.collect();
        }
    }
    Ok(raw)
}

// ---------- the entry ----------

fn entry(kind: Kind, name: &str, option: InstallOption) -> Entry {
    // The same text gives the same id, so an open review survives pasting it again.
    let key = format!("{name}\n{:?}\n{}", option.tools, option.shown);
    let mark = super::writer::fingerprint(Some(key.as_bytes())).map_or(0, |f| f.1);
    Entry {
        id: format!("own:{mark:016x}"),
        kind,
        title: name.to_string(),
        description: String::new(),
        publisher: "you".into(),
        trust: Trust::Unreviewed,
        source_url: None,
        homepage: None,
        stars: 0,
        topics: Vec::new(),
        options: vec![option],
    }
}

/// Text that stands for a value the owner has to fill in: `<token>`, `YOUR_KEY`, `${VAR}`.
fn is_placeholder(v: &str) -> bool {
    let v = v.trim();
    let upper = v.to_uppercase();
    v.is_empty()
        || (v.starts_with('<') && v.ends_with('>'))
        || (v.contains("${") || v.starts_with('$'))
        || upper.contains("YOUR_")
        || upper.contains("YOUR-")
        || v.chars().all(|c| matches!(c, 'x' | 'X' | '.' | '*'))
}

fn build(raw: Raw) -> Result<Found, String> {
    let mut values = BTreeMap::new();
    let mut inputs: Vec<Input> = Vec::new();
    let mut pairs = |list: Vec<(String, String)>, headers: bool| -> Result<Vec<Pair>, String> {
        let mut out = Vec::new();
        for (name, value) in list {
            let ok = if headers {
                !name.is_empty()
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            } else {
                !name.is_empty() && valid_env_name(&name)
            };
            if !ok || has_control_or_bidi(&value) {
                return Err(format!("{} isn't a name Central can use.", clean(&name)));
            }
            if inputs.iter().any(|i| i.key == name) {
                return Err(format!("{name} is there twice."));
            }
            // "Bearer <token>": the owner sees what goes around the key.
            let hint = is_placeholder_part(&value).then(|| value.clone());
            let empty = is_placeholder(&value) || hint.is_some();
            inputs.push(Input {
                key: name.clone(),
                label: name.clone(),
                description: hint.map(|h| format!("Looks like: {h}")),
                required: true,
                secret: headers || is_secret_name(&name) || looks_like_token(&value),
                default: None,
                choices: Vec::new(),
            });
            if !empty {
                values.insert(name.clone(), value);
            }
            out.push(Pair {
                value: vec![Piece::Input(name.clone())],
                name,
            });
        }
        Ok(out)
    };
    let headers = pairs(raw.headers, true)?;
    let env = pairs(raw.env, false)?;
    let everywhere = vec![Tool::ClaudeCode, Tool::Codex, Tool::Antigravity, Tool::Grok];
    let (option, guess) = if let Some(url) = raw.url {
        let host = url
            .split_once("://")
            .map(|(_, r)| r.split(['/', '?', '#']).next().unwrap_or(""))
            .unwrap_or("");
        if !(url.starts_with("https://") || is_local_http(&url))
            || host.is_empty()
            || host.contains('@')
            || url.contains(char::is_whitespace)
            || has_control_or_bidi(&url)
        {
            return Err(
                "Central needs an address that starts with https://, without a user name in it."
                    .into(),
            );
        }
        let path = url.split(['?', '#']).next().unwrap_or(&url);
        let sse = raw.sse || path.trim_end_matches('/').ends_with("/sse");
        let option = InstallOption {
            id: "own".into(),
            runs: Runs::Online,
            sse,
            shown: url.clone(),
            url: Some(vec![Piece::Text(url.clone())]),
            command: None,
            args: Vec::new(),
            env: Vec::new(),
            headers,
            inputs,
            version: None,
            plugin: None,
            tools: if sse {
                vec![Tool::ClaudeCode]
            } else {
                everywhere
            },
        };
        // mcp.linear.app is "linear".
        let parts: Vec<&str> = host.split([':']).next().unwrap_or("").split('.').collect();
        let guess = match parts.len() {
            0 | 1 => parts.first().copied().unwrap_or("server"),
            n => parts[n - 2],
        };
        (option, guess.to_string())
    } else {
        let command = raw.command.filter(|c| !c.trim().is_empty()).ok_or(HELP)?;
        if has_control_or_bidi(&command) || raw.args.iter().any(|a| has_control_or_bidi(a)) {
            return Err("That command holds hidden characters, so Central won't use it.".into());
        }
        let package = raw.args.iter().find(|a| !a.starts_with('-') && *a != "run");
        let version = raw.args.iter().find_map(|a| versioned(a)).map(|(_, v)| v);
        let guess = package.map_or(command.as_str(), String::as_str);
        let guess = guess.trim_start_matches('@');
        let guess = guess.split('@').next().unwrap_or(guess);
        let guess = guess
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(guess)
            .to_string();
        let shown = std::iter::once(&command)
            .chain(&raw.args)
            .map(|w| {
                if w.contains(char::is_whitespace) || w.is_empty() {
                    format!("\"{w}\"")
                } else {
                    w.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let option = InstallOption {
            id: "own".into(),
            runs: Runs::Local,
            sse: false,
            url: None,
            command: Some(command),
            args: raw
                .args
                .into_iter()
                .map(|a| vec![vec![Piece::Text(a)]])
                .collect(),
            env,
            headers: Vec::new(),
            inputs,
            version,
            plugin: None,
            tools: everywhere,
            shown,
        };
        (option, guess)
    };
    let name = clean(&raw.name.unwrap_or(guess));
    let name = if name.is_empty() {
        "server".into()
    } else {
        name
    };
    Ok(Found {
        entry: entry(Kind::Mcp, &name, option),
        values,
    })
}

/// A placeholder inside a longer value: `Bearer <token>`.
fn is_placeholder_part(v: &str) -> bool {
    v.contains(char::is_whitespace) && v.split_whitespace().any(is_placeholder)
}

fn clean(name: &str) -> String {
    super::catalogue::clean_text(name, 64)
}

/// `name@1.2.3`, `name==1.2.3` or `image:1.2.3` as (name, version). Also used to find updates.
pub fn versioned(arg: &str) -> Option<(String, String)> {
    let (name, version) = arg
        .split_once("==")
        .or_else(|| arg.rsplit_once('@').filter(|(n, _)| !n.is_empty()))
        .or_else(|| arg.rsplit_once(':').filter(|(n, _)| n.contains('/')))?;
    let bare = version.strip_prefix('v').unwrap_or(version);
    (!name.is_empty() && !name.starts_with('-') && valid_exact_version(bare))
        .then(|| (name.to_string(), version.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> Found {
        let mut v = read(text).unwrap();
        assert_eq!(v.len(), 1, "{text}");
        v.remove(0)
    }
    fn shown(text: &str) -> (String, String) {
        let f = one(text);
        (f.entry.title.clone(), f.entry.options[0].shown.clone())
    }
    fn is(a: &str, b: &str) -> (String, String) {
        (a.into(), b.into())
    }

    #[test]
    fn addresses_and_every_tools_add_command_are_read() {
        let linear = "https://mcp.linear.app/mcp";
        assert_eq!(shown(linear), is("linear", linear));
        for cmd in [
            "claude mcp add --transport http linear https://mcp.linear.app/mcp",
            "$ claude mcp add --scope user --transport=http linear https://mcp.linear.app/mcp",
            "codex mcp add linear --url https://mcp.linear.app/mcp",
            "grok mcp add --transport http linear https://mcp.linear.app/mcp",
            "agy mcp add linear \\\n  https://mcp.linear.app/mcp",
            r#"claude mcp add-json -s user linear '{"type":"http","url":"https://mcp.linear.app/mcp"}'"#,
            r#"claude mcp add-json linear '{"type":"http","url":"https://mcp.linear.app/mcp"}'"#,
        ] {
            assert_eq!(shown(cmd), is("linear", linear), "{cmd}");
        }
        assert_eq!(
            shown("claude mcp add pg -e A=1 -- npx -y pg-mcp@1.2.0 --ro"),
            is("pg", "npx -y pg-mcp@1.2.0 --ro")
        );
        assert_eq!(
            shown("cmd /c npx -y @acme/thing-mcp"),
            is("thing-mcp", "npx -y @acme/thing-mcp")
        );
        assert_eq!(one("npx -y @acme/thing-mcp").entry.options[0].version, None);
    }

    #[test]
    fn keys_become_form_values_and_are_never_shown() {
        let f = one(
            r#"{"mcpServers":{"x":{"command":"npx","args":["-y","x@1.0.0"],"env":{"API_KEY":"hush-1","MODE":"ro","T":"<your token>"}}}}"#,
        );
        let o = &f.entry.options[0];
        assert!(!format!("{:?}", f.entry).contains("hush-1"));
        assert_eq!(f.values["API_KEY"], "hush-1");
        assert!(!f.values.contains_key("T"));
        let secret: Vec<bool> = o.inputs.iter().map(|i| i.secret).collect();
        assert_eq!(secret, [true, false, false]);
        assert_eq!(o.version.as_deref(), Some("1.0.0"));
        let f = one(
            r#"claude mcp add --transport http gh https://api.x.dev/mcp --header "Authorization: Bearer YOUR_KEY""#,
        );
        assert!(f.values.is_empty());
        let hint = f.entry.options[0].inputs[0].description.clone().unwrap();
        assert!(hint.contains("Bearer YOUR_KEY"));
    }

    #[test]
    fn json_and_toml_with_several_servers_give_each_one() {
        let v = read(
            r#""a": {"url": "https://a.dev/sse"}, "b": {"command": "node", "args": ["C:\\s.js"]}"#,
        )
        .unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].entry.options[0].tools, [Tool::ClaudeCode]);
        assert_eq!(v[1].entry.options[0].shown, "node C:\\s.js");
        assert_eq!(
            shown("[mcp_servers.t]\ncommand = 'uvx'\nargs = ['t==2.0']"),
            is("t", "uvx t==2.0")
        );
    }

    #[test]
    fn plugins_are_read() {
        assert_eq!(
            shown("/plugin install figma@claude-plugins-official"),
            is(
                "figma",
                "claude plugin install figma@claude-plugins-official"
            )
        );
        assert_eq!(
            one("codex plugin add linear@openai-curated").entry.options[0].tools,
            [Tool::Codex]
        );
        assert!(read("claude plugin install --x").is_err());
        assert!(read("claude plugin marketplace add a/b").is_err());
        assert!(
            read("grok plugin install deploy-tools")
                .unwrap_err()
                .contains("/plugins")
        );
    }

    #[test]
    fn what_isnt_a_server_is_refused_with_a_reason() {
        for bad in [
            "",
            "please add linear",
            "http://mcp.linear.app/mcp",
            "https://user:pw@x.dev/mcp",
            "npx -y a && rm -rf /",
            "npx -y a\nnpx -y b",
            "claude mcp add x --weird 1 y",
            "claude mcp add x https://x.dev/mcp extra",
            "claude mcp add-json x '{\"command\":\"a\"}' extra",
            "claude mcp add \"x",
            "{\"mcpServers\": {",
            "{\"a\": 1}",
            "npx -y a\u{202e}b",
            r#"{"command":"npx","env":{"A B":"1"}}"#,
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
        assert_eq!(
            shown("http://localhost:3000/mcp").1,
            "http://localhost:3000/mcp"
        );
        assert!(read("http://localhost.evil.dev/mcp").is_err());
    }

    #[test]
    fn versions_are_found_in_each_kind_of_package() {
        let v = |a: &str| versioned(a);
        assert_eq!(v("@a/b@1.2.3"), Some(is("@a/b", "1.2.3")));
        assert_eq!(v("a==2.0"), Some(is("a", "2.0")));
        assert_eq!(v("ghcr.io/a/b:v1.0"), Some(is("ghcr.io/a/b", "v1.0")));
        assert_eq!(v("@a/b"), None);
        assert_eq!(v("a@latest"), None);
        assert_eq!(v("127.0.0.1:8085:8085"), None);
    }
}
