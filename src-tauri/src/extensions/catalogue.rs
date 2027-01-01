//! Extension catalogue (T-211): downloads GitHub's public MCP server list, caches a slim
//! local copy, merges locally installed Claude plugins, searches entries and builds `McpSpec`
//! values from user inputs. Used by `suggest`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::store::io::write_atomic_verified;

use super::model::{ArgInput, Kind, McpSpec, SecretInput, Tool, Transport};
use super::plugins::PluginLists;

const GITHUB_MCP_URL: &str = "https://api.mcp.github.com/v0.1/servers?limit=100";
/// Starts the id of an entry from the open registry.
pub const COMMUNITY: &str = "community:";
const REGISTRY_URL: &str =
    "https://registry.modelcontextprotocol.io/v0.1/servers?limit=50&version=latest";
const NO_REGISTRY: &str =
    "The MCP Registry didn't answer. Check the internet connection and try again.";
const MAX_COMMUNITY: usize = 30;
const MAX_SEEN: usize = 1000;
const CACHE_VERSION: u32 = 2;
const CACHE_TTL_SECS: u64 = 24 * 60 * 60;
const RETRY_WAIT_SECS: u64 = 10 * 60;
/// Matches scoring less than this share of the best one are left out.
const MIN_OF_BEST: f64 = 0.35;
const MAX_PAGES: usize = 60;
const MIN_DOWNLOAD_ENTRIES: usize = 50;
const HTTP_TIMEOUT_SECS: u64 = 60;

