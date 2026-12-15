# T-110: Send a message while a chat is working

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-14 · **Closed:** -
- **GitHub Issue:** -

## Summary
Today a send while a reply runs is refused ("This chat is still replying"). The owner wants what the Claude, Antigravity and Codex apps do: a message sent while the agent works is read during the work, so it can change or add to the task in progress, or is answered right after it.

Builds on [T-108](../in-progress/T-108-codex-chats.md) (PR #103); work starts on a fresh branch once that merges (owner, 2026-12-14).

## Decision
- **Codex (owner, 2026-12-14):** move Codex chats from `codex exec` to `codex app-server` (JSON-RPC over stdio), which has real mid-turn steering (`turn/steer`). Rejected: queue for the next turn; stop and resend.
- **Antigravity (owner, 2026-12-14):** move Antigravity chats from print mode (`agy -p --input-format=stream-json`) to `agy acp` (Agent Client Protocol), which steers (probe below). Rejected: queue-only on print mode.
- **Behaviour (owner approved the mockup, 2026-12-14):** Enter while a reply runs = **Steer** (read at the next step; starts the next turn if the turn ends first). Ctrl+Enter = **Queue** (held by the hub and sent as the next turn; editable, deletable and "Steer now" until sent, in a Queued list above the composer). A steered message shows in the transcript at once with "Steering · read after the current step" until the tool confirms it was read. Stop stays.
- **Per tool:** Claude Code steer = stream-json user line with `priority: "next"`; Codex steer = app-server `turn/steer` (a rejected steer falls back to the queue); Antigravity steer = ACP `session/prompt` during the running prompt; Local / API = the hub's tool loop adds it before its next model call. Queue is the hub's own for every tool.
- **Build order:** shared composer and queue; Claude Code; Local / API; Antigravity on ACP; Codex on app-server.

## Probes (2026-12-14, before any build)
Same test for each: a turn asked to run `ping -n 6 127.0.0.1` (about 5 s), then write the numbers one to forty; 6 to 9 s in, a second message: "stop counting at five, then end your reply with PELICANSTEER".
- **Codex 0.177.4, `codex app-server`:** `initialize`, `thread/start` (`cwd`, `sandbox: read-only`, `approvalPolicy: never`), `turn/start`, then `turn/steer` (`threadId`, `expectedTurnId`, `input`) at 6.6 s. The steer came back at once as a `userMessage` item inside the same turn; after the ping Codex answered "one … five, PELICANSTEER" in that one turn. Also seen: `thread/tokenUsage/updated` (per-turn and total usage) and `account/rateLimits/updated`. `thread/start`, `thread/resume` and `turn/start` take `model`, `effort`, `sandbox` / `sandboxPolicy` and `approvalPolicy` as parameters, so the deprecated `-c` flags T-108 relies on are not needed there. Protocol schema: `codex app-server generate-json-schema --out <dir>`.
- **Claude Code (`-p --input-format stream-json`, Haiku):** a second `{"type":"user",...}` line written at 7.0 s, during the ping, was taken into the same turn: after the tool result it answered "one … five, PELICANSTEER", one `result` (2 turns). The steered message is not echoed on stdout, so the hub must add it to the transcript itself.
- **Antigravity print mode (`agy --input-format=stream-json`, gemini-4-neon-low):** a second `{"event":"user",...}` line at 9 s did not change the running turn: it finished counting to forty (`result` at 14.8 s), then ran the message as a second turn in the same process (second `result` at 18.4 s, "one … five, PELICANSTEER"). So Antigravity queues it as the next turn; the hub must keep reading after the first `result` while a queued message is pending.
- **Local / API models:** run on the hub's own tool loop; behaviour is ours to choose (TBD).

## Research (2026-12-14)
How other agent apps handle a message sent while the agent works. They converge on two behaviours, **Steer** (into the running turn) and **Queue** (next turn), with a default and a key for the other one.
- **Claude Code / Agent SDK** ([streaming input](https://code.claude.com/docs/en/agent-sdk/streaming-vs-single-mode), [`SDKUserMessage`](https://code.claude.com/docs/en/agent-sdk/typescript#sdkusermessage)): a user message written while a turn runs carries `priority`: `"next"` (default) is read in the same turn as soon as the running tool calls finish, and starts the next turn if the turn ends first; `"later"` is held until the turn ends and sent as a new turn; `"now"` with `origin: {kind: "human"}` moves background-able work (shell, subagents, MCP calls) to the background and is read at once, else interrupts the turn. A `uuid` on the message ties it to the result's `user_message_uuids`. The same fields go on the stream-json stdin line the hub already writes.
- **Codex** ([OpenAI community answer](https://community.openai.com/t/a-practical-codex-app-steer-workflow-splitting-a-task-into-staged-follow-ups/1377757)): the Codex app has Settings > General > Follow-up behavior: Steer ("sends the follow-up into the task that's already running") or Queue ("waits for the current task to finish, then sends your message as the next turn"). App-server `turn/steer` is applied at the next model boundary and does not interrupt a running tool; review and manual-compaction turns reject it, so a client falls back to queueing ([OpenClaw's Codex integration](https://docs.openclaw.ai/plugins/codex-harness-runtime/queue-and-feedback)). A steer counts as read when its `userMessage` item comes back (seen in the probe).
- **Replit Agent** ([steer and queue](https://docs.replit.com/features/agent/steer-and-queue-messages)): Steer is the default; Ctrl+Enter sends one message with the other behaviour. Queued messages sit in a drawer above the input where they can be edited, deleted, reordered or moved into the running turn ("Steer now"). Stop interrupts, and a new message can be sent right away.
- **Antigravity**: no public docs found. The owner reports the desktop app steers with **Send now**. The `agy` binary has a `queued_message_delivery_strategy` setting (`MESSAGE_DELIVERY_STRATEGY_WHEN_IDLE` / `_NEXT_INVOCATION`) and `SteerTaskRequest` / `DeleteQueuedUserInputStep`, but print mode can't reach them: `--settings` rejects the key under every name tried, and a `deliveryStrategy` field on the stdin line is ignored (still queued, 20.6 s).
- **Antigravity, `agy acp` (Agent Client Protocol over stdio) probe:** `initialize`, `session/new` (`cwd`), `session/prompt`, then a second `session/prompt` at 10.8 s during the ping. The first prompt returned at once with `stopReason: end_turn`, its usage and no text of its own; the ping kept running and the second prompt's reply was the only one: "one … five, PELICANSTEER" (16.4 s). So ACP steers, like the desktop app's Send now. ACP also offers `session/load` and `resume`, the model list on `session/new`, `usage_update`, and `session/request_permission` (real approvals instead of refusing in Ask mode). `agy acp` has no `--model` flag; the model goes through the session.

## Plan (owner approved, 2026-12-14)
Three PRs on top of each other, each with its own dev-app test, `qa-checker` and `code-reviewer`:
1. **Shared + Claude Code + Local / API.** Backend `steer_chat_run(run_id, text)`: each run registers how it takes a steer; a `SteerRead { id }` event says when the model read it. Claude Code: stream-json line `{"type":"user","uuid":<id>,"priority":"next",...}`; `--replay-user-messages` echoes it (`isReplay: true`, same uuid) right when Claude reads it (probe: 7.7 s, just after the running tool's result). Local / API: the hub's tool loop takes pending steers before its next model call. Antigravity and Codex queue until PRs 2 and 3. Frontend (`engineer`): composer stays usable while a reply runs (Enter steer, Ctrl+Enter queue), the Queued list, the Steering tag.
2. **Antigravity on `agy acp`** (fork): new chat, resume, steer (`session/prompt` mid-turn), permissions (`session/request_permission`), usage.
3. **Codex on `codex app-server`** (fork): `thread/start` / `thread/resume` (saved, not ephemeral, so the sessions list keeps working), `turn/start` with model, effort, sandbox and approval policy as parameters, `turn/steer`, usage from `thread/tokenUsage/updated`.

## Open questions
- Composer while working: what the send button does, how a sent-while-working message shows in the transcript (pending, read, answered), and whether it can be edited or withdrawn before it is read. Mockup first.
- Race at the end of a turn: a message written as the turn finishes (Claude Code closes input after its `result` today).
- Codex move to app-server: process lifetime per chat (one server per running chat or one shared), approvals over JSON-RPC instead of `approval_policy=never`, history and usage from notifications instead of the session file, and Codex job workers (stay on `exec` or move too).

## Changes
**PR 1** (branch `feat/T-110-send-while-working`, not committed yet):
- Backend: `ChatRuns::steer` and the `steer_chat_run` command, `NOT_STEERABLE`, `new_uuid` (`src-tauri/src/chats/runs.rs`); `ProviderEvent::SteerRead` (`providers/mod.rs`), let through between turns (`providers/process.rs`); `claude_cli::steer_line`, `--replay-user-messages` on interactive runs and the echo turned into `SteerRead` (`providers/claude_cli.rs`); `lib.rs` registration.
- Frontend (`engineer`): `src/chats/followUps.ts` (per-chat queue, held after Stop or failure), `src/components/FollowUpList.tsx` (Queued panel: Edit, Steer now, delete), `src/chats/liveRuns.ts` (`steerMessage`, `steer_read`, unread steers back to the queue on Stop, failure or a new send), `src/chats/replyGroups.ts`, `src/components/ChatView.tsx` (Enter steers, Ctrl+Enter queues, hint line, Steering tag, queue drain), `src/components/composer/useComposer.tsx`, `src/chats/api.ts`, `src/chats/devMock.ts`.
- Known limits: the queue sends only while its chat is open in the window (it waits and sends when the chat is opened again); Hub chats on Local / API models make one model call with no steps, so Enter queues there too; after an auto-sent queue item the context meter can miss its last update (the CLI is stopped before answering).

## Verification
Probes before the build: Node scripts against the real CLIs in temp folders (read-only or no file writes).

**PR 1, dev app** (`npm run dev:debug` + `scripts/cdp/cdp.mjs`, real Claude Code on Haiku, real key presses; Ctrl+Enter dispatched from the page because the driver has no modifier keys):
- Mid-turn steer: sent while a Glob step waited, the "Steering · read after the current step" tag showed; Claude read it right after the step and answered it in the same turn ("One Two Three OTTERSTEER", one "Worked for" line); the tag cleared.
- Late steer (sent while Claude wrote its final text): read as Claude's next turn and answered; with a Ctrl+Enter message queued at the same time, the queue waited for that answer and then sent ("KILOSTEER", then "LIMAQUEUED"). The first two runs of this test found and fixed: the history reload after "done" dropped the unread steer, and the gap between Claude reading it and its next turn let the queue fire and stop the CLI.
- Queue: sent by itself when the reply ended; Steer now; delete; Stop holds the queue ("held, the last reply was stopped") and returns an unread steer to its front (Claude never got it, checked in the session file).
- Codex (not steerable in PR 1): Enter queued the message; Stop held it.
- T-111: after Stop and a new message, the callout read "Keep going on Haiku 5.5" instead of `<synthetic>`.
- Checks: 819 Rust tests, clippy, `cargo fmt --check`, typecheck, ESLint, Prettier, build.
- `qa-checker`: all checks passed. `code-reviewer`, three rounds: round 1 found the drain race (#1, #2, real), stale values in the drain callback (#4), small leaks; round 2 confirmed the fixes and found a queue that could stall if the CLI ended without reading a steer (now: 15 s after the reply, an unread steer goes back to the front of the queue) and a too-wide turn-start check (now only our own steer ids). Left on purpose: a manual send in the instant after Claude read a steer but before the hub heard it can resend that steer; the queue sends only while its chat is open; a queued skill command loses its "Sent to Claude Code as the … skill" card.
- Not tested: light theme, narrow window, the 15 s expiry path (needs a CLI that dies after "done"), Hub chats on Local / API models (they queue like Codex), a steer with attachments (refused with a note by design).
