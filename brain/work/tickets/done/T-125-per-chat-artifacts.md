# T-125: Artifacts belong to the chat that opened them

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-16 · **Closed:** 2026-12-16
- **GitHub Issue:** -

## Summary
A mockup that one chat's agent opened in the browser showed up in the side panel of whatever chat the owner was looking at. The owner also wants the whole artifacts panel kept per chat: code, changes, files, history, terminals, browsers, task output and agent logs.

## Cause
Nothing in the browser chain knew which chat a call came from:
1. One browser MCP server, one token and one config file for every chat (`browser/mcp.rs`), so a tool call carried no chat.
2. The core drove one "active" browser, the page last visible in the panel (`browser/mod.rs` `current_page`), whichever chat's agent called.
3. `browser://open` carried only a URL. App gave the new browser to the chat in front (`browserOwner`, set when the tab got focus).
4. The artifacts store was one list for the app. Folder artifacts (code, diff, tree, git, terminal) showed in every chat on that folder, so two chats in one folder shared them.

So an agent in chat B either opened its page in chat A's panel or navigated chat A's open browser away.

## Decision
- **Calls name their chat run.** The browser MCP config sends `X-Hub-Run: ${CENTRAL_HUB_RUN:-}`; Claude Code fills it from each process's environment (checked with the real CLI on 2026-12-16: set, it arrives; unset, it is empty). `cli_start` puts the run id in that variable, so `launch` now hands its `start` closure the run id. `ChatRuns::browser_owner` turns a run into the panel's chat key `<tool>:<chat id>`, from a reply in flight or one whose process still waits on background tasks. A call that can't be tied to a chat (unknown run, a chat with no id yet) is refused with a message. It never falls back to the chat in front or the page last visible: guessing was the bug, so the old "active page" is gone.
- **Antigravity** reads a per-folder MCP config (`browser/agy.rs`) and can't carry a per-run value. Its calls (no header) belong to the only Antigravity reply running when exactly one runs; with none or several running they are refused. Rejected: a folder header, because two Antigravity chats in one folder still share the file.
- **One browser per chat in the core.** The panel tells the core each browser's owner (`browser_open`'s `owner`, `browser_set_owner` when a new chat's tab moves to the created chat). A call from a chat only finds that chat's pages, the one shown last first, and `browser://open` carries the owner. A discarded page of that chat's (T-079) loads again, hidden, since its tab may sit in a chat that isn't in front. A browser out of sight is created at the panel's last size (1280x800 at first), not 1x1, so its agent's page lays out normally. Agent step and pause events carry the page id, so only that browser's strip shows them, and the owner's pause holds only that browser's agent (it was one switch for the app).
- **Every artifact has an owner** (`Artifact.owner`: a chat key, `new` for a new chat, `jobs` for the Jobs drawer). `openArtifact` takes an owner, by default the chat in front (`setFrontOwner`, set by App). Ids are `<key>@<owner>`, so the same file in two chats is two artifacts with their own versions, and the close check still finds terminals by their `terminal:` prefix. A new chat's artifacts move to the chat once it exists (`moveArtifacts`, from ChatView's `onOpenChat` with the created chat only, so opening another chat leaves them alone), ids unchanged. A deleted or archived chat's artifacts close (`closeArtifactsOf`).
- **Showing.** The side panel shows the chat's own artifacts. Something opened for a chat that isn't in front waits and comes to the front when that chat is opened. Other chats' browsers stay mounted, hidden, on every screen (a hidden host off the chat screen), so their agents can use them. The Jobs drawer shows only what was opened from Jobs.
- **Known limits:** a chat that switched models (T-046) is a new chat key per segment, as the sidebar row and the side panel's open state already are, so tabs opened before a switch stay with the earlier segment. A browser the owner opened by hand in a new chat moves to the chat when it gets its id; an agent call in that first reply that lands before the move opens a second browser (reviewer, unsure, not fixed). Parking a browser (leaving the chat screen) unmounts its tab and so resumes a paused agent, as closing it did before.

