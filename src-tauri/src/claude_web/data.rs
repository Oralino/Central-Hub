//! Data for the native Explore and Claude artifacts screens (T-088).
//!
//! Explore is read from claude.ai/explore in a second, hidden, cookie-less (private) webview: once
//! the page has loaded it holds one JSON blob with every pick, which `parse_explore` turns into
//! typed rows. No session is involved, so the owner's Claude login is never touched.
//!
//! The owner's own list is read from the signed-in `claude-web` webview's page elements
//! (`parse_row`), because that page has no data blob.
//!
//! A public artifact's own code is fetched from its public frame address (`claude_artifact_source`)
//! and cut down by `trim_source` (the frame runtime and bundled libraries removed, size capped).
//!
//! Everything is read on demand and nothing is stored. Called by `ExploreView.tsx` and
//! `ClaudeArtifactsView.tsx` through `src/claudeweb/api.ts`.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::webview::WebviewBuilder;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, WebviewUrl};

use super::{LABEL, Section, host_allowed};

const READER: &str = "claude-reader";
/// How long a read waits for the page to produce its data.
const READ_WAIT: Duration = Duration::from_secs(30);
/// The most of an artifact's code that goes into a chat prompt.
const SOURCE_CAP: usize = 60_000;
/// A script longer than this is a bundled library, not the author's code.
const BIG_SCRIPT: usize = 40_000;

/// One Explore artifact, as the cards and the detail panel show it.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExplorePick {
    pub id: String,
    pub ver: String,
    /// The artifact's page on claude.ai, e.g. `/artifact/VZ6Un8f7RzJArq7wqMrE72`.
    pub path: String,
    pub title: String,
    pub description: String,
    pub icon: Option<String>,
    /// Public thumbnail, built from `id` and `ver`; `None` when the artifact has none.
    pub thumb: Option<String>,
    pub listed_on: Option<String>,
    pub views: u64,
    pub copies: u64,
    pub creator: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct ExploreData {
    pub artifacts: Vec<ExplorePick>,
    /// Explore's own groupings (carousel, categories), passed through for the UI to read.
    pub modules: Vec<Value>,
}

