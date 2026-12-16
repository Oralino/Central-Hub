# T-122: A message sent after idle vanishes until the chat is reopened

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-16 · **Closed:** 2026-12-16
- **GitHub Issue:** -

## Summary
In a Claude Code chat whose last reply left a background task running, a message sent after the app sat idle did not show in the chat. Swapping to another chat and back showed it.

## Cause
1. A reply that leaves background tasks keeps its CLI process alive (T-055). The next send ends that process tree (`stop_background_of`, `src-tauri/src/chats/runs.rs`) and starts `claude --resume`.
2. On resume, Claude Code reports each killed task with a `system/task_notification` ("didn't finish before the previous session ended"). Then, before it reads the prompt, it answers those notices with an empty `result` (`num_turns: 0`).
3. The parser skipped that empty result only when the notice had `reason: "unfinished_at_resume"` (`src-tauri/src/providers/claude_cli.rs`). Claude Code 2.1.334 no longer sends `reason`, so the empty result went out as the reply's `done`.
4. On that `done` the chat reloaded its history. The CLI had not written the new message to the session file yet (2 s later in a repro, 8 s later in the owner's chat at 08:33:10 → 08:33:18 UTC). The history's last message was the previous reply, so `clearItems` removed the live copy of the message. The real reply then streamed in as the CLI's "own next turn" (T-100) with no message above it, and the message only showed on a later reload.

Evidence: the owner's session file showed a "stopped" task notice about 1 s before the owner's message at each return after idle (05:28:50, 06:08:17, 08:33:09 UTC). A throwaway repro (Claude Code 2.1.334, haiku) gave this order: two notices with no `reason` field, `init`, an empty `result` with `num_turns: 0`, `init`, the prompt's replay, the reply, then the real `result`.

## Decision
- Parser: a `task_notification` that arrives before the process's first `system/init` is the resume notice. The old `reason` field still counts too. A task that ends during a run is reported after `init`, so a later zero-turn result (a local slash command) still ends that run. Rejected: dropping every zero-turn empty result, which would hang a real zero-turn reply; matching the notice's summary text, which is brittle.
- The skip ends once the turn streams (the first `stream_event` or `assistant` line), so a notice with no empty result after it can't swallow the turn's real end (review finding).
- Rejected after review: a frontend guard in `ChatView.tsx` that kept the live items when the reloaded history didn't hold the newest sent message yet. Slash commands and skills (`/compact`) are never in Claude Code's history as typed, so that guard would never pass for them and the reply would show twice until the chat was reopened. A read steer or a model switch could do the same. The parser fix removes the early end itself.
- Codex and Antigravity checked, not affected: only Claude Code's parser reports background tasks, which is the only thing that keeps a process alive after its reply (`process.rs`). Codex and Antigravity runs end with their reply, so a resume never finds a killed task. Their end event comes only from their own turn (`turn/completed` filtered to the run's thread; the answer to prompt id 100).

## Changes
Branch `fix/T-122-resume-notice`, PR #118 (https://github.com/Oralino/Central-Hub/pull/118). Commits: `021317a` fix: keep a message sent after idle on screen by recognising Claude Code's new resume notice (T-122); `4a8fb68` docs: link PR #118 in the T-122 ticket (T-122). Merged as `1d567b9`.
- `src-tauri/src/providers/claude_cli.rs`: `init_seen` flag; the resume notice is matched by `reason` or by arriving before `init`; the skip ends when the turn streams. Three tests, built from the real 2.1.334 output.
- Also closes T-121 (moved to `done/`, indexes updated) and opens T-123.

## Verification
Run on 2026-12-16:
- CLI repro outside the app (throwaway session in a `t122` folder under `%TEMP%`, Claude Code 2.1.334, haiku): with one and with two killed background tasks, both notices come before `init` with no `reason`, followed by one empty `result` with `num_turns: 0`.
- Dev app (`npm run dev:debug`, driven with `cdp.mjs`), in a throwaway Claude Code chat in `C:\Documents\Script\cx-t122-probe` (chats under `AppData\Local\Temp` are hidden from the sidebar). Its reply started `sleep 900` in the background, then a message was typed and sent with real clicks and keys. A 100 ms DOM recorder and a `chat-event` listener showed: the message on screen from the moment it was sent and throughout; the new run sent `started` twice with no `done` between them; the only `done` came after the real reply ("hello3"); the background task was ended. Run before and after the review fixes, with the same result.
- Not reproduced in the app: the broken behaviour before the fix (the parser tests cover it, and the owner's session file shows it). Not tested: Claude Code versions older than 2.1.334 in the app (their `reason` field is still matched and covered by the old test), light theme and narrow window (no UI change).
- QA (`qa-checker`): format, lint, typecheck, build, `cargo fmt --check`, clippy and `cargo test` (874 passed, 875 after the review fix) all pass; no secrets or debug leftovers; all ticket links resolve.
- Review (`code-reviewer`): the parser change is right for the 2.1.334 sequence. The frontend guard had a real bug (slash commands, see Decision) and was removed; the skip flag now ends when the turn streams, with a test. Accepted as is: any notice before `init` counts as the resume notice (no other case found).