## Changes
- Merged in PR #120 (2026-12-16).
Branch `fix/T-125-per-chat-artifacts`.
- `src-tauri/src/browser/mcp.rs`, `orchestrator/hub_mcp.rs`: `X-Hub-Run` header in the config, parsed into `ParsedRequest.hub_run`, resolved to a caller.
- `src-tauri/src/chats/runs.rs`: `ChatRuns::browser_owner`; `launch` passes the run id to `start`; `cli_start` sets `CENTRAL_HUB_RUN`; test `a_browser_call_belongs_to_its_runs_chat`.
- `src-tauri/src/browser/mod.rs`: page owners, `current(owner)`, `browser_set_owner`, owner on `browser://open`, page id on `browser://agent`, discarded page reload. `lib.rs`: command registered.
- `src/artifacts/store.ts`: `owner`, `key`, `setFrontOwner`, `moveArtifacts`, `closeArtifactsOf`, `artifactsSnapshot`. `browserEvents.ts`, `api.ts`, `devMock.ts`, `BrowserArtifact.tsx`, `ArtifactPanel.tsx`, `review/ReviewTab.tsx`, `components/usePanel.ts` (one `new` constant), `App.tsx`.
- `tests/artifacts/store.test.ts`; Rust tests `a_browser_call_belongs_to_its_runs_chat`, `a_pause_holds_only_its_own_browser`, `a_chat_finds_only_its_own_browsers_newest_first`.
- `brain/engineering/ARCHITECTURE.md`: artifacts and browser routing.

## Verification
- Checks (final code): `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build`, `npm test` (75 pass, 4 new), `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (875 pass). Two timing tests each failed once in a full parallel run and pass alone 3 of 3 (`orchestrator::review_tests::a_task_reaching_review_blocks_the_job_with_the_review_prompt`, `providers::process::tests::idle_runs_are_stopped`); neither touches this change, and the last full run passed.
- Claude Code fills `${CENTRAL_HUB_RUN:-}` in an `--mcp-config` header from the process environment: checked with the real CLI and a logging server (set: the run id arrived; unset: empty).
- Dev app (`npm run dev:debug`, driven with `scripts/cdp/cdp.mjs`):
  - Two chats in the same folder: Files opened in chat 1 doesn't show in chat 2, and is back when chat 1 is reopened.
  - The bug itself: a throwaway new Haiku chat (in a scratch folder) asked to `browser_navigate` to a local test page while chat 1 was in front. Its browser was created for its own chat (`claudeCode:<its id>`), chat 1's open browser was neither reused nor navigated, chat 1's tabs didn't change, the agent got the page title back, and the Browser tab came to the front when the test chat was opened. A second message to that chat, sent while chat 1 was in front, reported `Scroll: 0 of 800 px` (the hidden page has a real size, not 1x1).
  - Jobs screen: no chat tabs in the drawer; both chats' browsers stayed mounted, hidden.
  - Direct calls to the browser MCP server: an unknown run tag and a call with no tag (no Antigravity reply running) are refused with their messages and change no panel.
  - A browser tab opened on the new-chat screen stays with the new chat when an existing chat is clicked (was moved to it before the review fix).
  - Deleting the test chat from the sidebar closed its browser; the test chats were deleted afterwards.
- Pause (after the review of the private merge, see below): a throwaway chat opened its browser, that browser was paused (`browser_agent_pause` from `cdp.mjs eval`), the agent's next `browser_read` waited with the strip showing "Paused · the agent waits for you", and finished after the strip's Resume agent button. The test chat was deleted afterwards.
- Not tested in the app: the owner's pause across two chats running at once (unit-tested, `a_pause_holds_only_its_own_browser`); Antigravity with exactly one reply running (unit-tested in `a_browser_call_belongs_to_its_runs_chat`, no live Antigravity run); light theme and a narrow window (no visual change).
- Review: Opus `code-reviewer` found 8 (2 bugs, 3 should fix, 3 consider) and no deadlock or secret exposure. Fixed: hidden 1x1 pages, tabs moving to any chat opened after a new chat, the app-wide pause, the untagged fallback driving any chat's browser, removed chats' artifacts lingering, the refusal wording, the render-time owner (now a layout effect) and the two `new` constants. Not fixed: the rare second browser in a new chat's first reply (above).
- Second review (Opus, of the merge into the private build): no bugs; found that the pause was checked before the turn lock, so a pause landing just before an agent call didn't stop it. Fixed: `take_turn` checks the pause while holding the turn and waits with the turn released.
- QA: Sonnet `qa-checker` passed every check (one known flake, passes alone); no secrets, debug leftovers or personal data in the diff; the run id variable holds only a run id.
