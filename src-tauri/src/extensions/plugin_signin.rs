//! What a plugin the owner just added still needs before a chat can use it (T-214). Some bring their
//! own online server or, in Codex, a ChatGPT app, and those need a sign-in like any other server.
//! Reads the plugin's files as the tool installed them; `signin.rs` calls it and does the waiting.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::plugins::{self, valid_name};
use super::roots::Roots;
use crate::providers::ProviderEvent;
use crate::providers::process::{CliCommand, Limits, start_interactive_plain};

/// Codex answers from its account, which takes a few seconds on a slow line.
const ASK: Duration = Duration::from_secs(25);
/// Between two looks at whether the owner has connected the app.
const LOOK_AGAIN: Duration = Duration::from_secs(4);

/// The two halves of `name@marketplace`. Both become part of commands and paths, so anything else
/// is refused. `None` for a plain server's name.
pub fn split(target: &str) -> Option<(&str, &str)> {
    let (name, market) = target.split_once('@')?;
    (valid_name(name) && valid_name(market)).then_some((name, market))
}

/// The online servers of an installed Claude Code plugin: the name its login knows them by
/// (`plugin:<plugin>:<server>`) and the address. `<plugin>` is the name in the plugin's own manifest,
/// which can differ from the list's: Notion's is `Notion`, listed as `notion`.
pub fn claude_servers(roots: &Roots, target: &str) -> Vec<(String, String)> {
    let Some((plugin, _)) = split(target) else {
        return Vec::new();
    };
    let installed = plugins::json_file(&roots.claude_installed_plugins()).unwrap_or_default();
    let installs = installed["plugins"][target].as_array();
    let Some(dir) = installs
        .and_then(|a| a.iter().find(|i| i["scope"] == "user").or(a.first()))
        .and_then(|i| i["installPath"].as_str())
    else {
        return Vec::new();
    };
    let dir = Path::new(dir);
    let manifest = plugins::json_file(&dir.join(".claude-plugin/plugin.json")).unwrap_or_default();
    let own = manifest["name"]
        .as_str()
        .filter(|n| valid_name(n))
        .unwrap_or(plugin);
    online_servers(dir)
        .into_iter()
        .map(|(name, url)| (format!("plugin:{own}:{name}"), url))
        .collect()
}

/// The online servers of an installed Antigravity plugin, by the name its `/mcp` menu shows.
pub fn antigravity_servers(roots: &Roots, target: &str) -> Vec<(String, String)> {
    split(target)
        .map(|(plugin, _)| online_servers(&roots.gemini_config().join("plugins").join(plugin)))
        .unwrap_or_default()
}

/// The servers a plugin folder brings that a sign-in could be for: online, and without a header,
/// since that means a key.
fn online_servers(dir: &Path) -> Vec<(String, String)> {
    let file = ["mcp_config.json", ".mcp.json"]
        .iter()
        .find_map(|f| plugins::json_file(&dir.join(f)));
    let doc = file
        .or_else(|| {
            plugins::json_file(&dir.join(".claude-plugin/plugin.json"))
                .map(|mut m| m["mcpServers"].take())
        })
        .unwrap_or_default();
    let Some(map) = doc["mcpServers"].as_object().or(doc.as_object()) else {
        return Vec::new();
    };
    map.iter()
        .filter(|(name, _)| valid_name(name))
        .filter(|(_, e)| {
            !["headers", "http_headers"]
                .iter()
                .any(|k| e[*k].as_object().is_some_and(|h| !h.is_empty()))
        })
        .filter_map(|(name, e)| {
            let url = ["url", "serverUrl", "httpUrl"]
                .iter()
                .find_map(|k| e[*k].as_str())?;
            // `${NAME}` is filled in by the tool, so Central can't know the address.
            (url.starts_with("https://") && !url.contains("${"))
                .then(|| (name.clone(), url.to_string()))
        })
        .collect()
}

/// Where Codex keeps the files of a plugin from its official list, in which `plugins.rs` found it.
fn codex_dir(roots: &Roots, target: &str) -> Option<PathBuf> {
    let (plugin, _) = split(target).filter(|(_, m)| *m == plugins::CODEX)?;
    Some(roots.codex_dir().join(".tmp/plugins/plugins").join(plugin))
}

/// Whether a Codex plugin brings an online server that a sign-in would be for.
pub fn codex_has_server(roots: &Roots, target: &str) -> bool {
    codex_dir(roots, target).is_some_and(|dir| !online_servers(&dir).is_empty())
}