#[derive(Deserialize)]
struct Blob {
    answer: Answer,
}
#[derive(Deserialize)]
struct Answer {
    picks: Picks,
}
#[derive(Deserialize)]
struct Picks {
    artifacts: Vec<RawPick>,
    #[serde(default)]
    modules: Vec<Value>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPick {
    id: String,
    ver: String,
    viewer_path: String,
    title: String,
    #[serde(default)]
    description: String,
    icon: Option<String>,
    #[serde(default)]
    has_thumb: bool,
    listed_on: Option<String>,
    views: Option<Views>,
    copies: Option<Copies>,
    owner: Option<Owner>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Views {
    #[serde(default)]
    all_time: u64,
}
#[derive(Deserialize)]
struct Copies {
    #[serde(default)]
    count: u64,
}
#[derive(Deserialize)]
struct Owner {
    handle: Option<String>,
}

/// An artifact id is a UUID: hex and dashes only. It becomes part of a host name, so nothing else
/// may pass.
fn valid_id(s: &str) -> bool {
    s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// A version looks like `1796235500-bfe6`: hex and dashes only.
fn valid_ver(s: &str) -> bool {
    (3..=48).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// `/artifact/<short id>` and nothing else (it is later opened on claude.ai).
fn valid_path(s: &str) -> bool {
    s.strip_prefix("/artifact/")
        .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// Turns Explore's data blob into typed rows. Rows with an odd id, version or path are dropped, so
/// nothing from the page can reach a URL unchecked. An empty or unreadable blob is an error: it
/// means Explore changed.
pub fn parse_explore(blob: &str) -> Result<ExploreData, String> {
    let parsed: Blob =
        serde_json::from_str(blob).map_err(|e| format!("Explore's data wasn't readable: {e}"))?;
    let artifacts: Vec<ExplorePick> = parsed
        .answer
        .picks
        .artifacts
        .into_iter()
        .filter(|a| valid_id(&a.id) && valid_ver(&a.ver) && valid_path(&a.viewer_path))
        .map(|a| ExplorePick {
            thumb: a.has_thumb.then(|| {
                format!(
                    "https://{}.frame.claudeusercontent.com/_f/{}/_thumb.img",
                    a.id, a.ver
                )
            }),
            id: a.id,
            ver: a.ver,
            path: a.viewer_path,
            title: a.title,
            description: a.description,
            icon: a.icon,
            listed_on: a.listed_on,
            views: a.views.map_or(0, |v| v.all_time),
            copies: a.copies.map_or(0, |c| c.count),
            creator: a.owner.and_then(|o| o.handle),
        })
        .collect();
    if artifacts.is_empty() {
        return Err("Explore had no artifacts in it.".into());
    }
    Ok(ExploreData {
        artifacts,
        modules: parsed.answer.picks.modules,
    })
}

/// Reads Explore: opens a hidden private webview on claude.ai/explore, waits for the data, closes
/// it again. One read at a time. Called when the Explore screen opens.
#[tauri::command]
pub async fn claude_explore_read(app: AppHandle) -> Result<ExploreData, String> {
    crate::guard::answered(async move {
        static ONE: std::sync::OnceLock<tauri::async_runtime::Mutex<()>> =
            std::sync::OnceLock::new();
        let _turn = ONE
            .get_or_init(|| tauri::async_runtime::Mutex::new(()))
            .lock()
            .await;
        let window = app
            .get_window("main")
            .ok_or("The main window isn't ready.")?;
        if let Some(old) = app.get_webview(READER) {
            let _ = old.close();
        }
        let builder = WebviewBuilder::new(READER, WebviewUrl::External(Section::Explore.url()))
            .incognito(true)
            .on_navigation(host_allowed)
            .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
            .on_download(|_, _| false);
        let wv = window
            .add_child(
                builder,
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(1.0, 1.0),
            )
            .map_err(|e| format!("Couldn't start the Explore reader: {e}"))?;
        let _ = wv.hide();
        let outcome = poll(&app, READER, EXPLORE_JS, |v| {
            v["blob"].as_str().map(str::to_string)
        })
        .await;
        let _ = wv.close();
        parse_explore(&outcome.ok_or("Explore didn't load in time. Check your connection.")?)
    })
    .await
}

/// Finds the page's data blob (it has `viewerPath` in it).
const EXPLORE_JS: &str = r#"(() => {
  const s = [...document.querySelectorAll('script[type="application/json"]')]
    .map(x => x.textContent || '').find(t => t.includes('"viewerPath"'));
  return JSON.stringify({ blob: s || null });
})()"#;

/// Runs `js` in the webview every 500 ms until `pick` returns something or `READ_WAIT` is up.
/// A page that is still loading answers with an error, which just means "not yet".
async fn poll<T: Send + 'static>(
    app: &AppHandle,
    label: &'static str,
    js: &'static str,
    pick: impl Fn(&Value) -> Option<T> + Send + Copy + 'static,
) -> Option<T> {
    let deadline = Instant::now() + READ_WAIT;
    while Instant::now() < deadline {
        let app2 = app.clone();
        let got = tauri::async_runtime::spawn_blocking(move || {
            crate::browser::eval_json(&app2, label, js.to_string())
                .ok()
                .and_then(|v| pick(&v))
        })
        .await
        .ok()
        .flatten();
        if got.is_some() {
            return got;
        }
        tokio_sleep(Duration::from_millis(500)).await;
    }
    None
}

async fn tokio_sleep(d: Duration) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(d)).await;
}

/// One of the owner's artifacts, from the Artifacts page.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MyArtifact {
    pub title: String,
    /// The artifact's address on claude.ai (an allowed host, checked).
    pub url: String,
    pub kind: Option<String>,
    pub date: Option<String>,
    pub access: Option<String>,
    pub thumb: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MyArtifacts {
    /// claude.ai sent the page to its sign-in screen.
    pub signed_out: bool,
    pub items: Vec<MyArtifact>,
}

