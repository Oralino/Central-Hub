# T-205: Central API connects your own router

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-28 · **Closed:** -
- **GitHub Issue:** -

## Summary
Central's own router over 21 providers (T-193 to T-201) was slow and unreliable on free models. The owner chose the simplest replacement (2026-12-28): connect a FreeLLMAPI or OmniRoute you already run, and use it as "Central API".

## Decision
- Revert pull request #173, which was never released. Kept from it: plain chats without the rule files (T-194) and the fixed Rust version (T-196). Kept from #175: the roster fix (T-202). Dropped: T-193, T-195, T-197 to T-201, and the unfinished T-204. Their tickets stay in the git history.
- **FreeLLMAPI only for now** (owner, 2026-12-28); OmniRoute can follow. The saved file names the router, so adding one needs no new format. The approved [mockup](../../../design/mockups/central-api-connect.png) still shows the choice; [as built](../../../design/mockups/central-api-built.png).
- The FreeLLMAPI connection from before (T-016, T-033, T-034) becomes "Central API": an address and a key in Settings > Providers, then one model, `auto`, in chats, jobs and rosters. FreeLLMAPI chooses the model.
- Nothing is saved until FreeLLMAPI answers and takes the key. The key is only in Credential Manager, and a saved one is never sent to another address. Outside this PC only `https://` works.
- The connection has its own file (`central-api.json`), so saving other settings can't undo it.
- Claude Code always gets a token, also when FreeLLMAPI needs none, so it never uses the owner's own sign-in there.
- Chats and roster members made on the removed router move to Central API by themselves. The roster file is rewritten once, so Central 0.1.15 can read it again.
- The owner's 19 provider keys of the removed router were deleted from Credential Manager on request (2026-12-28). Its `api-*.json` files in the app data are no longer read.
- **Phone:** the state can be read; connecting and disconnecting ask for confirmation, like the other keys.

## Changes
Branch `feat/T-205-central-api-connects-a-router`. New: `providers/central_api.rs`, `src/settings/CentralApiSection.tsx`. Changed: `providers/freellm.rs`, `claude_backend.rs`, `chats/` (`runs.rs`, `backends.rs`, `hub.rs`, `threads.rs`), `store/` (`model.rs`, `rosters_file.rs`), `orchestrator/launchers.rs`, the phone policy, the model menu, roster, job and usage names.

## Verification
- **Dev app over the debug port, with a stand-in for FreeLLMAPI on 127.0.0.1:31415** (both of its APIs, wants one key): a wrong key is refused, nothing is saved and what was typed stays; the right key connects, and only its last four characters show. Claude Code tools and plain chats both answer through it with model `auto`. The model menu shows one entry and picks it. With the stand-in stopped, the menu and Settings say so. Another address without a new key gets no key; a plain `http://` address on the network is refused; disconnecting deletes the key, and a chat then says to connect. The owner's roster member moved over, in the file too, and its editor offers only `auto`. Test chats archived.
- **Checks:** `cargo fmt --check`, clippy, Rust tests (1,197 passed, 0 failed, 14 ignored), lint, format, typecheck, build, frontend tests (236 passed).
- **Review (Sonnet 5.6 through the team, read only):** six findings, then two smaller ones on the fixes, all fixed. The last fixes were tested but not reviewed again.
- **Not tested:** the owner's real FreeLLMAPI, a build job on Central API, the phone, light theme, a narrow window, the packaged build.
