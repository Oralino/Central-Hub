//! Next-message suggestion (T-101): with the Settings switch on, every chat's model is told to
//! end its final reply with `<next-prompt>…</next-prompt>`, the owner's most likely next
//! message. The UI hides that line in the chat and puts it in the chat box (Tab fills it in).
//! No extra model call, tool or agent: the chat's own model writes it inline (owner, 2026-12-14).
//!
//! Claude Code gets the instruction in its appended system prompt (`claude_cli::add_chat_tools`).
//! Antigravity has no system prompt option and Hub chats send plain messages, so for them the
//! instruction rides at the end of the message sent to the model, inside a `<hub-note>` the UI
//! and the Antigravity history reader remove again. A Hub chat's own file never stores it.

use std::sync::atomic::{AtomicBool, Ordering};

/// The Settings switch, mirrored here so the run builders (pure, no app handle) can read it.
/// Set by `store::StoreState` when settings load and on every save.
static ENABLED: AtomicBool = AtomicBool::new(true);

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub const INSTRUCTION: &str = "At the very end of your final reply to the user, after everything \
else, add one line: <next-prompt>MESSAGE</next-prompt>, where MESSAGE is the user's most likely \
next message to you, written in their voice, at most 15 words. Write it yourself as plain text: \
never use a tool, agent or subagent for it. Leave the line out when the next message isn't \
fairly obvious.";

const TAG_OPEN: &str = "<next-prompt>";
const TAG_CLOSE: &str = "</next-prompt>";
const NOTE_OPEN: &str = "<hub-note>";
const NOTE_CLOSE: &str = "</hub-note>";

/// The message to send to a model without a system prompt option: the owner's text, then the
/// instruction in a `<hub-note>`. Unchanged when the switch is off.
pub fn for_prompt(prompt: &str) -> String {
    with_note(prompt, enabled())
}

fn with_note(prompt: &str, on: bool) -> String {
    if on {
        format!("{prompt}\n\n{NOTE_OPEN}{INSTRUCTION}{NOTE_CLOSE}")
    } else {
        prompt.to_string()
    }
}

/// A user message as the owner wrote it: a trailing `<hub-note>…</hub-note>` the hub added is
/// cut off. Used where a tool's own history stores the sent text (Antigravity).
pub fn strip_note(text: &str) -> &str {
    let trimmed = text.trim_end();
    match trimmed.rfind(NOTE_OPEN) {
        Some(i) if trimmed.ends_with(NOTE_CLOSE) => text[..i].trim_end(),
        _ => text,
    }
}

/// A reply without its closing `<next-prompt>…</next-prompt>` line, for text handed to another
/// model (handoffs and carried history on a model switch).
pub fn strip_reply(text: &str) -> &str {
    let trimmed = text.trim_end();
    match trimmed.rfind(TAG_OPEN) {
        Some(i) if trimmed.ends_with(TAG_CLOSE) => text[..i].trim_end(),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_is_added_only_when_on_and_strips_back_to_the_original() {
        let sent = with_note("Fix the bug", true);
        assert!(sent.starts_with("Fix the bug\n\n<hub-note>"));
        assert!(sent.contains("never use a tool"));
        assert_eq!(strip_note(&sent), "Fix the bug");
        assert_eq!(with_note("Fix the bug", false), "Fix the bug");
    }

    #[test]
    fn strip_leaves_other_text_alone() {
        assert_eq!(strip_note("plain"), "plain");
        // A note the owner typed mid-message is theirs, not the hub's.
        let typed = "see <hub-note>x</hub-note> and more";
        assert_eq!(strip_note(typed), typed);
        assert_eq!(strip_note("a\n\n<hub-note>x</hub-note>\n"), "a");
    }

    #[test]
    fn strip_reply_drops_only_a_closing_tag_line() {
        assert_eq!(
            strip_reply("Done.\n\n<next-prompt>Run the tests</next-prompt>\n"),
            "Done."
        );
        assert_eq!(strip_reply("Done."), "Done.");
        let mention = "Use <next-prompt> tags like this.";
        assert_eq!(strip_reply(mention), mention);
    }
}
