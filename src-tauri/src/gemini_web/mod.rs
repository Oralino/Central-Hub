//! Embedded Gemini web view (T-210): hosts `gemini.google.com` in one WebView2 child webview
//! laid over the view's body, mirroring `claude_web/`. Kept out of `BrowserState` on purpose so
//! no agent's hub-browser tools can see or drive the owner's Google session. Uses its own profile
//! folder (cookies stay inside WebView2, the hub never reads them), gets no devtools script and
//! no Tauri IPC, may only navigate inside `HOSTS`, refuses downloads, and opens other links in
//! the owner's default browser. `src/geminiweb/GeminiWebView.tsx` owns the toolbar and bounds.
//!
//! Central draws its own chat on top: `chat.rs` reads the page and passes on what the owner does,
//! with the page parked outside the window meanwhile.

pub mod chat;

use serde::Serialize;
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Position, Rect, Size, Url,
    WebviewUrl,
};
use tauri_plugin_opener::OpenerExt;

const LABEL: &str = "gemini-web";
const APP_URL: &str = "https://gemini.google.com/app";

/// Sites the page may stay on: Gemini itself plus Google's sign-in, consent, onboarding and
/// account hosts. Everything else opens in the owner's default browser.
const HOSTS: &[&str] = &[
    "gemini.google.com",
    "accounts.google.com",
    "accounts.youtube.com",
    "myaccount.google.com",
    "myactivity.google.com",
    "consent.google.com",
    "gds.google.com",
    "ogs.google.com",
    "one.google.com",
    "apis.google.com",
    "id.google.com",
    "googleusercontent.com",
];

/// Auth/session redirect prefixes on `google.com` / `www.google.com` that Google's post-login
/// flow ("Skip" / cookie sync) bounces through before returning to `gemini.google.com`.
/// Regular Google pages (`/search`, `/url`, etc.) stay outside and open in the default browser.
const GOOGLE_AUTH_PATHS: &[&str] = &[
    "/accounts",
    "/checkcookie",
    "/setsid",
    "/servicelogin",
    "/signin",
    "/o/oauth2",
];

fn app_url() -> Url {
    Url::parse(APP_URL).expect("static url")
}

/// Google's sign-in, coming back to Gemini afterwards.
fn sign_in_url() -> Url {
    Url::parse(
        "https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fgemini.google.com%2Fapp",
    )
    .expect("static url")
}

/// What the toolbar shows; emitted as `gemini-web://state`.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct StateEvent {
    url: String,
    loading: bool,
}

/// The owner's latest visit to the view, a number the UI raises on each one. A close from an
/// earlier visit arrives late when they come right back, and must not close their page.
static VISIT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Serialises open and close so a close arriving while open is running sees the webview.
fn gate() -> &'static tauri::async_runtime::Mutex<()> {
    static GATE: std::sync::OnceLock<tauri::async_runtime::Mutex<()>> = std::sync::OnceLock::new();
    GATE.get_or_init(|| tauri::async_runtime::Mutex::new(()))
}

/// True when the page may load `u`: https on an allowed host (or subdomain), or `about:`.
/// Used by the navigation, new-window and open-external handlers below.
pub(crate) fn host_allowed(u: &Url) -> bool {
    if u.scheme() == "about" {
        return true;
    }
    if u.scheme() != "https" {
        return false;
    }
    let Some(host) = u.host_str() else {
        return false;
    };
    if HOSTS
        .iter()
        .any(|d| host == *d || host.strip_suffix(d).is_some_and(|p| p.ends_with('.')))
    {
        return true;
    }
    if matches!(host, "google.com" | "www.google.com") {
        let path = u.path().to_ascii_lowercase();
        return GOOGLE_AUTH_PATHS
            .iter()
            .any(|p| path == *p || path.strip_prefix(p).is_some_and(|r| r.starts_with('/')));
    }
    false
}

/// Sends a link the page may not load to the owner's default browser (http and https only).
fn open_outside(app: &AppHandle, u: &Url) {
    if matches!(u.scheme(), "http" | "https") {
        let _ = app.opener().open_url(u.as_str(), None::<&str>);
    }
}

fn finite(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        position: Position::Logical(LogicalPosition::new(finite(x, 0.0), finite(y, 0.0))),
        size: Size::Logical(LogicalSize::new(
            finite(w, 1.0).max(1.0),
            finite(h, 1.0).max(1.0),
        )),
    }
}

