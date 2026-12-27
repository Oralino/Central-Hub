//! Next-message suggestion (T-101): with the Settings switch on, every chat's model is told to
//! end its final reply with `<next-prompt>…</next-prompt>`, the owner's most likely next
//! message. The UI hides that line in the chat and puts it in the chat box (Tab fills it in).
//! No extra model call, tool or agent: the chat's own model writes it inline (owner, 2026-12-14).
//!
//! Every chat backend receives the instruction through its chat system-prompt channel
//! (`append_to_system` / `append_to_system_when`): Claude Code (`--append-system-prompt`),
//! Codex (`developerInstructions`), Antigravity (`_meta.antigravity.systemPrompt.append`),
//! and Plain chats (the system message). `strip_note` stays so older Antigravity and Codex
//! transcripts that were written with a trailing `<hub-note>` still read cleanly.

use std::borrow::Cow;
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

/// Appends `INSTRUCTION` to a chat backend's system prompt when the Settings switch is on,
/// returning `base` unchanged when it is off. Used directly by `claude_cli`; `codex_app_server`,
/// `antigravity_acp`, and `chats::runs::plain_provider` call `append_to_system_when` with
/// `enabled()` so their builders stay pure for unit tests.
pub fn append_to_system(base: String) -> String {
    append_to_system_when(base, enabled())
}

/// Pure helper for `append_to_system`, letting callers and tests pass the switch explicitly
/// without reading or mutating the global `ENABLED` atomic.
pub(crate) fn append_to_system_when(base: String, on: bool) -> String {
    if !on {
        return base;
    }
    if base.is_empty() {
        INSTRUCTION.to_string()
    } else {
        format!("{base}\n\n{INSTRUCTION}")
    }
}

/// A user message as the owner wrote it: a trailing `<hub-note>…</hub-note>` from earlier
/// hub versions is cut off. Kept so older Antigravity and Codex histories still read cleanly.
pub fn strip_note(text: &str) -> &str {
    let trimmed = text.trim_end();
    match trimmed.rfind(NOTE_OPEN) {
        Some(i) if trimmed.ends_with(NOTE_CLOSE) => text[..i].trim_end(),
        _ => text,
    }
}

/// A reply without its title line and its closing `<next-prompt>…</next-prompt>` line, for text
/// handed to another model (handoffs and carried history on a model switch) and for search.
pub fn strip_reply(text: &str) -> Cow<'_, str> {
    let text = super::names::strip_title(text);
    let trimmed = text.trim_end();
    match trimmed.rfind(TAG_OPEN) {
        Some(i) if trimmed.ends_with(TAG_CLOSE) => text[..i].trim_end().to_string().into(),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_to_system_adds_instruction_only_when_on() {
        let on = append_to_system_when("Guide.".into(), true);
        assert!(on.starts_with("Guide.\n\n"));
        assert!(on.contains("<next-prompt>"));
        assert!(on.contains("never use a tool"));
        assert_eq!(append_to_system_when("Guide.".into(), false), "Guide.");
        assert_eq!(append_to_system_when(String::new(), true), INSTRUCTION);
        assert_eq!(append_to_system_when(String::new(), false), "");
    }

    #[test]
    fn strip_removes_legacy_hub_note_and_leaves_other_text_alone() {
        let legacy = format!("Fix the bug\n\n{NOTE_OPEN}{INSTRUCTION}{NOTE_CLOSE}");
        assert_eq!(strip_note(&legacy), "Fix the bug");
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