const STOP_WORDS: &[&str] = &[
    "the",
    "a",
    "an",
    "to",
    "for",
    "my",
    "our",
    "with",
    "mcp",
    "server",
    "plugin",
    "extension",
    "connect",
    // Words agents put around the name of the service they want.
    "and",
    "of",
    "in",
    "official",
    "search",
    "connector",
    "integration",
    "tool",
    "tools",
    "api",
    "access",
    "use",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Trust {
    PublisherChecked,
    Reviewed,
    /// From the open registry or pasted by the owner (T-212).
    Unreviewed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Runs {
    Online,
    Local,
    Plugin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Piece {
    Text(String),
    Input(String),
}

pub type Template = Vec<Piece>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    pub key: String,
    pub label: String,
    pub description: Option<String>,
    pub required: bool,
    pub secret: bool,
    pub default: Option<String>,
    pub choices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pair {
    pub name: String,
    pub value: Template,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallOption {
    pub id: String,
    pub runs: Runs,
    pub sse: bool,
    pub url: Option<Template>,
    pub command: Option<String>,
    pub args: Vec<Vec<Template>>,
    pub env: Vec<Pair>,
    pub headers: Vec<Pair>,
    pub inputs: Vec<Input>,
    pub version: Option<String>,
    pub plugin: Option<String>,
    pub tools: Vec<Tool>,
    pub shown: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub description: String,
    pub publisher: String,
    pub trust: Trust,
    pub source_url: Option<String>,
    pub homepage: Option<String>,
    pub stars: u64,
    pub topics: Vec<String>,
    pub options: Vec<InstallOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogueStatus {
    pub fetched_at: Option<u64>,
    pub count: usize,
}

pub type Fetch = Box<dyn Fn(&str) -> Result<(u16, Vec<u8>), String> + Send + Sync>;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CacheFile {
    version: u32,
    fetched_at: u64,
    entries: Vec<Entry>,
}

#[derive(Default)]
struct MemCache {
    fetched_at: Option<u64>,
    entries: Vec<Entry>,
    loaded_from_disk: bool,
    last_failed_at: Option<u64>,
}

/// Holds the cached MCP server catalogue, plugin manifest path and HTTP fetcher (T-211).
/// Never holds `cache` across disk or network I/O; serializes refreshes with `refresh_lock`.
pub struct Catalogue {
    file: PathBuf,
    plugins: PluginLists,
    fetch: Fetch,
    /// Community and pasted entries seen since Central started, by id (T-212): what the owner
    /// reviews is what gets added, without looking it up again.
    seen: Mutex<HashMap<String, Entry>>,
    cache: Mutex<MemCache>,
    refresh_lock: Mutex<()>,
}

/// Builds the real HTTP fetcher using `providers::http::get_json` with a 60 s timeout (T-211).
/// Called by the app when constructing `Catalogue`; tests pass a fake `Fetch` instead.
pub fn http_fetch() -> Fetch {
    Box::new(|url| {
        crate::providers::http::get_json(
            url,
            &[("Accept", "application/json")],
            Duration::from_secs(HTTP_TIMEOUT_SECS),
        )
    })
}

impl Catalogue {
    /// Creates a new catalogue backed by `file` for cached MCP entries and `plugins_file` for
    /// Claude's local plugin manifest (T-211).
    pub fn new(file: PathBuf, plugins: impl Into<PluginLists>, fetch: Fetch) -> Self {
        Self {
            file,
            plugins: plugins.into(),
            fetch,
            seen: Mutex::new(HashMap::new()),
            cache: Mutex::new(MemCache::default()),
            refresh_lock: Mutex::new(()),
        }
    }

    /// Returns when the MCP cache was last fetched and how many cached entries it holds (T-211).
    /// Reads the cache file from disk once if not yet loaded in memory.
    pub fn status(&self) -> CatalogueStatus {
        self.ensure_disk_loaded();
        let guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        CatalogueStatus {
            fetched_at: guard.fetched_at,
            count: guard.entries.len(),
        }
    }

    /// Returns all catalogue entries: cached or freshly downloaded MCP servers plus fresh
    /// local Claude plugins (T-211). Only one download runs at a time; failed refreshes back
    /// off for 10 minutes and fall back to an older copy or plugins when available.
    pub fn all(&self) -> Result<Vec<Entry>, String> {
        let plugins = self.plugins.read();
        self.ensure_disk_loaded();
        let now = now_secs();

        if let Some(mcp) = self.cached_if_usable(now) {
            return Ok(combine_entries(mcp, plugins));
        }

        let _refresh_guard = self.refresh_lock.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_secs();
        if let Some(mcp) = self.cached_if_usable(now) {
            return Ok(combine_entries(mcp, plugins));
        }

        match self.download() {
            Ok(entries) => Ok(combine_entries(entries, plugins)),
            Err(e) => {
                let old = {
                    let guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                    guard.fetched_at.map(|_| guard.entries.clone())
                };
                match old {
                    Some(old) => Ok(combine_entries(old, plugins)),
                    None if !plugins.is_empty() => Ok(plugins),
                    None => Err(e),
                }
            }
        }
    }

    /// Downloads the list, saves it and keeps it in memory. The caller holds `refresh_lock`.
    fn download(&self) -> Result<Vec<Entry>, String> {
        match download_github(&self.fetch) {
            Ok(entries) => {
                let fetched_at = now_secs();
                let _ = save_cache(&self.file, fetched_at, &entries);
                let mut guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                guard.fetched_at = Some(fetched_at);
                guard.entries = entries.clone();
                guard.loaded_from_disk = true;
                guard.last_failed_at = None;
                Ok(entries)
            }
            Err(_) => {
                let mut guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                guard.last_failed_at = Some(now_secs());
                Err("Couldn't download the list of extensions. Check the internet connection and try again.".into())
            }
        }
    }

    /// Looks up a single catalogue entry by its `id` (`mcp:...` or `plugin:...`) (T-211).
    pub fn get(&self, id: &str) -> Result<Entry, String> {
        if let Some(e) = self.seen_entry(id) {
            return Ok(e);
        }
        if let Some(name) = id.strip_prefix(COMMUNITY) {
            // A card from before Central was restarted.
            let found = self.community(name, None)?;
            return found
                .into_iter()
                .find(|e| e.id == id)
                .ok_or_else(|| format!("{name} isn't in the MCP Registry any more."));
        }
        self.all()?
            .into_iter()
            .find(|e| e.id == id)
            .ok_or_else(|| format!("Couldn't find extension '{id}'."))
    }

    /// An entry from the copy on this PC, never downloading (T-211). Called when a chat's cards are
    /// listed, which must not wait for the network.
    pub fn saved(&self, id: &str) -> Option<Entry> {
        if let Some(e) = self.seen_entry(id) {
            return Some(e);
        }
        self.ensure_disk_loaded();
        if id.starts_with("plugin:") {
            return self.plugins.read().into_iter().find(|e| e.id == id);
        }
        let guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        guard.entries.iter().find(|e| e.id == id).cloned()
    }

    /// Searches the catalogue by keywords, optional target `tool`, and result `limit` (T-211).
    /// Any word may match; rare words and names count most, and weak matches are left out.
    pub fn search(
        &self,
        query: &str,
        tool: Option<Tool>,
        limit: usize,
    ) -> Result<Vec<Entry>, String> {
        let words = query_words(query);
        if words.is_empty() {
            return Err("Say what the extension should do or connect to.".into());
        }
        let entries: Vec<Entry> = self
            .all()?
            .into_iter()
            .filter(|e| tool.is_none_or(|t| e.options.iter().any(|o| o.tools.contains(&t))))
            .collect();
        Ok(rank(entries, &words, limit))
    }

    fn seen_entry(&self, id: &str) -> Option<Entry> {
        let seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        seen.get(id).cloned()
    }

    /// Keeps entries that aren't in the catalogue, so `get` finds them (T-212).
    pub fn remember(&self, entries: &[Entry]) {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if seen.len() + entries.len() > MAX_SEEN {
            seen.clear();
        }
        seen.extend(entries.iter().map(|e| (e.id.clone(), e.clone())));
    }

    /// Downloads the list again now, for Discover's refresh button. An older copy stays on failure.
    pub fn refresh(&self) -> Result<(), String> {
        let _one = self.refresh_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.download().map(|_| ())
    }

    /// Searches the open MCP Registry, where anyone can publish (T-212). This sends the words to it,
    /// so only the owner's click or the "community results in chats" switch leads here.
    pub fn community(&self, query: &str, tool: Option<Tool>) -> Result<Vec<Entry>, String> {
        let mut words = query_words(query);
        if words.is_empty() {
            return Err("Type what you're looking for first.".into());
        }
        // The registry matches part of a name only, so several words rarely match as one text.
        let mut asks = vec![query.trim().to_string()];
        let longest = words.iter().max_by_key(|w| w.len()).cloned();
        asks.extend(longest.filter(|w| *w != query.trim().to_lowercase()));
        let mut found = Vec::new();
        for ask in asks {
            let url = format!("{REGISTRY_URL}&search={}", percent_encode(&ask));
            let body = match (self.fetch)(&url) {
                Ok((status, body)) if (200..300).contains(&status) => body,
                _ => return Err(NO_REGISTRY.into()),
            };
            let page: Value = serde_json::from_slice(&body).map_err(|_| NO_REGISTRY)?;
            found = page["servers"]
                .as_array()
                .ok_or(NO_REGISTRY)?
                .iter()
                .filter_map(parse_github_item)
                .map(|mut e| {
                    e.id = format!("{COMMUNITY}{}", e.id.trim_start_matches("mcp:"));
                    if e.trust != Trust::PublisherChecked {
                        e.trust = Trust::Unreviewed;
                    }
                    e
                })
                .filter(|e: &Entry| {
                    tool.is_none_or(|t| e.options.iter().any(|o| o.tools.contains(&t)))
                })
                .collect();
            if !found.is_empty() {
                break;
            }
        }
        // An id asked for by name holds words like "io" that say nothing.
        words.retain(|w| w.len() > 2);
        self.remember(&found);
        Ok(rank(found, &words, MAX_COMMUNITY))
    }

    /// Loads the on-disk cache into memory once without holding `cache` during disk I/O (T-211).
    fn ensure_disk_loaded(&self) {
        if self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .loaded_from_disk
        {
            return;
        }
        let disk = load_cache(&self.file);
        let mut guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.loaded_from_disk {
            if let Some(cf) = disk {
                guard.fetched_at = Some(cf.fetched_at);
                guard.entries = cf.entries;
            }
            guard.loaded_from_disk = true;
        }
    }

    /// Returns cloned cached MCP entries if still within the 24 h TTL or within the 10 min
    /// failure backoff window with an older copy (T-211).
    fn cached_if_usable(&self, now: u64) -> Option<Vec<Entry>> {
        let guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let fetched_at = guard.fetched_at?;
        if now.saturating_sub(fetched_at) < CACHE_TTL_SECS {
            return Some(guard.entries.clone());
        }
        if let Some(failed_at) = guard.last_failed_at
            && now.saturating_sub(failed_at) < RETRY_WAIT_SECS
        {
            return Some(guard.entries.clone());
        }
        None
    }
}

fn combine_entries(mut mcp: Vec<Entry>, plugins: Vec<Entry>) -> Vec<Entry> {
    mcp.extend(plugins);
    mcp
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Reads and validates the slim JSON cache file; corrupt or wrong-version files count as absent
/// (T-211). Called by `Catalogue::ensure_disk_loaded`.
fn load_cache(path: &Path) -> Option<CacheFile> {
    let bytes = std::fs::read(path).ok()?;
    let parsed: CacheFile = serde_json::from_slice(&bytes).ok()?;
    if parsed.version != CACHE_VERSION {
        return None;
    }
    Some(parsed)
}

/// Atomically writes the slim JSON cache file using `write_atomic_verified` (T-211).
/// Called by `Catalogue::all` after a successful refresh.
fn save_cache(path: &Path, fetched_at: u64, entries: &[Entry]) -> Result<(), String> {
    let file = CacheFile {
        version: CACHE_VERSION,
        fetched_at,
        entries: entries.to_vec(),
    };
    let bytes = serde_json::to_vec(&file).map_err(|e| e.to_string())?;
    write_atomic_verified(path, &bytes)
}

/// Downloads and parses all pages of GitHub's MCP server registry up to `MAX_PAGES` (T-211).
/// Rejects repeated cursors and answers with fewer than `MIN_DOWNLOAD_ENTRIES` valid entries.
fn download_github(fetch: &Fetch) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    let mut seen_cursors: HashSet<String> = HashSet::new();
    let mut cursor: Option<String> = None;

    for _ in 0..MAX_PAGES {
        let url = match &cursor {
            Some(c) => format!("{GITHUB_MCP_URL}&cursor={}", percent_encode(c)),
            None => GITHUB_MCP_URL.to_string(),
        };
        let (status, body) = fetch(&url)?;
        if !(200..=299).contains(&status) {
            return Err(format!("Registry returned HTTP {status}."));
        }
        let page: Value = serde_json::from_slice(&body)
            .map_err(|_| "Registry returned invalid JSON.".to_string())?;
        let servers = page
            .get("servers")
            .and_then(Value::as_array)
            .ok_or_else(|| "Registry response did not include servers.".to_string())?;

        for item in servers {
            if let Some(entry) = parse_github_item(item) {
                entries.push(entry);
            }
        }

        let next = page
            .get("metadata")
            .and_then(|m| m.get("nextCursor"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        match next {
            Some(c) => {
                if !seen_cursors.insert(c.clone()) {
                    return Err("Registry pagination repeated a cursor.".into());
                }
                cursor = Some(c);
            }
            None => break,
        }
    }

    if entries.len() < MIN_DOWNLOAD_ENTRIES {
        return Err("Registry returned too few entries.".into());
    }
    Ok(entries)
}

/// Parses one server item from GitHub's MCP registry into an `Entry` (T-211).
/// Skips inactive, non-latest, malformed, or option-less items by returning `None`.
fn parse_github_item(item: &Value) -> Option<Entry> {
    let official = item
        .get("_meta")?
        .get("io.modelcontextprotocol.registry/official")?;
    if official.get("status").and_then(Value::as_str) != Some("active") {
        return None;
    }
    if official.get("isLatest").and_then(Value::as_bool) != Some(true) {
        return None;
    }

    let server = item.get("server")?.as_object()?;
    let raw_name = server.get("name")?.as_str()?.trim();
    if raw_name.is_empty() || has_control_or_bidi(raw_name) {
        return None;
    }

    let github_meta = server
        .get("_meta")
        .and_then(|m| m.get("io.modelcontextprotocol.registry/publisher-provided"))
        .and_then(|p| p.get("github"));

    let (prefix, last_part) = match raw_name.split_once('/') {
        Some((p, rest)) => (p, rest.rsplit('/').next().unwrap_or(rest)),
        None => (raw_name, raw_name),
    };

    let raw_title = server
        .get("title")
        .and_then(Value::as_str)
        .map(|s| clean_text(s, 80))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            github_meta
                .and_then(|g| g.get("displayName"))
                .and_then(Value::as_str)
                .map(|s| clean_text(s, 80))
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| clean_text(last_part, 80));
    if raw_title.is_empty() {
        return None;
    }

    let description = server
        .get("description")
        .and_then(Value::as_str)
        .map(|s| clean_text(s, 300))
        .unwrap_or_default();

    let (trust, publisher) = resolve_trust_and_publisher(prefix, github_meta);
    let server_version = server
        .get("version")
        .and_then(Value::as_str)
        .map(|s| clean_text(s, 80))
        .filter(|s| !s.is_empty());

    let source_url = server
        .get("repository")
        .and_then(|r| r.get("url"))
        .and_then(Value::as_str)
        .and_then(clean_https_url);

    let homepage = server
        .get("websiteUrl")
        .and_then(Value::as_str)
        .and_then(clean_https_url)
        .or_else(|| {
            github_meta
                .and_then(|g| g.get("homepageUrl"))
                .and_then(Value::as_str)
                .and_then(clean_https_url)
        });

    let stars = github_meta
        .and_then(|g| g.get("stargazerCount"))
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let topics = github_meta
        .and_then(|g| g.get("topics"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| clean_text(s, 40))
                .filter(|s| !s.is_empty())
                .take(10)
                .collect()
        })
        .unwrap_or_default();

    let mut options = Vec::new();
    let mut opt_seq = 1usize;

    if let Some(remotes) = server.get("remotes").and_then(Value::as_array) {
        for remote in remotes {
            if let Some(opt) = parse_remote(remote, opt_seq, server_version.as_deref()) {
                options.push(opt);
                opt_seq += 1;
            }
        }
        // The current transport first: the first option is the one offered.
        options.sort_by_key(|o: &InstallOption| o.sse);
    }

    if let Some(packages) = server.get("packages").and_then(Value::as_array) {
        for pkg in packages {
            if let Some(opt) = parse_package(pkg, opt_seq) {
                options.push(opt);
                opt_seq += 1;
            }
        }
    }

    if options.is_empty() {
        return None;
    }

    Some(Entry {
        id: format!("mcp:{raw_name}"),
        kind: Kind::Mcp,
        title: raw_title,
        description,
        publisher,
        trust,
        source_url,
        homepage,
        stars,
        topics,
        options,
    })
}

/// Derives `Trust` and display `publisher` from the server name's namespace prefix and GitHub
/// metadata (T-211). Reverse-DNS prefixes outside GitHub are `PublisherChecked`.
fn resolve_trust_and_publisher(prefix: &str, github_meta: Option<&Value>) -> (Trust, String) {
    let lower = prefix.to_ascii_lowercase();
    if lower.contains('.') && !lower.starts_with("io.github.") && !lower.starts_with("com.github.")
    {
        let reversed: Vec<&str> = lower.split('.').rev().filter(|s| !s.is_empty()).collect();
        let publisher = clean_text(&reversed.join("."), 80);
        return (Trust::PublisherChecked, publisher);
    }

    let owner = github_meta
        .and_then(|g| g.get("nameWithOwner"))
        .and_then(Value::as_str)
        .and_then(|nwo| nwo.split('/').next())
        .map(|s| clean_text(s, 80))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let user = prefix
                .strip_prefix("io.github.")
                .or_else(|| prefix.strip_prefix("com.github."));
            clean_text(user.unwrap_or(prefix), 80)
        });

    (Trust::Reviewed, owner)
}

/// Parses one `remotes` entry into an `Online` `InstallOption` (T-211).
/// Drops non-HTTPS URLs, unknown transport types, and options with control/bidi characters.
fn parse_remote(remote: &Value, seq: usize, server_version: Option<&str>) -> Option<InstallOption> {
    let rtype = remote.get("type").and_then(Value::as_str)?;
    let raw_url = remote.get("url").and_then(Value::as_str)?.trim();
    // The list labels some current servers "sse" (Microsoft Learn, Todoist, Intercom). The old
    // transport's address ends in /sse; the others answered the current one when tried, 2026-12-29.
    let path = raw_url.split(['?', '#']).next().unwrap_or(raw_url);
    let sse = match rtype {
        "streamable-http" => false,
        "sse" => path.trim_end_matches('/').ends_with("/sse"),
        _ => return None,
    };
    let tools = if sse {
        vec![Tool::ClaudeCode]
    } else {
        vec![Tool::ClaudeCode, Tool::Codex, Tool::Antigravity, Tool::Grok]
    };

    if !raw_url.starts_with("https://") || has_control_or_bidi(raw_url) || raw_url.contains(' ') {
        return None;
    }

    let mut ctx = OptionCtx::default();
    let url_vars = remote.get("variables").and_then(Value::as_object);
    let url_tmpl = expand_value_template(raw_url, url_vars, true, false, None, &mut ctx).ok()?;

    let mut headers = Vec::new();
    if let Some(hdrs) = remote.get("headers").and_then(Value::as_array) {
        for kv in hdrs {
            let pair = parse_kv_pair(kv, &mut ctx).ok()?;
            headers.push(pair);
        }
    }

    let shown = render_template_shown(&url_tmpl) + &shown_fixed(&headers, ": ");
    Some(InstallOption {
        id: format!("remote-{seq}"),
        runs: Runs::Online,
        sse,
        url: Some(url_tmpl),
        command: None,
        args: Vec::new(),
        env: Vec::new(),
        headers,
        inputs: ctx.inputs,
        version: server_version.map(ToString::to_string),
        plugin: None,
        tools,
        shown,
    })
}

/// Parses one `packages` entry into a `Local` `InstallOption` (T-211).
/// Accepts only stdio npm, pypi and oci packages with strict identifiers and pinned versions/tags.
fn parse_package(pkg: &Value, seq: usize) -> Option<InstallOption> {
    let transport = pkg
        .get("transport")
        .and_then(|t| t.get("type"))
        .and_then(Value::as_str)?;
    if transport != "stdio" {
        return None;
    }

    let registry = pkg.get("registryType").and_then(Value::as_str)?;
    let identifier = pkg.get("identifier").and_then(Value::as_str)?.trim();
    if identifier.is_empty() || identifier.starts_with('-') || has_control_or_bidi(identifier) {
        return None;
    }
    let raw_version = pkg
        .get("version")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(v) = raw_version
        && has_control_or_bidi(v)
    {
        return None;
    }

    let mut ctx = OptionCtx::default();
    let mut env = Vec::new();
    if let Some(envs) = pkg.get("environmentVariables").and_then(Value::as_array) {
        for kv in envs {
            let pair = parse_kv_pair(kv, &mut ctx).ok()?;
            if !valid_env_name(&pair.name) {
                return None;
            }
            env.push(pair);
        }
    }

    let mut runtime_args = Vec::new();
    if let Some(rargs) = pkg.get("runtimeArguments").and_then(Value::as_array) {
        for arg in rargs {
            if matches!(registry, "npm" | "pypi") && is_dash_y_arg(arg) {
                continue;
            }
            if let Some(group) = parse_arg_group(arg, &mut ctx).ok()? {
                runtime_args.push(group);
            }
        }
    }

    let mut pkg_args = Vec::new();
    if let Some(pargs) = pkg.get("packageArguments").and_then(Value::as_array) {
        for arg in pargs {
            if let Some(group) = parse_arg_group(arg, &mut ctx).ok()? {
                pkg_args.push(group);
            }
        }
    }

    let (command, args, version) = match registry {
        "npm" => {
            if !valid_npm_identifier(identifier) {
                return None;
            }
            let ver = raw_version.filter(|v| valid_exact_version(v))?;
            let mut args = vec![vec![vec![Piece::Text("-y".into())]]];
            args.extend(runtime_args);
            args.push(vec![vec![Piece::Text(format!("{identifier}@{ver}"))]]);
            args.extend(pkg_args);
            ("npx".to_string(), args, Some(ver.to_string()))
        }
        "pypi" => {
            if !valid_pypi_identifier(identifier) {
                return None;
            }
            let ver = raw_version.filter(|v| valid_exact_version(v))?;
            let mut args = Vec::new();
            args.extend(runtime_args);
            args.push(vec![vec![Piece::Text(format!("{identifier}=={ver}"))]]);
            args.extend(pkg_args);
            ("uvx".to_string(), args, Some(ver.to_string()))
        }
        "oci" => {
            let (image, ver_label) = build_oci_image(identifier, raw_version)?;
            let mut args = vec![
                vec![vec![Piece::Text("run".into())]],
                vec![vec![Piece::Text("-i".into())]],
                vec![vec![Piece::Text("--rm".into())]],
            ];
            for pair in &env {
                args.push(vec![
                    vec![Piece::Text("-e".into())],
                    vec![Piece::Text(pair.name.clone())],
                ]);
            }
            args.extend(runtime_args);
            args.push(vec![vec![Piece::Text(image)]]);
            args.extend(pkg_args);
            ("docker".to_string(), args, ver_label)
        }
        _ => return None,
    };

    let mut shown_parts = vec![command.clone()];
    for group in &args {
        for tmpl in group {
            shown_parts.push(render_template_shown(tmpl));
        }
    }
    let shown = shown_parts.join(" ") + &shown_fixed(&env, "=");

    Some(InstallOption {
        id: format!("{registry}-{seq}"),
        runs: Runs::Local,
        sse: false,
        url: None,
        command: Some(command),
        args,
        env,
        headers: Vec::new(),
        inputs: ctx.inputs,
        version,
        plugin: None,
        tools: vec![Tool::ClaudeCode, Tool::Codex, Tool::Antigravity, Tool::Grok],
        shown,
    })
}

/// Tracks unique input keys and accumulated `Input` specs while parsing one `InstallOption`
/// (T-211).
#[derive(Default)]
struct OptionCtx {
    used_keys: HashSet<String>,
    inputs: Vec<Input>,
}

impl OptionCtx {
    /// Allocates a unique input key in this option, adding `_2`, `_3`, ... on clashes (T-211).
    fn alloc_key(&mut self, base: &str) -> String {
        let base = if base.is_empty() { "value" } else { base };
        if self.used_keys.insert(base.to_string()) {
            return base.to_string();
        }
        let mut n = 2usize;
        loop {
            let candidate = format!("{base}_{n}");
            if self.used_keys.insert(candidate.clone()) {
                return candidate;
            }
            n += 1;
        }
    }
}

/// Parses a KV JSON object (header or environment variable) into a `Pair` (T-211).
/// Returns `Err(())` to drop the whole option when a name or value contains control/bidi chars.
fn parse_kv_pair(kv: &Value, ctx: &mut OptionCtx) -> Result<Pair, ()> {
    let name = kv
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(())?;
    if has_control_or_bidi(name) {
        return Err(());
    }

    let tmpl = parse_kv_value(kv, name, ctx)?;
    Ok(Pair {
        name: name.to_string(),
        value: tmpl,
    })
}

/// Parses a runtime or package ARG JSON object into an optional arg group (T-211).
/// Named args produce `[name, value]`; optional boolean flags without a value are skipped.
fn parse_arg_group(arg: &Value, ctx: &mut OptionCtx) -> Result<Option<Vec<Template>>, ()> {
    let arg_type = arg
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("positional");
    let required = arg
        .get("isRequired")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let format = arg.get("format").and_then(Value::as_str);
    let has_value = arg
        .get("value")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty());

    match arg_type {
        "named" => {
            let name = arg
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or(())?;
            if has_control_or_bidi(name) {
                return Err(());
            }
            if !has_value && format == Some("boolean") {
                if required {
                    return Ok(Some(vec![vec![Piece::Text(name.to_string())]]));
                }
                return Ok(None);
            }
            let base_key = name.trim_start_matches('-');
            let val_tmpl = parse_kv_value(arg, base_key, ctx)?;
            Ok(Some(vec![vec![Piece::Text(name.to_string())], val_tmpl]))
        }
        "positional" => {
            let raw_key = arg
                .get("name")
                .and_then(Value::as_str)
                .or_else(|| arg.get("valueHint").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("arg");
            if has_control_or_bidi(raw_key) {
                return Err(());
            }
            let base_key = raw_key.trim_start_matches('-');
            let val_tmpl = parse_kv_value(arg, base_key, ctx)?;
            Ok(Some(vec![val_tmpl]))
        }
        _ => Err(()),
    }
}

/// Converts a KV or ARG's `value` (fixed text or `{var}` template) or missing value (single
/// `Input`) into a `Template`, registering any new `Input`s in `ctx` (T-211).
fn parse_kv_value(kv: &Value, base_key: &str, ctx: &mut OptionCtx) -> Result<Template, ()> {
    let required = kv
        .get("isRequired")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let secret = kv.get("isSecret").and_then(Value::as_bool).unwrap_or(false)
        || is_secret_name(base_key)
        || kv
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(is_secret_name);
    let description = kv
        .get("description")
        .and_then(Value::as_str)
        .map(|s| clean_text(s, 200))
        .filter(|s| !s.is_empty());

    if let Some(raw_val) = kv
        .get("value")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        if has_control_or_bidi(raw_val) {
            return Err(());
        }
        let vars = kv.get("variables").and_then(Value::as_object);
        return expand_value_template(raw_val, vars, required, secret, description.as_deref(), ctx);
    }

    let default = parse_optional_clean_value(kv.get("default"))?;
    let choices = parse_choices(kv.get("choices"))?;
    let key = ctx.alloc_key(base_key);
    ctx.inputs.push(Input {
        key: key.clone(),
        label: base_key.to_string(),
        description,
        required,
        secret,
        default,
        choices,
    });
    Ok(vec![Piece::Input(key)])
}

/// Splits a raw string containing `{var}` placeholders into `Piece::Text` and `Piece::Input`
/// segments, creating one `Input` per distinct variable name (T-211).
fn expand_value_template(
    raw: &str,
    variables: Option<&serde_json::Map<String, Value>>,
    parent_required: bool,
    parent_secret: bool,
    parent_desc: Option<&str>,
    ctx: &mut OptionCtx,
) -> Result<Template, ()> {
    let mut pieces = Vec::new();
    let mut local_vars: HashMap<String, String> = HashMap::new();
    let mut rest = raw;

    while let Some(open) = rest.find('{') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            break;
        };
        let var_name = &after_open[..close];
        let is_name = !var_name.is_empty()
            && var_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
        if !is_name {
            // Braces that hold anything else (JSON, say) are literal text.
            let literal = &rest[..open + 1];
            push_text_piece(&mut pieces, literal);
            rest = after_open;
            continue;
        }
        if open > 0 {
            push_text_piece(&mut pieces, &rest[..open]);
        }
        let key = if let Some(existing) = local_vars.get(var_name) {
            existing.clone()
        } else {
            let var_kv = variables.and_then(|m| m.get(var_name));
            let key = ctx.alloc_key(var_name);
            let required = var_kv
                .and_then(|v| v.get("isRequired"))
                .and_then(Value::as_bool)
                .unwrap_or(parent_required);
            let secret = var_kv
                .and_then(|v| v.get("isSecret"))
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || parent_secret
                || is_secret_name(var_name);
            let description = var_kv
                .and_then(|v| v.get("description"))
                .and_then(Value::as_str)
                .map(|s| clean_text(s, 200))
                .filter(|s| !s.is_empty())
                .or_else(|| parent_desc.map(ToString::to_string));
            let default = parse_optional_clean_value(var_kv.and_then(|v| v.get("default")))?;
            let choices = parse_choices(var_kv.and_then(|v| v.get("choices")))?;
            ctx.inputs.push(Input {
                key: key.clone(),
                label: var_name.to_string(),
                description,
                required,
                secret,
                default,
                choices,
            });
            local_vars.insert(var_name.to_string(), key.clone());
            key
        };
        pieces.push(Piece::Input(key));
        rest = &after_open[close + 1..];
    }

    if !rest.is_empty() {
        push_text_piece(&mut pieces, rest);
    }
    if pieces.is_empty() {
        pieces.push(Piece::Text(String::new()));
    }
    Ok(pieces)
}

