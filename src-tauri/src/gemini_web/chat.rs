//! Central's own Gemini chat (T-210): reads Google's parked page and passes on what the owner
//! does, through `page.js`. Only the Gemini screen calls these two commands: the phone policy
//! refuses them, and no agent tool reaches this webview. A message leaves only when the owner
//! presses Send; nothing here writes on its own, retries a send or keeps a chat on disk.

use super::{LABEL, valid_id};
use serde_json::{Value, json};
use std::time::Duration;
use tauri::{AppHandle, Manager};

const PAGE_JS: &str = include_str!("page.js");
/// Gemini refuses much longer messages; this only stops an accidental paste of a whole book.
const MAX_MESSAGE: usize = 100_000;
const STEP: Duration = Duration::from_millis(150);

/// One action at a time: each is several steps on the page that must not interleave.
fn turn() -> &'static tauri::async_runtime::Mutex<()> {
    static TURN: std::sync::OnceLock<tauri::async_runtime::Mutex<()>> = std::sync::OnceLock::new();
    TURN.get_or_init(|| tauri::async_runtime::Mutex::new(()))
}

/// The call mod.rs runs in the page. `arg` goes in as a JSON string, so no text can end it.
fn script(op: &str, arg: &str) -> String {
    let source = PAGE_JS.trim_end().trim_end_matches(';');
    format!("({source})({}, {})", json!(op), json!(arg))
}

/// Runs one step of `page.js` and gives its answer. Never runs on Google's sign-in pages.
async fn step(app: &AppHandle, op: &'static str, arg: &str) -> Result<Value, String> {
    let wv = app
        .get_webview(LABEL)
        .ok_or("The Gemini page isn't open.")?;
    let url = wv.url().map_err(|e| e.to_string())?;
    if url.host_str() != Some("gemini.google.com") {
        return Ok(json!({ "onGemini": false }));
    }
    let (app, js) = (app.clone(), script(op, arg));
    tauri::async_runtime::spawn_blocking(move || crate::browser::eval_json(&app, LABEL, js))
        .await
        .map_err(|e| e.to_string())?
}

async fn pause() {
    let _ = tauri::async_runtime::spawn_blocking(|| std::thread::sleep(STEP)).await;
}

fn ok(v: &Value) -> bool {
    v["ok"] == true
}

/// Repeats a step until it works, about `tries` times 150 ms.
async fn until_ok(
    app: &AppHandle,
    op: &'static str,
    arg: &str,
    tries: u32,
) -> Result<bool, String> {
    for _ in 0..tries {
        if ok(&step(app, op, arg).await?) {
            return Ok(true);
        }
        pause().await;
    }
    Ok(false)
}

/// What an action reports to the screen: done, or why not (`reason` is a fixed word).
fn done() -> Value {
    json!({ "ok": true })
}
fn failed(reason: &str) -> Value {
    json!({ "ok": false, "reason": reason })
}

/// Whether the page is at chat `want` (None: a new chat) and has drawn it.
fn at_chat(now: &Value, want: Option<&str>) -> bool {
    now["ready"] == true
        && now["chatId"].as_str() == want
        && (now["questions"].as_u64() > Some(0)) == want.is_some()
}

/// Opens a chat and waits until the page shows it, so the next message can't land in the old one.
async fn open(app: &AppHandle, id: Option<&str>) -> Result<Value, String> {
    let op = if id.is_some() {
        "open_chat"
    } else {
        "new_chat"
    };
    if !ok(&step(app, op, id.unwrap_or_default()).await?) {
        // Not in Google's list (or the list isn't there): load its address instead.
        let wv = app
            .get_webview(LABEL)
            .ok_or("The Gemini page isn't open.")?;
        wv.navigate(super::chat_url(id)?)
            .map_err(|e| e.to_string())?;
    }
    for _ in 0..60 {
        pause().await;
        // A page that is still loading answers with an error, which just means "not yet".
        if step(app, "count", "")
            .await
            .is_ok_and(|now| at_chat(&now, id))
        {
            return Ok(done());
        }
    }
    Ok(failed("changed"))
}

/// Opens a page of Gemini's menu: by Google's own link, which is quicker, or by its address.
async fn open_section(app: &AppHandle, path: &str) -> Result<Value, String> {
    let url = super::section_url(path)?;
    let clicked = step(app, "open_section", path).await.is_ok_and(|v| ok(&v));
    if !clicked {
        app.get_webview(LABEL)
            .ok_or("The Gemini page isn't open.")?
            .navigate(url)
            .map_err(|e| e.to_string())?;
    }
    Ok(done())
}

/// Types the message, presses Send once and waits until the page shows it. If the page doesn't
/// take it, Google's box is emptied again, so the owner's next try can't send it twice. `chat` is
/// the chat the owner sees in Central; the message is refused when the page is at another one.
async fn send(app: &AppHandle, text: &str, chat: Option<&str>) -> Result<Value, String> {
    let before = step(app, "count", "").await?;
    if before["onChats"] != true || before["chatId"].as_str() != chat {
        return Ok(failed("moved"));
    }
    if before["dialog"].is_string() {
        return Ok(failed("dialog"));
    }
    if !ok(&step(app, "type", text).await?) {
        let _ = step(app, "type", "").await;
        return Ok(failed("changed"));
    }
    if !until_ok(app, "press_send", "", 20).await? {
        let _ = step(app, "type", "").await;
        return Ok(failed("changed"));
    }
    let had = before["questions"].as_u64().unwrap_or(0);
    for _ in 0..40 {
        // The page may be busy for a moment right after Send; the next round asks again.
        if let Ok(now) = step(app, "count", "").await {
            if now["questions"].as_u64().unwrap_or(0) > had {
                return Ok(done());
            }
            if now["dialog"].is_string() {
                let _ = step(app, "type", "").await;
                return Ok(failed("dialog"));
            }
        }
        pause().await;
    }
    let _ = step(app, "type", "").await;
    Ok(failed("unsure"))
}

