# T-010: Continue a Claude Code or Antigravity chat from the hub

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-10 · **Closed:** 2026-12-10
- **GitHub Issue:** -

## Summary
Reply to an imported Claude Code or Antigravity chat (T-009) from the hub's chat view, with the reply streaming in, a Stop button that leaves no orphan processes, and a per-chat permission picker (default "Accept edits"). The mockup was approved by the owner on 2026-12-10.

## Decision
- Each reply runs the tool's own CLI in print mode, resuming the chat by id: `claude -p --resume <id> --output-format stream-json --verbose --include-partial-messages --permission-mode <mode>` and `agy --conversation <id> --input-format stream-json --output-format stream-json [--mode <mode>] -p=`. The CLIs keep the chat's own model, history and session id, so the hub stays a thin front end.
- The prompt always goes on stdin, never on the command line: no Windows quoting or length limits, and nothing in a process list. `agy` takes one NDJSON line `{"event":"user","message":{"role":"user","content":...}}`; found by test on a throwaway chat, since `-p` with no value is rejected and the prompt as an argument has quoting limits.
- Process lifecycle: every run is spawned suspended with no window, assigned to its own Windows Job Object with kill-on-close, then resumed. Stop terminates the job, so the whole tree (node, MCP servers, shells) dies; a hub crash closes the handle and does the same. After a run ends, the job is terminated too, so nothing it started outlives it.
- Permission modes: Ask first = claude `default` / agy no `--mode`; Accept edits (default) = `acceptEdits` / `accept-edits`; Plan only = `plan` / `plan`.
- The chat id and folder come from the hub's own index (`ChatsState`), never from the UI; ids must be plain UUID characters so they can't be read as flags.
- Rejected: an interactive PTY session (heavy, needs terminal parsing); the Anthropic API directly (would not continue the CLI's own session file).

## Changes
Branch `feat/T-010-continue-chats`.
- Core: `src-tauri/src/providers/process.rs` (Job Object runner), `providers/claude_cli.rs`, `providers/antigravity.rs` (commands and line parsers), `providers/mod.rs` (`Refused` event, `PermissionMode`, `tool_detail`), `src-tauri/src/chats/runs.rs` (`send_chat_message`, `cancel_chat_run`, `chat-event`), `chats/mod.rs` (`ChatsState::summary`), `lib.rs`, `Cargo.toml` (`windows-sys` 0.61 features, already in the lockfile).
- UI: `src/chats/liveRuns.ts` (live items per chat), `src/components/ChatView.tsx` (approved view), `src/chats/api.ts`, `src/chats/devMock.ts`, `src/styles.css` (running dot).
- Docs: ARCHITECTURE, WALKTHROUGH "Continuing a chat from the hub", DESIGN "Continued chat".
- Commits:
  - `57724eb` feat: run Claude Code and Antigravity CLIs in a kill-on-close job (T-010)
  - `3b5680c` feat: continue Claude Code and Antigravity chats from the hub (T-010)
  - `d88bc22` docs: document continued chats and open T-010 (T-010)
  - `fd4d167` fix: keep Antigravity app chats read-only with a note (T-010)
  - this closing docs commit

## Verification
- `cargo test`: 80 pass (process tests start a grandchild that holds the output pipe and check that Stop and dropping the job both end it; idle and grace guards; parser fixtures from real runs; id and folder rules). Clippy with `-D warnings`, `cargo fmt --check`, `npm run build` clean.
- Real CLIs, throwaway chats (`cargo test real_cli_smoke -- --ignored`): Claude Code reply in 5 s, Stop closed the run in 30 ms; Antigravity CLI chat reply in 18 s, Stop in 32 ms. No `claude`, `node`, `bun` or `agy` process left afterwards.
- Packaged release app driven through the real UI over CDP: opened the throwaway Claude Code chat, a reply streamed with the running dot and Stop shown, the history reloaded with it; a second reply stopped mid-stream showed the Stopped line; no CLI processes left while the app stayed open.
- Review: free review (5 findings, all dropped after checking); `code-reviewer` found a live-items/reload bug keyed to the wrong chat, a follow-up refused during the 10 s exit grace, and three hardening points (panicking parser, sync command on the UI thread, a failed event subscription sticking). All fixed. `qa-checker`: build, lint, tests and secret scan clean.
- Idle RAM (release, window visible, 5 runs): 92.5 (first run right after the build), 85.5, 86.3, 85.8, 84.6 MB private working set; same as after T-009 (85.5-87.3) and under the 90 MB target.
- Antigravity app chats (tested with the owner's OK, 2026-12-10, on the oldest app chat, Plan only, one-word prompt): `agy --conversation` fails with "trajectory not found" and the app's transcript file was unchanged, so nothing was added. The CLI only continues chats whose transcript is in `~/.gemini/antigravity-cli/conversations/`. App chats are now read-only in the hub: `Transcript.canContinue` is false, the composer is replaced by the note "This chat was started in the Antigravity app, and the Antigravity CLI can only continue its own chats. Continue it in Antigravity.", and `send_chat_message` refuses them too. Checked in the dev UI.
