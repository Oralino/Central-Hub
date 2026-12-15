# T-072: Live chat context panel

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-14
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
- **Totals (`chats/stats.rs`, `get_chat_stats`):** adds up the chat's segments (model switches included). Claude Code sessions are read from their JSONL: each API message's usage is counted once by message id, and a typed prompt starts a turn. Hub chats come from the usage ledger: their runs now record the chat id. Engines that report no usage here (Antigravity, Codex, Claude Code without a session file) show as a model row and a note that names them. Cost is set only for per-token billing; signed-in Claude Code shows "plan", and a chat that mixed both shows "plan + API". Re-read every 10 s while a reply runs.

### Owner review fixes (carried over from #55)
- **Chat switch:** the This chat row is keyed by the chat, so its totals, timers and RAM peak reset when another chat opens.
- **Streaming:** the Steps and This chat rows take only plain values from the live chat and are memoised, so they re-render on a new step or when a reply starts or ends, not on every streamed delta. The last "worked" line and RAM peak are found by scanning back, without copying the list.
- **Session reading:** each Claude Code JSONL is read incrementally from where the last read stopped (cache of 32 files), lines are capped while being read (oversized lines are skipped, a half-written last line waits for the next read), and the "continued from a previous conversation" summary is not counted as a typed turn.
- **Model switches:** each Claude Code message is billed to the segment it arrived in, so switching back to an earlier engine doesn't move its cost.
- **Look:** the hand-rolled stat tiles are plain rows; no arbitrary radius or height values.
- **Older chats:** Hub chats that ran before this change recorded no chat id, so their totals start at zero; only new runs count.

## Changes
- Core: `src-tauri/src/chats/stats.rs` (new), `chats/runs.rs` (Hub usage gets the chat id), `usage/ledger.rs` + `model.rs` + `mod.rs` (`chat_events`), `lib.rs`.
- UI: `ChatPanelRows.tsx` (all lines, in order), `ChatTotalsSection.tsx` (new, This chat), `ChatStepsSection.tsx` (live line), `ChatPlanSection.tsx` (transcript fallback), the T-083/T-084 rows moved to `LedgerRow`, `ContextPanel.tsx` (placeholder removed), `App.tsx`, `chats/liveRuns.ts` (`LiveItem.at`).
- Docs: DESIGN.md ("Live chat context"), ARCHITECTURE.md.

## Verification
- Rust tests: Claude session turns and de-duplication, combining segments with cost only for per-token billing, ledger `chat_events`.
- Typecheck, lint, format and build pass. CI runs the Rust checks on Windows.
- Checked in the browser dev mock: a running reply, the idle state after it, the Changes dialog and an agent's log tab from Team. Shots in `shots/T-072/`.
- Not yet checked on Windows with a real Claude Code session.