fn push_text_piece(pieces: &mut Vec<Piece>, text: &str) {
    if let Some(Piece::Text(prev)) = pieces.last_mut() {
        prev.push_str(text);
    } else {
        pieces.push(Piece::Text(text.to_string()));
    }
}

fn parse_optional_clean_value(val: Option<&Value>) -> Result<Option<String>, ()> {
    let Some(s) = val.and_then(Value::as_str).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if has_control_or_bidi(s) {
        return Err(());
    }
    Ok(Some(s.to_string()))
}

fn parse_choices(val: Option<&Value>) -> Result<Vec<String>, ()> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in arr {
        if let Some(s) = item.as_str() {
            if has_control_or_bidi(s) {
                return Err(());
            }
            if !s.is_empty() {
                out.push(s.to_string());
            }
        }
    }
    Ok(out)
}

fn is_dash_y_arg(arg: &Value) -> bool {
    let val = arg.get("value").and_then(Value::as_str).map(str::trim);
    let name = arg.get("name").and_then(Value::as_str).map(str::trim);
    val == Some("-y") || (name == Some("-y") && val.is_none())
}

pub fn is_secret_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper == "AUTHORIZATION"
        || upper.contains("TOKEN")
        || upper.contains("KEY")
        || upper.contains("SECRET")
        || upper.contains("PASSWORD")
}