const KINDS: &[&str] = &[
    "Docs",
    "Slides",
    "Sheets",
    "Design",
    "Data",
    "Whiteboard",
    "Motion",
];
const ACCESS: &[&str] = &["Private", "Shared", "Public"];
const MONTHS: &[&str] = &[
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Splits a row's text ("Cover letter Docs Oct 30 Private") into its parts. The title is known
/// from the link, so only the words after it are read.
fn parse_row(title: &str, row: &str) -> (Option<String>, Option<String>, Option<String>) {
    let rest = row.find(title).map_or(row, |i| &row[i + title.len()..]);
    let words: Vec<&str> = rest.split_whitespace().collect();
    let kind = words
        .iter()
        .find(|w| KINDS.contains(w))
        .map(|w| w.to_string());
    let access = words
        .iter()
        .find(|w| ACCESS.contains(w))
        .map(|w| w.to_string());
    // "Dec 3", or a recent edit: "17m ago", "2 hours ago", "Yesterday", "Today".
    let date = words.windows(2).find_map(|p| {
        let dated =
            MONTHS.contains(&p[0]) && p[1].len() <= 2 && p[1].bytes().all(|b| b.is_ascii_digit());
        dated.then(|| format!("{} {}", p[0], p[1]))
    });
    let date = date.or_else(|| {
        words.iter().enumerate().find_map(|(i, w)| match *w {
            "Yesterday" | "Today" => Some((*w).to_string()),
            "ago" if i > 0 => Some(format!("{} ago", words[i - 1])),
            _ => None,
        })
    });
    (kind, date, access)
}

/// Reads the owner's artifacts from the signed-in webview (it must be open on the Artifacts page,
/// hidden or shown). Called by `ClaudeArtifactsView`.
#[tauri::command]
pub async fn claude_artifacts_read(app: AppHandle) -> Result<MyArtifacts, String> {
    crate::guard::answered(async move {
        if app.get_webview(LABEL).is_none() {
            return Err("The Claude page isn't open.".into());
        }
        let seen = poll(&app, LABEL, ARTIFACTS_JS, |v| {
            let state = v["state"].as_str()?;
            (state == "signedOut" || (v["ready"].as_bool() == Some(true) && v["items"].is_array()))
                .then(|| v.clone())
        })
        .await
        .ok_or("Your artifacts didn't load in time.")?;
        if seen["state"] == "signedOut" {
            return Ok(MyArtifacts {
                signed_out: true,
                items: vec![],
            });
        }
        let mut items = Vec::new();
        for it in seen["items"].as_array().into_iter().flatten() {
            let (Some(title), Some(href)) = (it["title"].as_str(), it["href"].as_str()) else {
                continue;
            };
            let Ok(url) = tauri::Url::parse(href) else {
                continue;
            };
            if !host_allowed(&url) || !url.path().starts_with("/artifact/") {
                continue;
            }
            let (kind, date, access) = parse_row(title, it["row"].as_str().unwrap_or(""));
            let thumb = it["thumb"]
                .as_str()
                .and_then(|t| tauri::Url::parse(t).ok())
                .filter(|t| t.scheme() == "https" && host_allowed(t))
                .map(|t| t.to_string());
            items.push(MyArtifact {
                title: title.to_string(),
                url: url.to_string(),
                kind,
                date,
                access,
                thumb,
            });
        }
        Ok(MyArtifacts {
            signed_out: false,
            items,
        })
    })
    .await
}

/// Collects the artifact links on the Artifacts page with the text of their row.
const ARTIFACTS_JS: &str = r#"(() => {
  const url = location.href;
  if (/^https:\/\/claude\.ai\/(login|logout|sign)/i.test(url))
    return JSON.stringify({ state: 'signedOut', url });
  const clean = (t) => (t || '').replace(/\s+/g, ' ').trim();
  const seen = new Set(); const items = [];
  for (const a of document.querySelectorAll('a[href*="/artifact/"]')) {
    const title = a.getAttribute('aria-label');
    if (!title || seen.has(a.href)) continue;
    seen.add(a.href);
    let row = a;
    for (let i = 0; i < 6 && row.parentElement; i++) {
      row = row.parentElement;
      const t = clean(row.innerText);
      if (t.length > title.length + 4 && t.length < 300 && t.includes(title)) break;
    }
    const img = row.querySelector('img');
    items.push({ title, href: a.href, row: clean(row.innerText).slice(0, 300),
      thumb: img ? (img.currentSrc || img.src) : null });
  }
  const ready = clean(document.body.innerText).includes('Make something new');
  return JSON.stringify({ state: 'ok', url, ready, items });
})()"#;

