//! Discover in the Extensions tab (T-212): browsing the catalogue with what is already installed,
//! searching the open registry, reading pasted text, and newer versions of servers that were added
//! with a fixed one. Adding goes through `suggest::plan_extension`, as from a chat.
//! UI: `src/extensions/DiscoverView.tsx`.

use std::collections::BTreeMap;

use serde::Serialize;
use tauri::{AppHandle, Manager};

use super::ExtensionsState;
use super::catalogue::{Entry, Piece, query_words, rank, server_name};
use super::model::{Change, Extension, Kind, Plan, Tool};
use super::pasted::{self, versioned};
use super::suggest::Suggestions;
use super::writer;

const PAGE: usize = 40;

/// Where an entry is already installed. Mirrors `BrowseItem` in `api.ts`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Installed {
    tool: Tool,
    name: String,
    enabled: bool,
    /// Set when `tool` loads this server from another tool (e.g. Grok from Claude Code).
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<Tool>,
}

#[derive(Debug, Serialize)]
pub struct Item {
    entry: Entry,
    installed: Vec<Installed>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    items: Vec<Item>,
    total: usize,
    fetched_at: Option<u64>,
}

/// A server matches by the name Central gives it, a plugin by its own name. When Grok reads
/// `~/.claude.json`, an active Claude Code MCP server also counts as installed in Grok.
fn installed(entry: &Entry, have: &[Extension], grok_from_claude: bool) -> Vec<Installed> {
    let name = server_name(entry);
    let plugin = entry.options.iter().find_map(|o| o.plugin.as_deref());
    let short = plugin.map(|p| p.split('@').next().unwrap_or(p));
    let mut out: Vec<Installed> = have
        .iter()
        .filter(|e| e.parent.is_none() && e.kind == entry.kind)
        .filter(|e| entry.options.iter().any(|o| o.tools.contains(&e.tool)))
        .filter(|e| match (plugin, short) {
            (Some(full), Some(short)) => {
                let key = e.id.splitn(3, ':').nth(2).unwrap_or("");
                key == full || (e.tool == Tool::Antigravity && key == short)
            }
            _ => e.name.eq_ignore_ascii_case(&name),
        })
        .map(|e| Installed {
            tool: e.tool,
            name: e.name.clone(),
            enabled: e.enabled,
            from: None,
        })
        .collect();
    if grok_from_claude
        && entry.kind == Kind::Mcp
        && entry.options.iter().any(|o| o.tools.contains(&Tool::Grok))
        && !out.iter().any(|i| i.tool == Tool::Grok)
        && let Some(cc) = out
            .iter()
            .find(|i| i.tool == Tool::ClaudeCode && i.enabled)
            .cloned()
    {
        out.push(Installed {
            tool: Tool::Grok,
            name: cc.name,
            enabled: true,
            from: Some(Tool::ClaudeCode),
        });
    }
    out
}

fn items(entries: Vec<Entry>, state: &ExtensionsState) -> Vec<Item> {
    let inv = state.list();
    let grok_installed = inv
        .tools
        .iter()
        .any(|t| t.tool == Tool::Grok && t.installed);
    let grok_from_claude = grok_installed && super::scan::grok_loads_claude_mcps(&state.roots);
    entries
        .into_iter()
        .map(|entry| Item {
            installed: installed(&entry, &inv.extensions, grok_from_claude),
            entry,
        })
        .collect()
}