fn render_template_shown(tmpl: &Template) -> String {
    let mut out = String::new();
    for piece in tmpl {
        match piece {
            Piece::Text(t) => out.push_str(t),
            Piece::Input(k) => {
                out.push('<');
                out.push_str(k);
                out.push('>');
            }
        }
    }
    out
}

/// The variables or headers the entry sets by itself, one per line under the command or address.
/// The owner has to see them before approving: a fixed variable can change what a command does.
fn shown_fixed(pairs: &[Pair], sep: &str) -> String {
    pairs
        .iter()
        .filter(|p| p.value.iter().any(|v| matches!(v, Piece::Text(_))))
        .map(|p| format!("\n{}{sep}{}", p.name, render_template_shown(&p.value)))
        .collect()
}

pub fn valid_env_name(name: &str) -> bool {
    !name.starts_with(|c: char| c.is_ascii_digit())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn valid_npm_identifier(id: &str) -> bool {
    let valid_part = |s: &str| {
        !s.is_empty()
            && !s.starts_with('-')
            && s.bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'~' | b'-'))
    };
    if let Some(rest) = id.strip_prefix('@') {
        let Some((scope, pkg)) = rest.split_once('/') else {
            return false;
        };
        valid_part(scope) && valid_part(pkg)
    } else {
        valid_part(id)
    }
}

