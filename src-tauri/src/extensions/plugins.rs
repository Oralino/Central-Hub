//! The plugins Claude Code, Codex and Antigravity offer (T-212), read from the official lists each
//! tool already keeps on this PC. Nothing is downloaded here, and `codex plugin list --available`
//! isn't used: it hung for over a minute. Called by `Catalogue` on every search.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::catalogue::{Entry, InstallOption, Runs, Trust, clean_https_url, clean_text};
use super::model::{Kind, Tool};
use super::roots::Roots;

const CLAUDE: &str = "claude-plugins-official";
pub(super) const CODEX: &str = "openai-curated";
const ANTIGRAVITY: [&str; 2] = [
    "antigravity-plugins-official",
    "antigravity-plugins-partners",
];

/// Where the lists are. A missing file is a tool without plugins.
#[derive(Debug, Clone, Default)]
pub struct PluginLists {
    /// Claude Code's `marketplace.json`.
    claude: PathBuf,
    /// The folder of Codex's list, which holds each plugin's own manifest too.
    codex: Option<PathBuf>,
    /// The folder with one folder per Antigravity marketplace.
    antigravity: Option<PathBuf>,
}

/// Only Claude Code's list: what the catalogue's tests use.
impl From<PathBuf> for PluginLists {
    fn from(claude: PathBuf) -> Self {
        Self {
            claude,
            ..Self::default()
        }
    }
}

impl PluginLists {
    pub fn new(roots: &Roots) -> Self {
        Self {
            claude: roots
                .claude_dir()
                .join("plugins/marketplaces")
                .join(CLAUDE)
                .join(".claude-plugin/marketplace.json"),
            codex: Some(roots.codex_dir().join(".tmp/plugins")),
            antigravity: Some(roots.home.join(".gemini/antigravity/cache/marketplaces")),
        }
    }

    pub fn read(&self) -> Vec<Entry> {
        let mut out: Vec<Entry> = items(&self.claude)
            .iter()
            .filter_map(|i| entry(i, i, CLAUDE, Tool::ClaudeCode))
            .collect();
        if let Some(dir) = &self.codex {
            for item in items(&dir.join(".agents/plugins/marketplace.json")) {
                let Some(name) = item["name"].as_str().filter(|n| valid_name(n)) else {
                    continue;
                };
                if item["policy"]["installation"]
                    .as_str()
                    .is_some_and(|p| p != "AVAILABLE")
                {
                    continue;
                }
                let about = json_file(
                    &dir.join("plugins")
                        .join(name)
                        .join(".codex-plugin/plugin.json"),
                )
                .unwrap_or_default();
                out.extend(entry(&item, &about, CODEX, Tool::Codex));
            }
        }
        if let Some(dir) = &self.antigravity {
            for market in ANTIGRAVITY {
                let list = items(&dir.join(market).join("marketplace.json"));
                out.extend(
                    list.iter()
                        .filter_map(|i| entry(i, i, market, Tool::Antigravity)),
                );
            }
        }
        out
    }
}