/// The ChatGPT apps a Codex plugin works through.
pub fn codex_apps(roots: &Roots, target: &str) -> Vec<String> {
    codex_dir(roots, target)
        .and_then(|dir| plugins::json_file(&dir.join(".app.json")))
        .and_then(|v| {
            let ids = v["apps"].as_object()?.values();
            Some(
                ids.filter_map(|a| a["id"].as_str().map(str::to_string))
                    .collect(),
            )
        })
        .unwrap_or_default()
}

/// Which of `apps` the owner's ChatGPT account hasn't connected yet, as Codex sees it.
pub fn codex_missing(apps: &[String], cancel: &AtomicBool) -> Result<Vec<String>, String> {
    let answer = ask_codex("app/installed", json!({ "forceRefresh": true }), cancel)?;
    Ok(missing(apps, &answer))
}

fn missing(apps: &[String], installed: &Value) -> Vec<String> {
    let have = installed["apps"].as_array();
    apps.iter()
        .filter(|id| !have.is_some_and(|l| l.iter().any(|a| a["id"] == id.as_str())))
        .cloned()
        .collect()
}

/// Opens ChatGPT's page for each app that isn't connected, one after the other, and waits until
/// Codex sees it. `open` shows a page in the owner's browser.
pub fn connect_codex(
    apps: &[String],
    open: &dyn Fn(&str) -> Result<(), String>,
    wait: Duration,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let about = ask_codex("app/read", json!({ "appIds": apps }), cancel)?;
    let deadline = Instant::now() + wait;
    for id in apps {
        open(&connect_page(&about, id)?)?;
        while codex_missing(std::slice::from_ref(id), cancel)?.contains(id) {
            let next = Instant::now() + LOOK_AGAIN;
            while Instant::now() < next {
                if cancel.load(Ordering::SeqCst) {
                    return Err(STOPPED.into());
                }
                std::thread::sleep(Duration::from_millis(150));
            }
            if Instant::now() > deadline {
                return Err("The app wasn't connected within 5 minutes. Try again.".into());
            }
        }
    }
    Ok(())
}

const STOPPED: &str = "The sign-in was stopped.";

/// The page that connects app `id`, only if it is ChatGPT's own.
fn connect_page(about: &Value, id: &str) -> Result<String, String> {
    about["apps"]
        .as_array()
        .and_then(|l| l.iter().find(|a| a["id"] == id))
        .and_then(|a| a["installUrl"].as_str())
        .filter(|u| u.starts_with("https://chatgpt.com/") && !u.contains(char::is_whitespace))
        .map(str::to_string)
        .ok_or_else(|| {
            "ChatGPT doesn't offer this plugin's app to the account Codex uses.".to_string()
        })
}