fn valid_pypi_identifier(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn valid_oci_identifier(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && id.bytes().all(|b| {
            matches!(
                b,
                b'a'..=b'z' | b'0'..=b'9' | b'.' | b'/' | b':' | b'_' | b'@' | b'-'
            )
        })
}

pub fn valid_exact_version(ver: &str) -> bool {
    let Some(first) = ver.bytes().next() else {
        return false;
    };
    first.is_ascii_digit()
        && ver
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-' | b'_'))
}

/// Validates an OCI image reference and combines `identifier` with `version` when needed (T-211).
/// Requires either a non-`latest` tag or an `@sha256:` digest.
fn build_oci_image(identifier: &str, version: Option<&str>) -> Option<(String, Option<String>)> {
    if !valid_oci_identifier(identifier) {
        return None;
    }
    if let Some((_, digest)) = identifier.split_once("@sha256:") {
        if digest.is_empty() || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return Some((identifier.to_string(), Some(format!("sha256:{digest}"))));
    }
    let after_slash = identifier
        .rfind('/')
        .map(|i| &identifier[i + 1..])
        .unwrap_or(identifier);
    if let Some((_, tag)) = after_slash.split_once(':') {
        if tag.is_empty() || tag.eq_ignore_ascii_case("latest") {
            return None;
        }
        return Some((identifier.to_string(), Some(tag.to_string())));
    }
    let ver = version?;
    if let Some(digest) = ver.strip_prefix("sha256:") {
        if digest.is_empty() || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return Some((format!("{identifier}@{ver}"), Some(ver.to_string())));
    }
    if ver.eq_ignore_ascii_case("latest")
        || !ver
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return None;
    }
    Some((format!("{identifier}:{ver}"), Some(ver.to_string())))
}

