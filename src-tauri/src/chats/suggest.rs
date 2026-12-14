//! Next-message suggestion (T-101): after a reply ends cleanly, the chat box shows a likely
//! next message in faint text and Tab fills it in. The UI sends the owner's last message and
//! the end of the reply; one small model call (Haiku through Claude Code on the owner's plan,
//! or a local Ollama model, per Settings) answers with a short message or NONE.
//!
//! Claude Code has its own `--prompt-suggestions`, but on 2.1.341 it sent no suggestion in
//! headless runs (checked 2026-12-14), so the hub makes the call itself. A lean Haiku call
//! costs about 750 tokens and under a second.

use tauri::{AppHandle, Manager, State};

use super::ChatsState;
use super::handoff::{run_haiku_oneshot, run_local_oneshot};
use crate::store::StoreState;
use crate::store::model::SuggestionWriter;

const SYSTEM: &str = "You predict the user's next message in a chat with a coding agent. \
Reply with only that message, in the user's voice, at most 15 words, no quotes. \
If the next message isn't fairly obvious, reply NONE.";

/// Characters kept from each side: the last message whole up to this, the reply's end.
const MAX_USER: usize = 1500;
const MAX_REPLY: usize = 2500;
/// A guess longer than this is dropped rather than cut.
const MAX_GUESS_CHARS: usize = 160;

fn tail(text: &str, max: usize) -> String {
    let n = text.chars().count();
    text.chars().skip(n.saturating_sub(max)).collect()
}

fn head(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

pub fn build_prompt(last_user: &str, reply: &str) -> String {
    format!(
        "Last user message:\n{}\n\nEnd of the agent's reply:\n{}\n\nWrite the user's most likely next message.",
        head(last_user.trim(), MAX_USER),
        tail(reply.trim(), MAX_REPLY)
    )
}

/// The model's answer as a suggestion: first non-empty line, quotes removed; `None` for NONE,
/// an empty answer, or one too long to be a quick reply.
pub fn clean(answer: &str) -> Option<String> {
    let line = answer.lines().map(str::trim).find(|l| !l.is_empty())?;
    let line = line
        .trim_matches(|c| matches!(c, '"' | '\'' | '`' | '“' | '”'))
        .trim();
    if line.is_empty() || line.eq_ignore_ascii_case("none") || line.eq_ignore_ascii_case("none.") {
        return None;
    }
    if line.chars().count() > MAX_GUESS_CHARS {
        return None;
    }
    Some(line.to_string())
}

/// Which writer may see this chat's text. Privacy rule (owner decision, T-101): Haiku only for
/// Claude Code chats on the owner's plan; a chat on a local Ollama model guesses with that same
/// model; any other chat (another provider, an API, Antigravity) gets no suggestion unless the
/// owner chose the local writer, which never leaves this PC.
#[derive(Debug, PartialEq, Eq)]
pub enum Writer<'a> {
    Haiku,
    Local(Option<&'a str>),
    None,
}

pub fn writer_for<'a>(
    setting: SuggestionWriter,
    tool: &str,
    source: Option<&str>,
    model: Option<&'a str>,
) -> Writer<'a> {
    match source {
        Some("ollama") => Writer::Local(model),
        Some(_) => match setting {
            SuggestionWriter::Local => Writer::Local(None),
            SuggestionWriter::Haiku => Writer::None,
        },
        None => match (setting, tool) {
            (SuggestionWriter::Local, _) => Writer::Local(None),
            (SuggestionWriter::Haiku, "claudeCode") => Writer::Haiku,
            (SuggestionWriter::Haiku, _) => Writer::None,
        },
    }
}

/// Returns a suggested next message, or `None` (suggestions off, nothing obvious, a chat whose
/// text may not go to the chosen writer, or the writer failed: a suggestion is never worth an
/// error in the chat). `tool`, `source` and `model` describe the chat the reply came from.
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
pub fn suggest_next_message(
    app: AppHandle,
    chats: State<'_, ChatsState>,
    last_user: String,
    reply: String,
    tool: String,
    chat_id: Option<String>,
    source: Option<String>,
    model: Option<String>,
) -> Option<String> {
    // A Claude Code chat started on a Local · API source is on record in `chats.backends`:
    // that record wins over what the page sent, so a stale page can't route it to Haiku.
    let recorded = chat_id
        .as_deref()
        .filter(|_| tool == "claudeCode")
        .and_then(|id| chats.backends.get(id));
    let (source, model) = match recorded {
        Some(b) => (Some(b.source), Some(b.model)),
        None => (source, model),
    };
    let settings = app.state::<StoreState>().get_settings();
    if !settings.prompt_suggestions.0 || last_user.trim().is_empty() || reply.trim().is_empty() {
        return None;
    }
    let prompt = build_prompt(&last_user, &reply);
    let answer = match writer_for(
        settings.suggestion_writer,
        &tool,
        source.as_deref(),
        model.as_deref(),
    ) {
        Writer::Haiku => run_haiku_oneshot(
            &chats.roots,
            SYSTEM,
            &prompt,
            &["--disable-slash-commands", "--setting-sources", ""],
        ),
        Writer::Local(m) => run_local_oneshot(&settings, SYSTEM, &prompt, m),
        Writer::None => return None,
    };
    answer.ok().and_then(|a| clean(&a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_keeps_a_short_line_and_drops_none() {
        assert_eq!(
            clean("\n\"Yes, run the tests\"\n"),
            Some("Yes, run the tests".into())
        );
        assert_eq!(clean("NONE"), None);
        assert_eq!(clean("none."), None);
        assert_eq!(clean("   "), None);
        assert_eq!(clean(&"word ".repeat(60)), None);
    }

    #[test]
    fn writer_never_sends_a_non_claude_chat_to_haiku() {
        use SuggestionWriter::*;
        assert_eq!(writer_for(Haiku, "claudeCode", None, None), Writer::Haiku);
        assert_eq!(
            writer_for(Haiku, "claudeCode", Some("ollama"), Some("qwen")),
            Writer::Local(Some("qwen"))
        );
        assert_eq!(
            writer_for(Haiku, "claudeCode", Some("openai"), None),
            Writer::None
        );
        assert_eq!(writer_for(Haiku, "antigravity", None, None), Writer::None);
        assert_eq!(writer_for(Haiku, "hub", Some("strata"), None), Writer::None);
        assert_eq!(
            writer_for(Local, "antigravity", None, None),
            Writer::Local(None)
        );
    }

    #[test]
    fn prompt_keeps_the_end_of_a_long_reply() {
        let reply = format!("{}Want me to run cargo test?", "x".repeat(5000));
        let p = build_prompt("Add a retry", &reply);
        assert!(p.contains("Want me to run cargo test?"));
        assert!(p.chars().count() < MAX_USER + MAX_REPLY + 200);
    }
}
