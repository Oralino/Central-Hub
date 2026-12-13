# T-072: Live chat context panel

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -

## Summary
The right-hand panel of an open chat had a live Context row and two static rows. It now shows what the agent is doing, its plan, what changed, what the chat cost, where it runs and the chat's job. First built alone (PR #55, mockup approved by the owner 2026-12-12); that overlapped T-080, T-083 and T-084 (hasskeki), so this version combines them: their rows and look, plus what only T-072 had.

## Decision
- **Builds on #64 (T-080), #65 (T-083) and #67 (T-084)**: their commits are merged in; this ticket adds only the combination. PR #55 is closed in favour of this.
- **Lines, in order** (all `LedgerRow`, T-080 look): Steps, Background tasks (T-073), Plan, Changes, Outputs, This chat, Environment, Connectors (T-074), Team. Background tasks and Connectors move from `Disclosure` to `LedgerRow` too.
  - **Steps:** T-083's list of tool calls plus T-072's live line: "Working 0:42" on the closed line while a reply runs, the current step on top, "Last reply took 13s" when idle, each call with its age. Opens by itself while a reply runs (replaces T-072's Working/Idle row).
  - **Plan:** T-083's row, falling back to the transcript's last unfinished task list (T-072) when no run is live.
  - **This chat (T-072):** cost, tokens and agent-busy time, tokens per turn, input/output/cache-read, RAM now and peak (T-063), one row per model used.
  - **Changes, Outputs, Environment (T-083), Team (T-084):** unchanged apart from the `LedgerRow` look.
  - **Dropped as duplicates:** T-072's Files changed, Project and Team rows, and T-080's placeholder Project line (Environment covers the folder).
- **Totals (`chats/stats.rs`, `get_chat_stats`):** adds up the chat's segments (model switches included). Claude Code sessions are read from their JSONL: each API message's usage is counted once by message id, and a typed prompt starts a turn. Hub chats come from the usage ledger: their runs now record the chat id. Antigravity reports no usage, so it shows as a model row and a note. Cost is set only for per-token billing; signed-in Claude Code shows "plan". Re-read every 10 s while a reply runs.

## Changes
- Core: `src-tauri/src/chats/stats.rs` (new), `chats/runs.rs` (Hub usage gets the chat id), `usage/ledger.rs` + `model.rs` + `mod.rs` (`chat_events`), `lib.rs`.
- UI: `ChatPanelRows.tsx` (all lines, in order), `ChatTotalsSection.tsx` (new, This chat), `ChatStepsSection.tsx` (live line), `ChatPlanSection.tsx` (transcript fallback), the T-083/T-084 rows moved to `LedgerRow`, `ContextPanel.tsx` (placeholder removed), `App.tsx`, `chats/liveRuns.ts` (`LiveItem.at`).
- Docs: DESIGN.md ("Live chat context"), ARCHITECTURE.md.

## Verification
- Rust tests: Claude session turns and de-duplication, combining segments with cost only for per-token billing, ledger `chat_events`.
- Typecheck, lint, format and build pass. CI runs the Rust checks on Windows.
- Checked in the browser dev mock: a running reply, the idle state after it, the Changes dialog and an agent's log tab from Team. Shots in `shots/T-072/`.
- Not yet checked on Windows with a real Claude Code session.