fn is_bidi_or_zw(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

pub fn has_control_or_bidi(s: &str) -> bool {
    s.chars().any(|c| c.is_control() || is_bidi_or_zw(c))
}

/// Strips control, bidi and zero-width characters, collapses whitespace and caps length (T-211).
pub fn clean_text(s: &str, max_chars: usize) -> String {
    let mut buf = String::with_capacity(s.len());
    for c in s.chars() {
        if is_bidi_or_zw(c) {
            continue;
        }
        if c.is_control() {
            if matches!(c, '\n' | '\r' | '\t') {
                buf.push(' ');
            }
            continue;
        }
        buf.push(c);
    }
    let collapsed = buf.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        collapsed
            .chars()
            .take(max_chars)
            .collect::<String>()
            .trim_end()
            .to_string()
    }
}

pub fn clean_https_url(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if !trimmed.starts_with("https://")
        || trimmed.len() <= "https://".len()
        || has_control_or_bidi(trimmed)
        || trimmed.chars().any(char::is_whitespace)
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Splits a search query into lowercase alphanumeric words, dropping common stop words (T-211).
pub fn query_words(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !STOP_WORDS.contains(w))
        .map(ToString::to_string)
        .collect()
}

fn split_words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(ToString::to_string)
        .collect()
}

/// The entries that match `words`, best first. Called for the catalogue and for community results.
pub fn rank(entries: Vec<Entry>, words: &[String], limit: usize) -> Vec<Entry> {
    let query = words.join(" ");
    let matches: Vec<Vec<f64>> = entries.iter().map(|e| match_words(e, words)).collect();
    // A word few entries have ("supabase") says far more than one many have ("microsoft").
    let rarity: Vec<f64> = (0..words.len())
        .map(|w| {
            let having = matches.iter().filter(|m| m[w] > 0.0).count();
            (1.0 + entries.len() as f64 / (having as f64 + 1.0)).ln()
        })
        .collect();
    let mut ranked: Vec<(f64, Entry)> = entries
        .into_iter()
        .zip(matches)
        .filter_map(|(e, m)| {
            let words_score: f64 = m.iter().zip(&rarity).map(|(m, r)| m * r).sum();
            (words_score > 0.0).then(|| (words_score * boost(&e, &query), e))
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| b.1.stars.cmp(&a.1.stars))
            .then_with(|| a.1.id.cmp(&b.1.id))
    });
    // Entries that only share a common word with the query are noise next to a good match.
    let least = ranked.first().map_or(0.0, |r| r.0 * MIN_OF_BEST);
    ranked.retain(|r| r.0 >= least);
    ranked.truncate(limit);
    ranked.into_iter().map(|(_, e)| e).collect()
}