/// Scrolls Google's chat to its top until it adds older messages; `none` when it has no more.
async fn older(app: &AppHandle) -> Result<Value, String> {
    let had = step(app, "count", "").await?["questions"].clone();
    for _ in 0..20 {
        if !ok(&step(app, "older", "").await?) {
            return Ok(failed("none"));
        }
        pause().await;
        if step(app, "count", "").await?["questions"].as_u64() > had.as_u64() {
            return Ok(done());
        }
    }
    Ok(failed("none"))
}

/// Opens Google's "Redo" menu under the last reply and picks "Try again".
async fn retry(app: &AppHandle) -> Result<Value, String> {
    if !until_ok(app, "redo", "", 20).await? {
        return Ok(failed("changed"));
    }
    for _ in 0..12 {
        pause().await;
        let picked = step(app, "redo_pick", "").await?;
        if ok(&picked) || picked["replying"] == true {
            return Ok(done());
        }
    }
    Ok(failed("changed"))
}

/// Opens the mode menu, then lists the modes (`pick` none) or picks one. Closes it again.
async fn modes(app: &AppHandle, pick: Option<&str>) -> Result<Value, String> {
    if !until_ok(app, "modes_toggle", "", 10).await? {
        return Ok(failed("changed"));
    }
    for _ in 0..12 {
        pause().await;
        let list = step(app, "modes", "").await?;
        if list["modes"].as_array().is_none_or(Vec::is_empty) {
            continue;
        }
        let Some(id) = pick else {
            let _ = step(app, "modes_toggle", "").await;
            return Ok(json!({ "ok": true, "modes": list["modes"] }));
        };
        if ok(&step(app, "mode_pick", id).await?) {
            return Ok(done());
        }
        let _ = step(app, "modes_toggle", "").await;
        return Ok(failed("unavailable"));
    }
    Ok(failed("changed"))
}

/// The page as Central's chat draws it; see `GeminiPage` in `src/geminiweb/chat.ts`.
#[tauri::command]
pub async fn gemini_web_read(app: AppHandle) -> Result<Value, String> {
    crate::guard::answered(async move { step(&app, "read", "").await }).await
}

/// One thing the owner did in Central's Gemini chat. `value` is the message, chat id or mode id;
/// `chat` is the chat a message is for (none: a new one).
#[tauri::command]
pub async fn gemini_web_act(
    app: AppHandle,
    action: String,
    value: Option<String>,
    chat: Option<String>,
) -> Result<Value, String> {
    crate::guard::answered(async move {
        let value = value.unwrap_or_default();
        // Stop must work at once, also while another action waits for the page.
        if action == "stop" {
            let hit = until_ok(&app, "stop", "", 5).await?;
            return Ok(if hit { done() } else { failed("changed") });
        }
        let _turn = turn().lock().await;
        match action.as_str() {
            "send" if value.trim().is_empty() => Err("The message is empty.".into()),
            "send" if value.len() > MAX_MESSAGE => Ok(failed("too_long")),
            "send" => send(&app, &value, chat.as_deref()).await,
            "retry" => retry(&app).await,
            "older" => older(&app).await,
            "modes" => modes(&app, None).await,
            "set_mode" => modes(&app, Some(&value)).await,
            "show_chats" => Ok(json!({ "ok": ok(&step(&app, "show_chats", "").await?) })),
            "new_chat" => open(&app, None).await,
            "open_chat" if !valid_id(&value) => Err("That isn't a Gemini chat.".into()),
            "open_chat" => open(&app, Some(&value)).await,
            "open_section" => open_section(&app, &value).await,
            other => Err(format!("Unknown action: {other}.")),
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owners_text_stays_a_string_in_the_script() {
        let js = script("type", "\"); alert(1); (\"\n");
        assert!(js.ends_with(r#"("type", "\"); alert(1); (\"\n")"#), "{js}");
        assert!(js.starts_with('('));
    }

    #[test]
    fn a_chat_counts_as_open_only_once_it_is_drawn() {
        let page = |id: Value, n: u64| json!({ "ready": true, "chatId": id, "questions": n });
        assert!(at_chat(&page(json!("aaaaaaaa"), 3), Some("aaaaaaaa")));
        assert!(!at_chat(&page(json!("aaaaaaaa"), 0), Some("aaaaaaaa")));
        assert!(!at_chat(&page(json!("bbbbbbbb"), 3), Some("aaaaaaaa")));
        assert!(at_chat(&page(Value::Null, 0), None));
        assert!(
            !at_chat(&page(Value::Null, 3), None),
            "the old chat is still drawn"
        );
        assert!(!at_chat(&json!({ "onGemini": false }), None));
    }

    #[test]
    fn every_step_rust_asks_for_exists_in_the_page_script() {
        for op in [
            "read",
            "type",
            "press_send",
            "count",
            "stop",
            "redo",
            "redo_pick",
            "modes_toggle",
            "older",
            "modes",
            "mode_pick",
            "show_chats",
            "open_chat",
            "open_section",
            "new_chat",
        ] {
            let found = [
                format!("\n    {op}("),
                format!("\n    {op}:"),
                format!("\n    {op},"),
            ]
            .iter()
            .any(|f| PAGE_JS.contains(f.as_str()));
            assert!(found, "page.js has no step {op}");
        }
    }
}
