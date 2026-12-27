//! Claude web pages (T-088): the sidebar's Explore and Claude artifacts items show Anthropic's own
//! claude.ai pages in one WebView2 child webview laid over the view's body (the same technique as
//! `browser/`, but a separate module on purpose). It is deliberately NOT in `BrowserState`: the
//! agent's hub-browser tools only ever see `browser/` pages, so no agent can read or drive the
//! owner's signed-in Claude session. The page has its own profile folder (cookies stay inside
//! WebView2, the hub never reads them), gets no devtools script and no Tauri IPC (the capability
//! sets no `remote` URLs), may only navigate inside `HOSTS`, and sends everything else to the
//! system browser. The view's `ClaudeWebView.tsx` owns the toolbar and reports where the body is.

use std::sync::Mutex;

use serde::Serialize;
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Position, Rect, Size, Url,
    WebviewUrl,
};
use tauri_plugin_opener::OpenerExt;

pub mod data;

const LABEL: &str = "claude-web";

/// Sites the page may stay on: Claude itself, its content and auth hosts, and Google's
/// sign-in page (it may refuse an embedded view; that is checked in the live test).
const HOSTS: &[&str] = &[
    "claude.ai",
    "claude.com",
    "anthropic.com",
    "claudeusercontent.com",
    "accounts.google.com",
];

/// Which page the view shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    Explore,
    Artifacts,
}

impl Section {
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "explore" => Ok(Self::Explore),
            "artifacts" => Ok(Self::Artifacts),
            other => Err(format!("Unknown Claude page: {other}.")),
        }
    }

    /// The path the section's page lives at.
    fn path(self) -> &'static str {
        match self {
            Self::Explore => "/explore",
            Self::Artifacts => "/artifacts",
        }
    }

    fn url(self) -> Url {
        let path = match self {
            Self::Explore => "https://claude.ai/explore",
            Self::Artifacts => "https://claude.ai/artifacts",
        };
        Url::parse(path).expect("static url")
    }
}

#[derive(Default)]
pub struct ClaudeWebState {
    /// The page the live webview was opened for; `None` while it is closed.
    section: Mutex<Option<Section>>,
}

/// What the toolbar shows; emitted as `claude-web://state`.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct StateEvent {
    url: String,
    loading: bool,
}

/// Opening and closing run one at a time, as in `browser/`: a close that arrives while an open
/// is still waiting for the main thread must see the webview.
fn gate() -> &'static tauri::async_runtime::Mutex<()> {
    static GATE: std::sync::OnceLock<tauri::async_runtime::Mutex<()>> = std::sync::OnceLock::new();
    GATE.get_or_init(|| tauri::async_runtime::Mutex::new(()))
}

/// True when the page may load `u`: https on an allowed host (or a subdomain), or `about:`.
/// Used by the navigation and new-window handlers below.
fn host_allowed(u: &Url) -> bool {
    if u.scheme() == "about" {
        return true;
    }
    if u.scheme() != "https" {
        return false;
    }
    let Some(host) = u.host_str() else {
        return false;
    };
    HOSTS
        .iter()
        .any(|d| host == *d || host.strip_suffix(d).is_some_and(|p| p.ends_with('.')))
}

/// Sends a link the page may not load to the owner's default browser (http and https only).
fn open_outside(app: &AppHandle, u: &Url) {
    if matches!(u.scheme(), "http" | "https") {
        let _ = app.opener().open_url(u.as_str(), None::<&str>);
    }
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        position: Position::Logical(LogicalPosition::new(x, y)),
        size: Size::Logical(LogicalSize::new(w.max(1.0), h.max(1.0))),
    }
}