pub(super) fn json_file(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn items(path: &Path) -> Vec<Value> {
    match json_file(path).map(|mut v| v["plugins"].take()) {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    }
}

/// Letters, digits, dots, dashes and underscores: the name becomes part of a command.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '.'])
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// The command that installs `target`, as shown to the owner. `writer::plan_install` runs it.
pub fn install_command(tool: Tool, target: &str) -> String {
    match tool {
        Tool::Codex => format!("codex plugin add {target}"),
        Tool::Antigravity => format!("agy plugin install {target}"),
        Tool::Grok => "Manage Grok plugins in Grok with /plugins.".into(),
        Tool::ClaudeCode | Tool::ClaudeAi | Tool::Hub => format!("claude plugin install {target}"),
    }
}

/// The one way to install a plugin, for a list entry or a pasted name.
pub fn option(tool: Tool, target: &str) -> InstallOption {
    InstallOption {
        id: "plugin".into(),
        runs: Runs::Plugin,
        sse: false,
        url: None,
        command: None,
        args: Vec::new(),
        env: Vec::new(),
        headers: Vec::new(),
        inputs: Vec::new(),
        version: None,
        plugin: Some(target.into()),
        tools: vec![tool],
        shown: install_command(tool, target),
    }
}

/// `item` is the list's row; `about` holds the texts: the row itself, or Codex's own manifest.
fn entry(item: &Value, about: &Value, market: &str, tool: Tool) -> Option<Entry> {
    let name = item["name"].as_str().filter(|n| valid_name(n))?;
    let text = |v: &Value, max| {
        v.as_str()
            .map(|s| clean_text(s, max))
            .filter(|s| !s.is_empty())
    };
    let look = &about["interface"];
    let target = format!("{name}@{market}");
    Some(Entry {
        id: format!("plugin:{target}"),
        kind: Kind::Plugin,
        title: text(&look["displayName"], 80)
            .or_else(|| text(&about["displayName"], 80))
            .unwrap_or_else(|| name.to_string()),
        description: text(&about["description"], 300)
            .or_else(|| text(&look["shortDescription"], 300))
            .unwrap_or_default(),
        publisher: text(&about["author"]["name"], 80)
            .or_else(|| text(&about["author"], 80))
            .unwrap_or_else(|| format!("{}'s plugin list", tool.label())),
        trust: Trust::Reviewed,
        source_url: about["repository"].as_str().and_then(clean_https_url),
        homepage: about["homepage"].as_str().and_then(clean_https_url),
        stars: 0,
        topics: [&item["category"], &about["category"], &look["category"]]
            .into_iter()
            .find_map(|c| text(c, 40))
            .into_iter()
            .collect(),
        options: vec![option(tool, &target)],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tools_list_gives_plugins_for_that_tool() {
        let d = tempfile::tempdir().unwrap();
        let put = |p: &str, s: &str| {
            let p = d.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, s).unwrap();
        };
        put(
            ".claude/plugins/marketplaces/claude-plugins-official/.claude-plugin/marketplace.json",
            r#"{"plugins":[{"name":"figma","author":{"name":"Figma"}},{"name":"--bad"},{"name":"a b"}]}"#,
        );
        put(
            ".codex/.tmp/plugins/.agents/plugins/marketplace.json",
            r#"{"plugins":[{"name":"linear","policy":{"installation":"AVAILABLE"},"category":"Productivity"},
                {"name":"gone","policy":{"installation":"BLOCKED"}},{"name":"../x"}]}"#,
        );
        put(
            ".codex/.tmp/plugins/plugins/linear/.codex-plugin/plugin.json",
            r#"{"description":"Find issues","author":{"name":"Linear Orbit"},"homepage":"http://no",
                "interface":{"displayName":"Linear"}}"#,
        );
        put(
            ".gemini/antigravity/cache/marketplaces/antigravity-plugins-partners/marketplace.json",
            r#"{"plugins":[{"name":"stripe","displayName":"Stripe","description":"Pay\u202ements"}]}"#,
        );
        let all = PluginLists::new(&Roots::new(d.path().into())).read();
        let shown: Vec<_> = all
            .iter()
            .map(|e| (&*e.title, &*e.options[0].shown, &*e.options[0].tools))
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "figma",
                    "claude plugin install figma@claude-plugins-official",
                    &[Tool::ClaudeCode][..]
                ),
                (
                    "Linear",
                    "codex plugin add linear@openai-curated",
                    &[Tool::Codex][..]
                ),
                (
                    "Stripe",
                    "agy plugin install stripe@antigravity-plugins-partners",
                    &[Tool::Antigravity][..]
                ),
            ]
        );
        assert_eq!(all[1].description, "Find issues");
        assert_eq!(
            (&all[1].homepage, &*all[1].publisher),
            (&None, "Linear Orbit")
        );
        assert_eq!(all[2].description, "Payments");
    }
}