/// A public artifact's code, cut down for a chat prompt.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactSource {
    pub html: String,
    pub total_bytes: usize,
    pub kept_bytes: usize,
}

/// Removes the frame runtime and any bundled library script, then caps the size at a character
/// boundary. What is left is the author's own HTML, CSS and code.
fn trim_source(html: &str) -> String {
    let mut s = html.to_string();
    if let (Some(a), Some(b)) = (
        s.find("<!-- frame-runtime -->"),
        s.find("<!-- /frame-runtime -->"),
    ) && b > a
    {
        s.replace_range(a..b + "<!-- /frame-runtime -->".len(), "");
    }
    let mut out = String::with_capacity(s.len().min(SOURCE_CAP * 2));
    let mut rest = s.as_str();
    while let Some(i) = rest.find("<script") {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(open_end) = tail.find('>') else {
            out.push_str(tail);
            rest = "";
            break;
        };
        let Some(close) = tail.find("</script>") else {
            out.push_str(tail);
            rest = "";
            break;
        };
        let body_len = close.saturating_sub(open_end + 1);
        if body_len > BIG_SCRIPT {
            out.push_str(&format!(
                "<script><!-- {} KB of bundled library left out --></script>",
                body_len / 1024
            ));
        } else {
            out.push_str(&tail[..close + "</script>".len()]);
        }
        rest = &tail[close + "</script>".len()..];
    }
    out.push_str(rest);
    if out.len() > SOURCE_CAP {
        let mut cut = SOURCE_CAP;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out.push_str("\n<!-- cut: the rest of the file is longer than the limit -->");
    }
    out
}