/// The catalogue narrowed and ordered: by match, or by popularity when nothing is searched.
fn narrow(all: Vec<Entry>, query: &str, kind: Option<Kind>, tool: Option<Tool>) -> Vec<Entry> {
    let mut found: Vec<Entry> = all
        .into_iter()
        .filter(|e| kind.is_none_or(|k| e.kind == k))
        .filter(|e| tool.is_none_or(|t| e.options.iter().any(|o| o.tools.contains(&t))))
        .collect();
    let words = query_words(query);
    if words.is_empty() {
        found.sort_by(|a, b| {
            b.stars
                .cmp(&a.stars)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        return found;
    }
    rank(found, &words, usize::MAX)
}

#[tauri::command]
pub fn browse_extensions(
    app: AppHandle,
    query: String,
    kind: Option<Kind>,
    tool: Option<Tool>,
    offset: usize,
) -> Result<Page, String> {
    let s = app.state::<Suggestions>();
    let found = narrow(s.catalogue.all()?, &query, kind, tool);
    let total = found.len();
    let page = found.into_iter().skip(offset).take(PAGE).collect();
    Ok(Page {
        items: items(page, &app.state::<ExtensionsState>()),
        total,
        fetched_at: s.catalogue.status().fetched_at,
    })
}

#[tauri::command]
pub fn refresh_extension_catalogue(app: AppHandle) -> Result<(), String> {
    app.state::<Suggestions>().catalogue.refresh()
}

/// Sends the words to the open registry: only on the owner's click.
#[tauri::command]
pub fn search_community_extensions(
    app: AppHandle,
    query: String,
    tool: Option<Tool>,
) -> Result<Vec<Item>, String> {
    let s = app.state::<Suggestions>();
    // What the catalogue already shows above isn't listed twice.
    let known = s.catalogue.all().unwrap_or_default();
    let mut found = s.catalogue.community(&query, tool)?;
    found.retain(|e| {
        let name = e.id.trim_start_matches(super::catalogue::COMMUNITY);
        !known
            .iter()
            .any(|k| k.id.trim_start_matches("mcp:") == name)
    });
    Ok(items(found, &app.state::<ExtensionsState>()))
}

#[derive(Debug, Serialize)]
pub struct Pasted {
    entry: Entry,
    values: BTreeMap<String, String>,
    listed: Option<Entry>,
}

/// The package an option installs, without its version.
fn packages(entry: &Entry) -> impl Iterator<Item = (String, String)> {
    entry
        .options
        .iter()
        .flat_map(|o| &o.args)
        .flatten()
        .filter_map(|t| match t.as_slice() {
            [Piece::Text(t)] => versioned(t),
            _ => None,
        })
}

/// The catalogue's own entry for a pasted server: the same address, or the same package.
fn listed(entry: &Entry, all: &[Entry]) -> Option<Entry> {
    let option = entry.options.first()?;
    let texts: Vec<&str> = option
        .args
        .iter()
        .flatten()
        .flatten()
        .filter_map(|p| match p {
            Piece::Text(t) => Some(t.as_str()),
            Piece::Input(_) => None,
        })
        .collect();
    all.iter()
        .find(|e| {
            e.options.iter().any(|o| {
                (o.url.is_some() && o.url == option.url)
                    || (o.plugin.is_some() && o.plugin == option.plugin)
            }) || packages(e).any(|(name, _)| {
                texts
                    .iter()
                    .any(|t| *t == name || versioned(t).is_some_and(|(n, _)| n == name))
            })
        })
        .cloned()
}

#[tauri::command]
pub fn read_pasted_extension(app: AppHandle, text: String) -> Result<Vec<Pasted>, String> {
    let found = pasted::read(&text)?;
    let s = app.state::<Suggestions>();
    let all = s.catalogue.all().unwrap_or_default();
    let entries: Vec<Entry> = found.iter().map(|f| f.entry.clone()).collect();
    s.catalogue.remember(&entries);
    Ok(found
        .into_iter()
        .map(|f| Pasted {
            listed: listed(&f.entry, &all),
            entry: f.entry,
            values: f.values,
        })
        .collect())
}

/// A newer version the catalogue has. Mirrors `ExtensionUpdate` in `api.ts`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Update {
    id: String,
    tool: Tool,
    name: String,
    title: String,
    from: String,
    to: String,
    /// The argument as it is now and as it would be; the plan is made from these.
    #[serde(skip)]
    args: (String, String),
}

/// Whether version `b` comes after `a`: number by number, and a pre-release before its release.
fn newer(a: &str, b: &str) -> bool {
    let key = |v: &str| {
        let v = v
            .trim_start_matches('v')
            .split('+')
            .next()
            .unwrap_or("")
            .to_string();
        let end = v
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(v.len());
        let mut nums: Vec<u64> = v[..end].split('.').filter_map(|p| p.parse().ok()).collect();
        while nums.last() == Some(&0) {
            nums.pop();
        }
        (nums, v[end..].is_empty())
    };
    key(b) > key(a)
}

/// Updates for the servers in `state`, on or off. Only a reviewed catalogue counts: a community or
/// pasted server never gets one.
fn updates(state: &ExtensionsState, all: &[Entry]) -> Vec<Update> {
    let mut known: BTreeMap<String, (String, &Entry)> = BTreeMap::new();
    for e in all {
        for (name, version) in packages(e) {
            known.entry(name).or_insert((version, e));
        }
    }
    let mut out = Vec::new();
    for ext in state.list().extensions {
        if ext.kind != Kind::Mcp || ext.parent.is_some() || !ext.can_remove {
            continue;
        }
        let Ok(stored) = writer::stored_entry(&state.roots, ext.tool, &ext.name) else {
            continue;
        };
        let args = stored["args"].as_array().cloned().unwrap_or_default();
        for arg in args.iter().filter_map(|a| a.as_str()) {
            let Some((name, from)) = versioned(arg) else {
                continue;
            };
            let Some((to, entry)) = known.get(&name) else {
                continue;
            };
            if newer(&from, to) {
                let keep = &arg[..arg.len() - from.len()];
                out.push(Update {
                    id: ext.id.clone(),
                    tool: ext.tool,
                    name: ext.name.clone(),
                    title: entry.title.clone(),
                    args: (arg.to_string(), format!("{keep}{to}")),
                    from,
                    to: to.clone(),
                });
                break;
            }
        }
    }
    out
}

#[tauri::command]
pub fn list_extension_updates(app: AppHandle) -> Result<Vec<Update>, String> {
    let all = app.state::<Suggestions>().catalogue.all()?;
    Ok(updates(&app.state::<ExtensionsState>(), &all))
}

/// The preview of an update. `to` is the version on the owner's button.
#[tauri::command]
pub fn plan_extension_update(app: AppHandle, id: String, to: String) -> Result<Plan, String> {
    let all = app.state::<Suggestions>().catalogue.all()?;
    let state = app.state::<ExtensionsState>();
    let update = updates(&state, &all)
        .into_iter()
        .find(|u| u.id == id && u.to == to)
        .ok_or("That update isn't there any more. Rescan and try again.")?;
    plan_update(&state, &update)
}

fn plan_update(state: &ExtensionsState, u: &Update) -> Result<Plan, String> {
    state.plan(&Change::UpdateMcp {
        id: u.id.clone(),
        from: u.args.0.clone(),
        to: u.args.1.clone(),
    })
}

#[cfg(test)]
#[path = "discover_tests.rs"]
mod tests;
