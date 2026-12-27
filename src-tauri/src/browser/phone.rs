//! A chat's browser on the owner's phone (T-189): the page runs here, the phone gets a picture of it
//! and sends touches. Only for the phone's Browser screen; `phone::policy` asks for a fingerprint the
//! first time a phone uses a page, because the page may be signed in somewhere.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use super::{
    BrowserState, HIDDEN_RECT, capture, ensure_browser, eval_json, open_address, rect, wait_loaded,
};

const TEXT_MAX: usize = 4000;
/// Far outside any window: a page there is drawn, but not seen on the PC.
const OUT_OF_SIGHT: f64 = -20_000.0;

#[derive(Serialize)]
pub struct PhonePage {
    id: String,
    url: String,
    title: String,
}

#[derive(Serialize)]
pub struct PhoneView {
    /// The page as a PNG data address.
    image: String,
    /// The page's own size in CSS pixels, which touches are measured in.
    width: f64,
    height: f64,
    url: String,
    title: String,
}

/// What a finger or the phone's keyboard did.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Touch {
    Tap { x: f64, y: f64 },
    Scroll { x: f64, y: f64, dy: f64 },
    Text { text: String },
    Key { key: String },
}

/// The open pages of one chat (`<tool>:<chat id>`).
#[tauri::command]
pub fn browser_phone_list(app: AppHandle, owner: String) -> Vec<PhonePage> {
    app.state::<BrowserState>().with(|i| {
        i.pages
            .iter()
            .filter(|(id, _)| i.owners.get(*id) == Some(&owner))
            .map(|(id, p)| PhonePage {
                id: id.clone(),
                url: p.url.clone(),
                title: p.title.clone(),
            })
            .collect()
    })
}

/// Opens a page in the chat's browser, or takes its open one there. Returns the browser's id.
#[tauri::command]
pub fn browser_phone_open(app: AppHandle, owner: String, url: String) -> Result<String, String> {
    let folder = app
        .state::<crate::chats::ChatsState>()
        .browser_folder(&owner);
    let url = open_address(&url, folder.as_deref())?;
    let (id, label, created) = ensure_browser(&app, Some(url.as_str()), &owner, folder.as_deref())?;
    if !created {
        let page = app.get_webview(&label).ok_or("The browser isn't open.")?;
        page.navigate(url).map_err(|e| e.to_string())?;
    }
    Ok(id)
}

/// The page's label, woken up if it was put to sleep to save memory.
fn label(app: &AppHandle, id: &str) -> Result<String, String> {
    let state = app.state::<BrowserState>();
    let owner = state.with(|i| i.owners.get(id).cloned());
    if let Some(owner) = owner {
        state.current(app, &owner);
    }
    state
        .label_of(id)
        .ok_or_else(|| "This page was closed on the PC.".into())
}

/// Runs `f` while the page is drawn. Windows draws nothing for a hidden page, so one that isn't on
/// screen on the PC is shown outside the window meanwhile, and hidden again unless the owner opened
/// it there in between. Its time out of sight starts again, so it isn't closed while in use (T-079).
fn drawn<T>(
    app: &AppHandle,
    id: &str,
    label: &str,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let state = app.state::<BrowserState>();
    let hidden = || state.with(|i| i.pages.get(id).is_some_and(|p| p.hidden_since.is_some()));
    if !hidden() {
        return f();
    }
    state.with(|i| {
        if let Some(p) = i.pages.get_mut(id) {
            p.hidden_since = Some(std::time::Instant::now());
        }
    });
    let page = app
        .get_webview(label)
        .ok_or("This page was closed on the PC.")?;
    let (_, _, w, h) = HIDDEN_RECT;
    page.set_bounds(rect(OUT_OF_SIGHT, OUT_OF_SIGHT, w, h))
        .map_err(|e| e.to_string())?;
    page.show().map_err(|e| e.to_string())?;
    // A few frames, so the picture isn't the blank or old one.
    std::thread::sleep(std::time::Duration::from_millis(150));
    let result = f();
    if hidden() {
        let _ = page.hide();
    }
    result
}

#[tauri::command]
pub fn browser_phone_view(app: AppHandle, id: String) -> Result<PhoneView, String> {
    let label = label(&app, &id)?;
    let (size, image) = drawn(&app, &id, &label, || {
        let size = eval_json(
            &app,
            &label,
            "JSON.stringify({ w: innerWidth, h: innerHeight })".into(),
        )?;
        Ok((size, capture::capture_png(&app, &label)?))
    })?;
    let (url, title) = app.state::<BrowserState>().with(|i| {
        i.pages
            .get(&id)
            .map_or_else(Default::default, |p| (p.url.clone(), p.title.clone()))
    });
    Ok(PhoneView {
        image: format!("data:image/png;base64,{}", capture::base64(&image)),
        width: size["w"].as_f64().unwrap_or(1.0),
        height: size["h"].as_f64().unwrap_or(1.0),
        url,
        title,
    })
}