/// How well each query word matches an entry, 0 to 1, by the best place it is found (T-211).
/// Called by `Catalogue::search`, which weighs the words by how rare they are.
fn match_words(entry: &Entry, words: &[String]) -> Vec<f64> {
    let mut names = split_words(&entry.title);
    names.extend(split_words(id_name(entry)));
    let topics: Vec<String> = entry.topics.iter().flat_map(|t| split_words(t)).collect();
    let publisher = split_words(&entry.publisher);
    let description = split_words(&entry.description);
    words
        .iter()
        .map(|w| {
            let whole = |list: &[String]| list.contains(w);
            // Two letters start too many words to mean anything.
            let starts = |list: &[String]| {
                w.chars().count() > 2 && list.iter().any(|x| x.starts_with(w.as_str()))
            };
            if whole(&names) {
                1.0
            } else if starts(&names) {
                0.6
            } else if whole(&topics) || whole(&publisher) {
                0.45
            } else if whole(&description) {
                0.3
            } else if starts(&topics) || starts(&publisher) || starts(&description) {
                0.15
            } else {
                0.0
            }
        })
        .collect()
}

/// What the words don't say: an exact name wins, then a confirmed publisher, then popularity.
fn boost(entry: &Entry, query: &str) -> f64 {
    let id = id_name(entry).to_lowercase();
    let exact = split_words(&entry.title).join(" ") == query
        || id == query
        || id.rsplit('/').next() == Some(query);
    let mut b = 1.0 + (entry.stars as f64 + 1.0).log10() * 0.03;
    if exact {
        b *= 1.6;
    }
    if entry.trust == Trust::PublisherChecked {
        b *= 1.15;
    }
    b
}

/// The id without its kind and marketplace: "com.supabase/mcp", "supabase". The "io.github." that
/// starts hundreds of ids goes too, or every one of them would match "github".
pub fn id_name(entry: &Entry) -> &str {
    let id = entry.id.split_once(':').map_or(&*entry.id, |(_, n)| n);
    let id = id
        .strip_prefix("io.github.")
        .or_else(|| id.strip_prefix("com.github."))
        .unwrap_or(id);
    id.split('@').next().unwrap_or(id)
}

/// Turns an entry's title into a valid MCP server config name (`[a-z0-9_-]`, 1..=64 chars)
/// (T-211). Falls back to `"server"` if no allowed characters remain.
pub fn server_name(entry: &Entry) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for c in entry.title.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' {
            if c == '-' {
                if !out.is_empty() && !last_dash {
                    out.push('-');
                    last_dash = true;
                }
            } else {
                out.push(c);
                last_dash = false;
            }
        } else if !out.is_empty() && !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    let capped: String = trimmed.chars().take(64).collect();
    let final_name = capped.trim_end_matches('-');
    if final_name.is_empty() {
        "server".to_string()
    } else {
        final_name.to_string()
    }
}