/// Creates the webview over the view's body at (x, y, w, h) in CSS pixels, or moves and shows it
/// when it exists (navigating when the section changed). Called by `ClaudeWebView` when it
/// mounts and on every resize.
#[tauri::command]
pub async fn claude_web_open(
    app: AppHandle,
    section: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    visible: bool,
) -> Result<(), String> {
    crate::guard::answered(async move {
        let _turn = gate().lock().await;
        let section = Section::parse(&section)?;
        let state = app.state::<ClaudeWebState>();
        if let Some(wv) = app.get_webview(LABEL) {
            wv.set_bounds(rect(x, y, w, h)).map_err(|e| e.to_string())?;
            if visible {
                wv.show().map_err(|e| e.to_string())?;
            } else {
                wv.hide().map_err(|e| e.to_string())?;
            }
            let changed = state
                .section
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .replace(section)
                != Some(section);
            // Also back to the section's page after a sign-in left it somewhere else (not while the
            // sign-in screen itself is up).
            let stray = wv.url().is_ok_and(|u| {
                host_allowed(&u)
                    && !u.path().starts_with(section.path())
                    && !u.path().starts_with("/login")
            });
            if changed || stray {
                wv.navigate(section.url()).map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        let window = app
            .get_window("main")
            .ok_or("The main window isn't ready.")?;
        // Its own profile folder keeps the Claude sign-in apart from the hub browser's pages.
        let profile = app
            .path()
            .app_data_dir()
            .map_err(|e| e.to_string())?
            .join("claude-web-profile");
        std::fs::create_dir_all(&profile)
            .map_err(|e| format!("Couldn't create the profile: {e}"))?;
        let (app_nav, app_new, app_load) = (app.clone(), app.clone(), app.clone());
        let builder = WebviewBuilder::new(LABEL, WebviewUrl::External(section.url()))
            .data_directory(profile)
            .on_navigation(move |u| {
                if host_allowed(u) {
                    return true;
                }
                open_outside(&app_nav, u);
                false
            })
            // A page that opens a new window loads here when allowed, otherwise in the system browser.
            .on_new_window(move |u, _| {
                if host_allowed(&u) {
                    if let Some(wv) = app_new.get_webview(LABEL) {
                        let _ = wv.navigate(u);
                    }
                } else {
                    open_outside(&app_new, &u);
                }
                NewWindowResponse::Deny
            })
            .on_page_load(move |_, payload| {
                let _ = app_load.emit(
                    "claude-web://state",
                    StateEvent {
                        url: payload.url().to_string(),
                        loading: matches!(payload.event(), PageLoadEvent::Started),
                    },
                );
            })
            // Public pages can't download, and nothing here should write to the PC unasked.
            .on_download(|_, _| false);
        let wv = window
            .add_child(
                builder,
                LogicalPosition::new(x, y),
                LogicalSize::new(w.max(1.0), h.max(1.0)),
            )
            .map_err(|e| format!("Couldn't start the Claude page: {e}"))?;
        if !visible {
            let _ = wv.hide();
        }
        *state.section.lock().unwrap_or_else(|e| e.into_inner()) = Some(section);
        Ok(())
    })
    .await
}

/// Moves and shows or hides the webview; hidden while a hub dialog or menu is open.
#[tauri::command]
pub async fn claude_web_bounds(
    app: AppHandle,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    visible: bool,
) -> Result<(), String> {
    crate::guard::answered(async move {
        let Some(wv) = app.get_webview(LABEL) else {
            return Ok(());
        };
        wv.set_bounds(rect(x, y, w, h)).map_err(|e| e.to_string())?;
        if visible {
            wv.show().map_err(|e| e.to_string())
        } else {
            wv.hide().map_err(|e| e.to_string())
        }
    })
    .await
}

/// Back, forward or reload, run as a fixed script of ours (never text from the page).
#[tauri::command]
pub async fn claude_web_go(app: AppHandle, action: String) -> Result<(), String> {
    crate::guard::answered(async move {
        let script = match action.as_str() {
            "back" => "history.back()",
            "forward" => "history.forward()",
            "reload" => "location.reload()",
            other => return Err(format!("Unknown action: {other}.")),
        };
        if let Some(wv) = app.get_webview(LABEL) {
            wv.eval(script).map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
}

/// Opens the page the webview is on in the owner's browser (the toolbar's "Open in browser").
#[tauri::command]
pub async fn claude_web_open_external(app: AppHandle) -> Result<(), String> {
    crate::guard::answered(async move {
        let url = app
            .get_webview(LABEL)
            .and_then(|wv| wv.url().ok())
            .filter(host_allowed)
            .unwrap_or_else(|| Section::Explore.url());
        app.opener()
            .open_url(url.as_str(), None::<&str>)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Closes the webview when the owner leaves the view (frees its memory; the sign-in is kept in
/// the profile folder, so the next open is still signed in).
#[tauri::command]
pub async fn claude_web_close(app: AppHandle) -> Result<(), String> {
    crate::guard::answered(async move {
        let _turn = gate().lock().await;
        *app.state::<ClaudeWebState>()
            .section
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(wv) = app.get_webview(LABEL) {
            wv.close().map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> bool {
        host_allowed(&Url::parse(s).unwrap())
    }

    #[test]
    fn allows_claude_hosts_and_subdomains() {
        assert!(ok("https://claude.ai/explore"));
        assert!(ok("https://www.claudeusercontent.com/x"));
        assert!(ok("https://accounts.google.com/o/oauth2"));
        assert!(ok("about:blank"));
    }

    #[test]
    fn refuses_lookalikes_other_hosts_and_schemes() {
        assert!(!ok("https://evilclaude.ai/"));
        assert!(!ok("https://claude.ai.evil.com/"));
        assert!(!ok("http://claude.ai/"));
        assert!(!ok("https://example.com/"));
        assert!(!ok("file:///C:/Windows/win.ini"));
        assert!(!ok("javascript:alert(1)"));
    }

    #[test]
    fn sections_parse_and_have_start_urls() {
        assert_eq!(Section::parse("explore"), Ok(Section::Explore));
        assert_eq!(
            Section::Artifacts.url().as_str(),
            "https://claude.ai/artifacts"
        );
        assert!(Section::parse("other").is_err());
    }
}
