# T-085: Compaction summary shown as a message the owner sent

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -
- **PR:** combined with T-086

## Summary
In a Claude Code chat on a local model (Strata), when the context ran out and the CLI compacted, the chat showed the whole "This session is being continued from a previous conversation..." summary as if the owner had sent it.

## Cause
The CLI writes the summary into the session file as a normal `user` line flagged `isCompactSummary`. The transcript parser (`src-tauri/src/chats/claude.rs`) did not check the flag.

## Decision
Skip lines with `isCompactSummary`, and as a fallback any user text starting with the summary's fixed opening sentence (for transcripts without the flag). The same function picks chat titles, so the summary can't become a title either. Rejected: hiding it in the UI (the data would still be wrong for titles and handoffs).

## Changes
- `src-tauri/src/chats/claude.rs`: `Line.is_compact_summary`, `prompt_text`.
- `src-tauri/src/chats/tests.rs`: `a_compaction_summary_is_not_used_as_the_title`.
- Branch: `fix/T-085-T-086-chat-display`.

## Verification
- `cargo test chats::`: 116 passed. `cargo fmt --check`: clean.
- Dev app driven over the debugging port: `load_transcript` for three real sessions holding 4, 2 and 2 summaries returned none.