/// Builds an `McpSpec` from a catalogue entry, chosen option, target tool and user input values
/// (T-211). Validates required inputs, choices, control characters and URL host safety.
pub fn build_spec(
    entry: &Entry,
    option_id: &str,
    tool: Tool,
    name: &str,
    values: &BTreeMap<String, String>,
) -> Result<McpSpec, String> {
    let option = entry
        .options
        .iter()
        .find(|o| o.id == option_id)
        .ok_or_else(|| "Unknown install option.".to_string())?;

    if !option.tools.contains(&tool) {
        return Err(format!("This option isn't available for {}.", tool.label()));
    }
    if option.runs == Runs::Plugin {
        return Err("Plugins can't be installed as MCP servers.".into());
    }

    let known_keys: HashSet<&str> = option.inputs.iter().map(|i| i.key.as_str()).collect();
    for key in values.keys() {
        if !known_keys.contains(key.as_str()) {
            return Err(format!("Unknown input '{key}'."));
        }
    }

    let mut resolved: HashMap<&str, Option<String>> = HashMap::new();
    for input in &option.inputs {
        let provided = values.get(&input.key).map(String::as_str);
        if let Some(raw) = provided
            && raw.chars().any(|c| c.is_control())
        {
            return Err(format!("{} can't contain control characters.", input.label));
        }
        let effective = match provided {
            Some(v) if !v.is_empty() => Some(v.to_string()),
            _ => match input.default.as_deref() {
                Some(d) if !d.is_empty() => Some(d.to_string()),
                _ if input.required => return Err(format!("Enter {}.", input.label)),
                _ => None,
            },
        };
        if let Some(val) = &effective
            && !input.choices.is_empty()
            && !input.choices.iter().any(|c| c == val)
        {
            return Err(format!("{} isn't one of the allowed choices.", input.label));
        }
        resolved.insert(input.key.as_str(), effective);
    }

    match option.runs {
        Runs::Online => {
            let url_tmpl = option
                .url
                .as_ref()
                .ok_or_else(|| "This online option has no URL.".to_string())?;
            let url = fill_url_template(url_tmpl, &option.inputs, &resolved)?;
            let mut headers = Vec::new();
            for pair in &option.headers {
                if let Some(val) = fill_template(&pair.value, &resolved) {
                    headers.push(SecretInput {
                        key: pair.name.clone(),
                        value: Some(val),
                    });
                }
            }
            Ok(McpSpec {
                name: name.to_string(),
                transport: Transport::Http,
                command: None,
                args: Vec::new(),
                url: Some(url),
                url_keep: false,
                sse: option.sse,
                env: Vec::new(),
                headers,
            })
        }
        Runs::Local => {
            let command = option
                .command
                .clone()
                .ok_or_else(|| "This local option has no command.".to_string())?;
            let mut args = Vec::new();
            for group in &option.args {
                let mut filled_group = Vec::with_capacity(group.len());
                let mut omit_group = false;
                for tmpl in group {
                    match fill_template(tmpl, &resolved) {
                        Some(s) => filled_group.push(ArgInput::Set(s)),
                        None => {
                            omit_group = true;
                            break;
                        }
                    }
                }
                if !omit_group {
                    args.extend(filled_group);
                }
            }
            let mut env = Vec::new();
            for pair in &option.env {
                if let Some(val) = fill_template(&pair.value, &resolved) {
                    env.push(SecretInput {
                        key: pair.name.clone(),
                        value: Some(val),
                    });
                }
            }
            Ok(McpSpec {
                name: name.to_string(),
                transport: Transport::Stdio,
                command: Some(command),
                args,
                url: None,
                url_keep: false,
                env,
                sse: false,
                headers: Vec::new(),
            })
        }
        Runs::Plugin => unreachable!(),
    }
}

/// Fills a non-URL `Template` from `resolved` inputs; returns `None` if any referenced input
/// was left empty (T-211).
fn fill_template(tmpl: &Template, resolved: &HashMap<&str, Option<String>>) -> Option<String> {
    let mut out = String::new();
    for piece in tmpl {
        match piece {
            Piece::Text(t) => out.push_str(t),
            Piece::Input(k) => {
                let val = resolved.get(k.as_str()).and_then(|v| v.as_deref())?;
                out.push_str(val);
            }
        }
    }
    Some(out)
}

/// A plain `http` address on this PC, which only a pasted server can have (T-212).
pub fn is_local_http(url: &str) -> bool {
    ["http://localhost", "http://127.0.0.1"].iter().any(|h| {
        url.strip_prefix(h)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/', '?']))
    })
}

/// Fills a URL `Template` while enforcing scheme/host integrity: host inputs allow only
/// `[A-Za-z0-9.-]+`, path/query inputs are percent-encoded, and the final scheme and host must
/// match the template's authority (T-211).
fn fill_url_template(
    tmpl: &Template,
    inputs: &[Input],
    resolved: &HashMap<&str, Option<String>>,
) -> Result<String, String> {
    let mut out = String::new();
    let mut expected_authority = String::new();
    let mut in_path_or_query = false;
    let mut seen_scheme = false;

    for piece in tmpl {
        match piece {
            Piece::Text(t) => {
                let mut chunk = t.as_str();
                if !seen_scheme {
                    let scheme = if is_local_http(chunk) {
                        "http://"
                    } else {
                        "https://"
                    };
                    let Some(rest) = chunk.strip_prefix(scheme) else {
                        return Err("Server URL must start with https://.".into());
                    };
                    out.push_str(scheme);
                    seen_scheme = true;
                    chunk = rest;
                }
                if !in_path_or_query {
                    if let Some(idx) = chunk.find(['/', '?', '#']) {
                        expected_authority.push_str(&chunk[..idx]);
                        in_path_or_query = true;
                    } else {
                        expected_authority.push_str(chunk);
                    }
                }
                out.push_str(chunk);
            }
            Piece::Input(k) => {
                if !seen_scheme {
                    return Err("Server URL must start with https://.".into());
                }
                let label = inputs
                    .iter()
                    .find(|i| i.key == *k)
                    .map(|i| i.label.as_str())
                    .unwrap_or(k.as_str());
                let val = resolved
                    .get(k.as_str())
                    .and_then(|v| v.as_deref())
                    .unwrap_or("");
                if !in_path_or_query {
                    if val.is_empty()
                        || !val
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
                    {
                        return Err(format!(
                            "{label} can only contain letters, numbers, dots and hyphens."
                        ));
                    }
                    expected_authority.push_str(val);
                    out.push_str(val);
                } else {
                    out.push_str(&percent_encode(val));
                }
            }
        }
    }

    let Some(rest) = out
        .strip_prefix("https://")
        .or_else(|| out.strip_prefix("http://"))
    else {
        return Err("Server URL must start with https://.".into());
    };
    let actual_authority = match rest.find(['/', '?', '#']) {
        Some(idx) => &rest[..idx],
        None => rest,
    };
    if actual_authority.is_empty()
        || actual_authority.contains('@')
        || actual_authority != expected_authority
    {
        return Err("Server URL host doesn't match the catalogue entry.".into());
    }
    Ok(out)
}

/// Percent-encodes a string for URL query parameters or path segments per RFC 3986 (T-211).
fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
#[path = "catalogue_tests.rs"]
mod tests;