/// Where the page waits while Central's own chat is on screen: outside the window but still
/// drawn, at a desktop size. A hidden webview pauses Google's animations, and then a finished
/// reply never gets its buttons.
fn parked() -> Rect {
    rect(-4000.0, 0.0, 1200.0, 900.0)
}

/// The address of one of the owner's chats, or of a new one. Refuses anything but Google's ids.
fn chat_url(id: Option<&str>) -> Result<Url, String> {
    let Some(id) = id else { return Ok(app_url()) };
    if !valid_id(id) {
        return Err("That isn't a Gemini chat.".into());
    }
    Url::parse(&format!("{APP_URL}/{id}")).map_err(|e| e.to_string())
}

/// Google's own pages that Central's Gemini menu opens (`SECTIONS` in `src/geminiweb/chat.ts`).
const SECTIONS: &[&str] = &[
    "/search",
    "/agent",
    "/library",
    "/image",
    "/scheduled",
    "/students",
    "/customize",
    "/videos",
    "/labs",
    "/notebooks/create",
];

/// The address of one of those pages or of a notebook. Refuses every other path.
fn section_url(path: &str) -> Result<Url, String> {
    let notebook = path.strip_prefix("/notebook/").is_some_and(|id| {
        (8..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    });
    if !notebook && !SECTIONS.contains(&path) {
        return Err("That isn't a page of Gemini's menu.".into());
    }
    Url::parse(&format!("https://gemini.google.com{path}")).map_err(|e| e.to_string())
}

/// Google's chat ids: 8 to 40 lowercase hex digits.
fn valid_id(id: &str) -> bool {
    (8..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Creates the Gemini child webview over the view's body at (x, y, w, h) in CSS pixels, or moves
/// it when it already exists. Without `visible` it is parked. `chat` is the chat a new webview
/// starts in. Called by `GeminiWebView` on mount and resize.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn gemini_web_open(
    app: AppHandle,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    visible: bool,
    chat: Option<String>,
    visit: u64,
) -> Result<(), String> {
    crate::guard::answered(async move {
        let _turn = gate().lock().await;
        VISIT.fetch_max(visit, std::sync::atomic::Ordering::SeqCst);
        let start = chat_url(chat.as_deref())?;
        let place = if visible { rect(x, y, w, h) } else { parked() };
        if let Some(wv) = app.get_webview(LABEL) {
            wv.set_bounds(place).map_err(|e| e.to_string())?;
            if let Ok(url) = wv.url() {
                let _ = app.emit(
                    "gemini-web://state",
                    StateEvent {
                        url: url.to_string(),
                        loading: false,
                    },
                );
            }
            return Ok(());
        }
        let window = app
            .get_window("main")
            .ok_or("The main window isn't ready.")?;
        // Dedicated profile folder keeps the Google sign-in isolated from agent browsers.
        let profile = app
            .path()
            .app_data_dir()
            .map_err(|e| e.to_string())?
            .join("gemini-web-profile");
        std::fs::create_dir_all(&profile)
            .map_err(|e| format!("Couldn't create the profile: {e}"))?;
        let (app_nav, app_new, app_load) = (app.clone(), app.clone(), app.clone());
        let builder = WebviewBuilder::new(LABEL, WebviewUrl::External(start))
            .data_directory(profile)
            .on_navigation(move |u| {
                if host_allowed(u) {
                    return true;
                }
                open_outside(&app_nav, u);
                false
            })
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
                    "gemini-web://state",
                    StateEvent {
                        url: payload.url().to_string(),
                        loading: matches!(payload.event(), PageLoadEvent::Started),
                    },
                );
            })
            .on_download(|_, _| false);
        window
            .add_child(builder, place.position, place.size)
            .map_err(|e| format!("Couldn't start the Gemini page: {e}"))?;
        Ok(())
    })
    .await
}

/// Moves the webview, or parks it while Central's own chat, a dialog, a menu or a toast is shown.
#[tauri::command]
pub async fn gemini_web_bounds(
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
        let place = if visible { rect(x, y, w, h) } else { parked() };
        wv.set_bounds(place).map_err(|e| e.to_string())
    })
    .await
}