/// Fetches a public Explore artifact's code from its public frame address with Windows' own
/// `curl.exe` (no HTTP dependency, and TLS from the system), writing to a temp file because the
/// page can be several MB on one line. Private artifacts return 403 and are an error here.
#[tauri::command]
pub async fn claude_artifact_source(id: String, ver: String) -> Result<ArtifactSource, String> {
    crate::guard::answered(async move {
        if !valid_id(&id) || !valid_ver(&ver) {
            return Err("That artifact address isn't valid.".into());
        }
        tauri::async_runtime::spawn_blocking(move || {
            let url = format!("https://{id}.frame.claudeusercontent.com/_f/{ver}/");
            let tmp = std::env::temp_dir().join(format!("hub-artifact-{id}.html"));
            let curl = std::path::PathBuf::from(
                std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
            )
            .join("System32")
            .join("curl.exe");
            let args: Vec<std::ffi::OsString> = [
                "-sS",
                "--fail",
                "--max-time",
                "25",
                "--max-filesize",
                "8000000",
                "-o",
            ]
            .iter()
            .map(Into::into)
            .chain([tmp.clone().into_os_string(), url.into()])
            .collect();
            let ran = crate::providers::process::run_collect(
                &curl,
                args,
                Duration::from_secs(30),
                "the artifact download",
            );
            let bytes = std::fs::read(&tmp);
            let _ = std::fs::remove_file(&tmp);
            ran.map_err(|e| format!("Couldn't download this artifact's code: {e}"))?;
            let html = String::from_utf8_lossy(&bytes.map_err(|e| e.to_string())?).into_owned();
            let kept = trim_source(&html);
            Ok(ArtifactSource {
                total_bytes: html.len(),
                kept_bytes: kept.len(),
                html: kept,
            })
        })
        .await
        .map_err(|e| e.to_string())?
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOB: &str = r#"{"handle":"","answer":{"picks":{"artifacts":[
      {"id":"e73b0f44-1155-4470-a396-fad192b93799","ver":"1796235500-bfe6","viewerPath":"/artifact/VZ6Un8f7RzJArq7wqMrE72",
       "title":"Sheet City","description":"A spreadsheet.","icon":"Spreadsheet","hasThumb":true,"listedOn":"2026-12-02",
       "views":{"allTime":49447},"copies":{"count":6576},"owner":{"handle":"felix"}},
      {"id":"not-a-uuid","ver":"1-a","viewerPath":"/artifact/x","title":"Bad"},
      {"id":"e73b0f44-1155-4470-a396-fad192b93799","ver":"1796235500-bfe6","viewerPath":"/artifact/../etc","title":"Bad path"}],
      "modules":[{"type":"carousel","picks":["e73b0f44-1155-4470-a396-fad192b93799"]}]}}}"#;

    #[test]
    fn parses_picks_and_drops_unsafe_rows() {
        let d = parse_explore(BLOB).unwrap();
        assert_eq!(d.artifacts.len(), 1);
        let a = &d.artifacts[0];
        assert_eq!((a.views, a.copies), (49447, 6576));
        assert_eq!(a.creator.as_deref(), Some("felix"));
        assert!(
            a.thumb
                .as_deref()
                .unwrap()
                .ends_with("/_f/1796235500-bfe6/_thumb.img")
        );
        assert_eq!(d.modules.len(), 1);
    }

    #[test]
    fn empty_or_changed_data_is_an_error() {
        assert!(parse_explore("{}").is_err());
        assert!(parse_explore(r#"{"answer":{"picks":{"artifacts":[]}}}"#).is_err());
    }

    #[test]
    fn reads_a_row() {
        let r = "Cover letter, developer Docs Oct 30 Private";
        let (k, d, a) = parse_row("Cover letter, developer", r);
        assert_eq!(
            (k.as_deref(), d.as_deref(), a.as_deref()),
            (Some("Docs"), Some("Oct 30"), Some("Private"))
        );
        let (k, _, _) = parse_row("Docs of mine", "Docs of mine Dec 3 Shared");
        assert_eq!(k, None);
        let (_, d, a) = parse_row("My design", "My design 17m ago Private");
        assert_eq!(
            (d.as_deref(), a.as_deref()),
            (Some("17m ago"), Some("Private"))
        );
        let (_, d, _) = parse_row("My design", "My design Yesterday Private");
        assert_eq!(d.as_deref(), Some("Yesterday"));
    }

    #[test]
    fn trims_runtime_and_big_scripts() {
        let big = "x".repeat(BIG_SCRIPT + 10);
        let html = format!(
            "<!-- frame-runtime --><head><script>runtime()</script></head><!-- /frame-runtime --><title>T</title><script>small()</script><script>{big}</script><p>end</p>"
        );
        let out = trim_source(&html);
        assert!(!out.contains("runtime()"));
        assert!(out.contains("small()"));
        assert!(out.contains("bundled library left out"));
        assert!(!out.contains(&big));
        assert!(out.ends_with("<p>end</p>"));
    }

    #[test]
    fn caps_size_on_a_char_boundary() {
        let html = format!("<p>{}</p>", "é".repeat(SOURCE_CAP));
        let out = trim_source(&html);
        assert!(out.len() < SOURCE_CAP + 100);
        assert!(out.contains("cut:"));
    }

    #[test]
    fn ids_and_versions_are_checked() {
        assert!(valid_id("e73b0f44-1155-4470-a396-fad192b93799"));
        assert!(!valid_id("e73b0f44-1155-4470-a396-fad192b93799.evil.com"));
        assert!(valid_ver("1796235500-bfe6"));
        assert!(!valid_ver("../x"));
    }
}
