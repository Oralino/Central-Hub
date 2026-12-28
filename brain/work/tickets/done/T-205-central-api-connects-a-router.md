# T-205: Central API connects your own router

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-28 · **Closed:** 2026-12-28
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
- **Slim chats** (owner, 2026-12-28): a Claude Code chat opened with about 24,000 tokens, which Groq, Cloudflare and OVHcloud refused outright. On Central API it now gets the tools for files, commands and the web, the project's rules and the short chat guide. Left out: the owner's global rules, MCP servers, skills, subagents, the team's tools, auto memory and the longer guides. The answer limit is 16,000 tokens instead of 32,000, as Groq takes 16,384. The Rules list of such a chat shows only what it gets, and Settings says so. Other models keep the full start. Build-job workers on Central API only get the lower answer limit.
- **Release notes:** Release Please lists every commit since 0.1.15, also reverted ones. `last-release-sha` in `.github/release-please-config.json` makes 0.1.16 start after #173. It must go after that release: [T-206](../open/T-206-remove-last-release-sha.md).
- **Phone:** the state can be read; connecting and disconnecting ask for confirmation, like the other keys.

## Changes
Branch `feat/T-205-central-api-connects-a-router`. New: `providers/central_api.rs`, `src/settings/CentralApiSection.tsx`. Changed: `providers/freellm.rs`, `claude_backend.rs`, `chats/` (`runs.rs`, `backends.rs`, `hub.rs`, `threads.rs`), `store/` (`model.rs`, `rosters_file.rs`), `orchestrator/launchers.rs`, the phone policy, the model menu, roster, job and usage names.

Merged in PR #176. Commits:
- `13738ea` chore: start the 0.1.16 release notes after the removed router (T-205)
- `929f244` fix: keep the team choice and the stop rule in slim chats (T-205)
- `80d6380` feat: start Claude Code chats on Central API slim (T-205)
- `90dfd3a` feat: move the roster to Central API and document it (T-205)
- `778a480` fix: keep the router's key with its address, and offer FreeLLMAPI only (T-205)
- `d068441` feat: connect FreeLLMAPI or OmniRoute as Central API (T-205)
- `662f916` docs: plan Central API as a connected router, with a mockup (T-205)
- `c762b26` revert: remove Central's own API router (T-193 to T-200) (T-205)

## Verification
- **Dev app over the debug port, with a stand-in for FreeLLMAPI on 127.0.0.1:31415** (both of its APIs, wants one key): a wrong key is refused, nothing is saved and what was typed stays; the right key connects, and only its last four characters show. Claude Code tools and plain chats both answer through it with model `auto`. The model menu shows one entry and picks it. With the stand-in stopped, the menu and Settings say so. Another address without a new key gets no key; a plain `http://` address on the network is refused; disconnecting deletes the key, and a chat then says to connect. The owner's roster member moved over, in the file too, and its editor offers only `auto`. Test chats archived.
- **Real FreeLLMAPI on this PC** (392 models, owner's key, removed again): connects, refuses a wrong key, a plain chat answers in 4 s. "Read my junior new grad resume" with a made-up resume and Claude Code tools: before the slim start 2 minutes until the first step, and neither of two chats pasted it; after it both did, in 18 s and 9 s. FreeLLMAPI counted 8,000 tokens a request instead of 23,800. Free models vary by the hour, so part of that is luck.
- **Slim start with the stand-in:** project `CLAUDE.md` and `AGENTS.md` arrive, the global file, MCP servers and skills don't; also in Plan mode and for a second message.
- **Checks:** `cargo fmt --check`, clippy, Rust tests (1,199 passed, 0 failed, 14 ignored), lint, format, typecheck, build, frontend tests (236 passed).
- **Review (Sonnet 5.6 through the team, read only):** six findings, then two smaller ones on the fixes, all fixed. The slim start got its own review: a "No team" choice was forgotten, the rule about stopped requests was missing, a project file that repeats the global one was skipped, and `~/.claude/rules` still loaded. All fixed and tested, not reviewed again; that `~/.claude/rules` stays out was not probed.
- **Not tested:** a build job on Central API, the phone, light theme, a narrow window, the packaged build.