/// Back, forward, reload, new chat or sign in, using fixed actions only (never text from the page).
#[tauri::command]
pub async fn gemini_web_go(app: AppHandle, action: String) -> Result<(), String> {
    crate::guard::answered(async move {
        let Some(wv) = app.get_webview(LABEL) else {
            return Ok(());
        };
        match action.as_str() {
            "back" => wv.eval("history.back()").map_err(|e| e.to_string()),
            "forward" => wv.eval("history.forward()").map_err(|e| e.to_string()),
            "reload" => wv.eval("location.reload()").map_err(|e| e.to_string()),
            "new_chat" => wv.navigate(app_url()).map_err(|e| e.to_string()),
            "sign_in" => wv.navigate(sign_in_url()).map_err(|e| e.to_string()),
            other => Err(format!("Unknown action: {other}.")),
        }
    })
    .await
}

/// Opens the webview's current allowed URL (or `gemini.google.com/app`) in the owner's browser.
#[tauri::command]
pub async fn gemini_web_open_external(app: AppHandle) -> Result<(), String> {
    crate::guard::answered(async move {
        let url = app
            .get_webview(LABEL)
            .and_then(|wv| wv.url().ok())
            .filter(host_allowed)
            .unwrap_or_else(app_url);
        app.opener()
            .open_url(url.as_str(), None::<&str>)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Closes the webview when the owner leaves the view (frees RAM; sign-in stays in the profile).
#[tauri::command]
pub async fn gemini_web_close(app: AppHandle, visit: u64) -> Result<(), String> {
    crate::guard::answered(async move {
        let _turn = gate().lock().await;
        if visit < VISIT.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok(());
        }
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
    fn allows_gemini_and_google_auth_hosts() {
        assert!(ok("https://gemini.google.com/app"));
        assert!(ok("https://gemini.google.com/app/abc123"));
        assert!(ok("https://accounts.google.com/v3/signin/identifier"));
        assert!(ok("https://accounts.youtube.com/accounts/SetSID"));
        assert!(ok("https://myaccount.google.com/"));
        assert!(ok("https://consent.google.com/m"));
        assert!(ok("https://one.google.com/explore-plan/gemini-advanced"));
        assert!(ok("https://apis.google.com/js/api.js"));
        assert!(ok("https://www.google.com/accounts/SetSID?ssdc=1"));
        assert!(ok(
            "https://www.google.com/CheckCookie?continue=https://gemini.google.com/app"
        ));
        assert!(ok("https://lh3.googleusercontent.com/a/avatar"));
        assert!(ok("about:blank"));
    }

    #[test]
    fn refuses_lookalikes_other_hosts_and_schemes() {
        assert!(!ok("https://evilgemini.google.com/"));
        assert!(!ok("https://gemini.google.com.evil.com/"));
        assert!(!ok("https://evilaccounts.google.com/"));
        assert!(!ok("https://www.google.com/search?q=central"));
        assert!(!ok("https://www.google.com/url?q=https://example.com"));
        assert!(!ok("https://www.google.com/checkcookieevil"));
        assert!(!ok("https://www.google.com/signin-evil"));
        assert!(!ok("http://gemini.google.com/app"));
        assert!(!ok("https://example.com/"));
        assert!(!ok("file:///C:/Windows/win.ini"));
        assert!(!ok("javascript:alert(1)"));
    }

    #[test]
    fn only_googles_chat_ids_become_addresses() {
        let url = chat_url(Some("0123456789abcdef")).unwrap();
        assert_eq!(
            url.as_str(),
            "https://gemini.google.com/app/0123456789abcdef"
        );
        assert_eq!(chat_url(None).unwrap(), app_url());
        for bad in ["", "abc", "../settings", "0123456789abcdef?x=1", "ABCDEF12"] {
            assert!(chat_url(Some(bad)).is_err(), "{bad}");
        }
        assert!(host_allowed(&sign_in_url()));
    }

    #[test]
    fn only_the_menus_pages_can_be_opened() {
        for good in SECTIONS
            .iter()
            .chain(&["/notebook/00000000-1111-4222-8333-0123456789ab"])
        {
            assert!(host_allowed(&section_url(good).unwrap()), "{good}");
        }
        for bad in [
            "",
            "/",
            "/app",
            "/images",
            "/image/../app",
            "//evil.com",
            "/notebook/",
            "/notebook/a/../../x",
            ".evil.com",
        ] {
            assert!(section_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn app_url_is_allowed() {
        let url = app_url();
        assert_eq!(url.as_str(), "https://gemini.google.com/app");
        assert!(host_allowed(&url));
    }
}