/// One question to a short-lived `codex app-server`, as `usage::quota` does. No model request.
fn ask_codex(method: &str, params: Value, cancel: &AtomicBool) -> Result<Value, String> {
    let codex =
        crate::providers::openai::find_codex_program().ok_or("Couldn't find the codex command.")?;
    let mut args = codex.prefix;
    args.push("app-server".into());
    let lines = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "clientInfo": {"name": "central-hub", "version": env!("CARGO_PKG_VERSION")},
            "capabilities": {"experimentalApi": true}}}),
        json!({"jsonrpc": "2.0", "method": "initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": method, "params": params}),
    ];
    let stdin = lines.iter().map(|l| format!("{l}\n")).collect::<String>();
    let cmd = CliCommand {
        program: codex.program,
        args,
        cwd: std::env::temp_dir(),
        stdin: stdin.into_bytes(),
        env_remove: Vec::new(),
        env: Vec::new(),
    };
    let answer = Arc::new(std::sync::Mutex::new(None::<Value>));
    let slot = answer.clone();
    let parse = Box::new(move |line: &str| -> Vec<ProviderEvent> {
        if let Ok(mut v) = serde_json::from_str::<Value>(line)
            && v["id"] == 2
        {
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(v.take());
        }
        Vec::new()
    });
    let limits = Limits {
        idle: ASK,
        grace: Duration::from_secs(2),
        raw_lines: false,
        stderr_lines: false,
    };
    let task = start_interactive_plain(cmd, parse, limits)
        .map_err(|e| format!("Couldn't start Codex: {e}."))?;
    let deadline = Instant::now() + ASK;
    let got = loop {
        if let Some(v) = answer.lock().unwrap_or_else(|e| e.into_inner()).take() {
            break Ok(v);
        }
        if cancel.load(Ordering::SeqCst) {
            break Err(STOPPED.to_string());
        }
        if Instant::now() > deadline {
            break Err("Codex didn't answer in time. Try again.".to_string());
        }
        if let Err(RecvTimeoutError::Disconnected) =
            task.events.recv_timeout(Duration::from_millis(100))
        {
            // It may have answered in its last moment.
            let last = answer.lock().unwrap_or_else(|e| e.into_inner()).take();
            break last.ok_or_else(|| "Codex stopped before it answered.".to_string());
        }
    };
    task.cancel();
    let mut v = got?;
    if let Some(e) = v["error"]["message"].as_str() {
        return Err(format!("Codex couldn't check the plugin's app: {e}"));
    }
    Ok(v["result"].take())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, v: Value) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, v.to_string()).unwrap();
    }

    #[test]
    fn a_claude_plugins_online_servers_get_the_name_its_login_knows() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().into());
        let dir = home.path().join("cache/linear");
        write(
            &roots.claude_installed_plugins(),
            json!({"plugins": {"linear@m": [
                {"scope": "project", "installPath": "nowhere"},
                {"scope": "user", "installPath": dir}]}}),
        );
        let file = dir.join(".mcp.json");
        write(
            &file,
            json!({
                "linear": {"type": "http", "url": "https://mcp.linear.app/mcp"},
                "keyed": {"url": "https://a.dev", "headers": {"Authorization": "x"}},
                "filled": {"url": "https://${HOST}/mcp"},
                "plain": {"url": "http://a.dev"},
                "--flag": {"url": "https://a.dev"},
                "here": {"command": "npx"}}),
        );
        let want = vec![(
            "plugin:linear:linear".to_string(),
            "https://mcp.linear.app/mcp".to_string(),
        )];
        assert_eq!(claude_servers(&roots, "linear@m"), want);
        assert!(claude_servers(&roots, "other@m").is_empty());
        assert!(
            claude_servers(&roots, "linear").is_empty(),
            "a server, not a plugin"
        );
        // The same inside `mcpServers`, and in the plugin's own manifest.
        let one = json!({"mcpServers": {"linear": {"url": "https://mcp.linear.app/mcp"}}});
        write(&file, one.clone());
        assert_eq!(claude_servers(&roots, "linear@m"), want);
        std::fs::remove_file(&file).unwrap();
        let manifest = dir.join(".claude-plugin/plugin.json");
        write(&manifest, one.clone());
        assert_eq!(claude_servers(&roots, "linear@m"), want);
        // The manifest's own name wins over the list's, unless it isn't a plain one.
        let mut named = one;
        named["name"] = json!("Linear");
        write(&manifest, named.clone());
        assert_eq!(
            claude_servers(&roots, "linear@m")[0].0,
            "plugin:Linear:linear"
        );
        named["name"] = json!("--x y");
        write(&manifest, named);
        assert_eq!(claude_servers(&roots, "linear@m"), want);
    }

    #[test]
    fn an_antigravity_plugin_is_found_in_its_own_folder() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().into());
        write(
            &roots.gemini_config().join("plugins/linear/mcp_config.json"),
            json!({"mcpServers": {"linear": {"serverUrl": "https://mcp.linear.app/mcp"}}}),
        );
        let found = antigravity_servers(&roots, "linear@antigravity-plugins-partners");
        assert_eq!(found[0].0, "linear");
        assert!(antigravity_servers(&roots, "../linear@x").is_empty());
    }

    #[test]
    fn codex_apps_are_read_and_the_connected_ones_left_out() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().into());
        write(
            &roots
                .codex_dir()
                .join(".tmp/plugins/plugins/linear/.app.json"),
            json!({"apps": {"linear": {"id": "app_1"}, "more": {"id": "app_2"}}}),
        );
        let apps = codex_apps(&roots, "linear@openai-curated");
        assert_eq!(apps, ["app_1", "app_2"]);
        assert!(codex_apps(&roots, "linear@elsewhere").is_empty());
        write(
            &roots
                .codex_dir()
                .join(".tmp/plugins/plugins/sentry/.mcp.json"),
            json!({"mcpServers": {"sentry": {"url": "https://mcp.sentry.dev/mcp"}}}),
        );
        assert!(codex_apps(&roots, "sentry@openai-curated").is_empty());
        assert!(codex_has_server(&roots, "sentry@openai-curated"));
        assert!(!codex_has_server(&roots, "linear@openai-curated"));
        let installed = json!({"apps": [{"id": "app_1", "callable": true}]});
        assert_eq!(missing(&apps, &installed), ["app_2"]);
        assert_eq!(missing(&apps, &Value::Null), apps);
    }

    #[test]
    fn only_chatgpts_own_page_is_opened() {
        let page =
            |url: &str| connect_page(&json!({"apps": [{"id": "a", "installUrl": url}]}), "a");
        assert!(page("https://chatgpt.com/apps/linear/a").is_ok());
        assert!(page("https://chatgpt.com.evil.dev/a").is_err());
        assert!(page("http://chatgpt.com/a").is_err());
        assert!(connect_page(&json!({"apps": []}), "a").is_err());
    }
}