/// The DevTools input messages for one touch: real events, as a mouse and keyboard would send.
fn messages(touch: &Touch) -> Result<Vec<(&'static str, Value)>, String> {
    let mouse = |kind: &str, x: f64, y: f64| {
        (
            "Input.dispatchMouseEvent",
            json!({ "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1 }),
        )
    };
    let sane = |n: f64| n.is_finite() && (-20_000.0..=20_000.0).contains(&n);
    Ok(match touch {
        Touch::Tap { x, y } if sane(*x) && sane(*y) => vec![
            mouse("mousePressed", *x, *y),
            mouse("mouseReleased", *x, *y),
        ],
        Touch::Scroll { x, y, dy } if sane(*x) && sane(*y) && sane(*dy) => vec![(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": dy }),
        )],
        Touch::Text { text } if text.len() <= TEXT_MAX => {
            vec![("Input.insertText", json!({ "text": text }))]
        }
        Touch::Key { key } => {
            let (code, text) = match key.as_str() {
                "Enter" => (13, "\r"),
                "Backspace" => (8, ""),
                "Tab" => (9, ""),
                "Escape" => (27, ""),
                _ => return Err("The phone can't send that key.".into()),
            };
            let event = |kind: &str, text: &str| {
                (
                    "Input.dispatchKeyEvent",
                    json!({ "type": kind, "key": key, "code": key, "windowsVirtualKeyCode": code, "text": text }),
                )
            };
            vec![event("keyDown", text), event("keyUp", "")]
        }
        _ => return Err("That touch can't be sent.".into()),
    })
}

#[tauri::command]
pub fn browser_phone_touch(app: AppHandle, id: String, action: Touch) -> Result<(), String> {
    let label = label(&app, &id)?;
    let messages = messages(&action)?;
    drawn(&app, &id, &label, || {
        messages
            .iter()
            .try_for_each(|(method, params)| devtools(&app, &label, method, params))
    })?;
    // A tap may start loading another page; the next picture should show it.
    std::thread::sleep(std::time::Duration::from_millis(80));
    wait_loaded(&app, &id);
    Ok(())
}

/// Sends one DevTools message to the page and waits until the page took it.
#[cfg(windows)]
fn devtools(app: &AppHandle, label: &str, method: &str, params: &Value) -> Result<(), String> {
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows_core::HSTRING;
    let page = app
        .get_webview(label)
        .ok_or("This page was closed on the PC.")?;
    let (method, params) = (HSTRING::from(method), HSTRING::from(params.to_string()));
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    page.with_webview(move |platform| {
        // SAFETY: plain COM calls on the controller Tauri hands us, on its thread; a failure drops
        // `tx`, which the waiting side reports.
        unsafe {
            let Ok(core) = platform.controller().CoreWebView2() else {
                return;
            };
            let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |r, _| {
                let _ = tx.send(r.map_err(|e| e.to_string()));
                Ok(())
            }));
            let _ = core.CallDevToolsProtocolMethod(&method, &params, &done);
        }
    })
    .map_err(|e| e.to_string())?;
    rx.recv_timeout(std::time::Duration::from_secs(5))
        .map_err(|_| "The page didn't answer (it may be loading or busy).".to_string())?
}

#[cfg(not(windows))]
fn devtools(_: &AppHandle, _: &str, _: &str, _: &Value) -> Result<(), String> {
    Err("The browser is available on Windows only.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touches_become_page_input() {
        let read = |v: Value| messages(&serde_json::from_value(v).unwrap());
        let tap = read(json!({ "kind": "tap", "x": 10, "y": 20.5 })).unwrap();
        assert_eq!(tap.len(), 2);
        assert_eq!(tap[0].1["y"], 20.5);
        let enter = read(json!({ "kind": "key", "key": "Enter" })).unwrap();
        assert_eq!(enter[0].1["text"], "\r");
        assert!(read(json!({ "kind": "key", "key": "F12" })).is_err());
        assert!(read(json!({ "kind": "tap", "x": 1e9, "y": 0 })).is_err());
        assert!(read(json!({ "kind": "text", "text": "a".repeat(TEXT_MAX + 1) })).is_err());
    }
}
