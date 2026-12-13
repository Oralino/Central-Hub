# T-072: Live chat context panel

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -

## Summary
The right-hand panel of an open chat had a live Context row and two static rows (Project "None", Team "No job running"). It now shows what the agent is doing, what changed, what the chat cost, the project and the chat's job, live. Mockup approved by the owner on 2026-12-12.

## Decision
- **Rows:** Disclosure rows below Context, each with a closed summary. They remember open/closed like the Context row.
  - **Working / Idle:** current step (from the live tool steps), the last three steps with their age, and the chat's plan (the same list the chat shows) with a progress Meter. Opens by itself when a reply starts.
  - **Files changed:** the folder's uncommitted files from `artifact_diff` (the same diff Review changes opens), with A/M/D badges and +/− counts, the file being edited marked with a live dot, up to 8 rows plus "and N more". A row opens that file's diff. Re-read 1.5 s after each tool step while a reply runs and when it ends. Hidden when the folder isn't a git repository.
  - **This chat:** cost, tokens and agent-busy time, tokens per turn (latest 60 turns), input/output/cache-read, RAM now and peak (T-063), and one row per model used.
  - **Project:** folder, branch, uncommitted count, and which of CLAUDE.md, AGENTS.md and GEMINI.md exist.
  - **Team:** the newest job started from this chat (`Job.chatId`), its agents with status dots and Open job.
- **Totals (`chats/stats.rs`, `get_chat_stats`):** adds up the chat's segments (model switches included). Claude Code sessions are read from their JSONL: each API message's usage is counted once by message id (Claude Code writes one line per content block with the same usage), and a typed prompt (not a tool result or a `<wrapper>`) starts a turn. Hub chats come from the usage ledger: their runs now record the chat id. Antigravity reports no usage, so it shows as a model row and a note. Cost is set only for per-token billing (Claude Code routed to the Anthropic API, API-billed Hub chats); signed-in Claude Code shows "plan". Re-read every 10 s while a reply runs.
- **Kept out:** a per-chat file list (the agent's own edits only). The folder's uncommitted changes match what Review changes shows, and the edit card in the chat already lists the agent's files.
- No new kit components; tool steps now carry the time they arrived (`LiveItem.at`).

## Changes
Branch `feat/T-072-chat-context-panel`.
- Core: `src-tauri/src/chats/stats.rs` (new), `chats/runs.rs` (Hub usage gets the chat id; `current_model_tuple` shared), `usage/ledger.rs` + `model.rs` + `mod.rs` (`chat_events`), `lib.rs`.
- UI: `src/components/ChatLivePanel.tsx` (new), `App.tsx`, `ChatView.tsx` (reports its task list), `ContextPanel.tsx` (static shell removed), `ActivityTrail.tsx` (`stepLine`), `chats/liveRuns.ts`, `chats/api.ts`, `chats/devMock.ts`.
- Docs: DESIGN.md (context panel), ARCHITECTURE.md.

## Verification
- Rust tests: Claude session turns and de-duplication, combining segments with cost only for per-token billing, ledger `chat_events`.
- `cargo fmt`, clippy, `cargo test` (13 known Windows-only failures on Linux, as on main), typecheck, lint, format and build pass.
- Checked in the browser dev mock: a running reply with edits and a plan, the idle state after it, and a job started from the chat. Shots in `shots/T-072/`.
- Not yet checked on Windows with a real Claude Code session.
