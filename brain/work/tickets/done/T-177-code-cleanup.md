# T-177: Mock data in the release, copied helpers and huge functions

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
An audit found code that costs more than it gives: over 5,000 lines of browser mock data shipped in the release, at least six copies of the JSON load and save code, copied helpers, unused functions, and functions of 500 lines and more. It also found a bug in two of the copies: if `chat-worktrees.json` or `chat-backends.json` was locked for a moment at startup, Central began with an empty list and the next save replaced the records.

## Decision
- Mocks are chosen at build time (`import.meta.env.DEV`), so a release drops them. The browser mock in `npm run dev` works as before.
- One place reads and writes hub JSON files (`store/io.rs`). `JsonFile` refuses to save over a file it couldn't read, which fixes the bug above for every chat store.
- One `percent_decode` and one `now_ms`; unused functions removed.
- `switch_chat_model` and `launch_with_reservation` are split by what they do (`SwitchRequest`, `RunForwarder`, `run_backend`). App's side panel is `app/useChatPanel`, and ChatView's transcript, waiting lines, permission menu and scrolling are in `components/chat/`. Behaviour is unchanged.
- One leak fixed on the way: the file-drop guard never removed its `dragleave` listener.
- Kept: the git argument checks in the raw-model sandbox. Reviewer and QA workers there may run only `git` (`launchers.rs`), so those checks are what keeps them read-only. Writers keep `python` and `node`: they need them to run tests, and `cargo`, `npm` and `pytest` run project code anyway.
- Kept: the PowerPoint, design token and canvas viewers, which the owner uses, and Settings gets no note about writers running code (owner, 2026-12-26).

## Changes
Branch `fix/T-176-keep-unmerged-work` (its own commit). PR #164 (merged). Commits: 87b440a "refactor: drop mocks from the release, one JSON store, smaller functions (T-177)".

## Verification
- Release build: the mock strings are gone from `dist/assets`; the main bundle went from 1,453 KB to 1,309 KB.
- New tests: a store file that can't be read is never saved over (`backends.rs`, `io.rs`).
- Dev app over the debug port: the owner's chats, worktrees and jobs load; a new Claude Code chat in a scratch folder, then four model switches (new session with a handoff twice, back to an earlier session, full history in place); a message sent from the message box; Ctrl+K search; side panel shortcuts; every view opened; no page errors.
- Review by Codex (GPT-6-Luna) in two parts: one finding fixed (a locked `undo.json` or `chat-teams.json` could still be replaced), none on the refactor. The second part was a light pass (one tool step).
- Not tested in the app: switches to or from Hub, Codex and Antigravity chats, dragging tools from the rail, the update dialog, the browser mock.
