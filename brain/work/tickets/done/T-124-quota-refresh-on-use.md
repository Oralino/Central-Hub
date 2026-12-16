# T-124: Check a provider's quota only when it was used

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-16 · **Closed:** 2026-12-16
- **GitHub Issue:** -

## Summary
Every quota refresh reads all three providers. It runs `agy usage`, which also starts the owner's two Antigravity MCP servers (`ollama-mcp.mjs`, `gateway-mcp.mjs`), starts `codex app-server`, and reads Claude. It takes about 3.7 s. `ChatView` refreshes on every chat switch and when a reply starts and ends (`src/components/ChatView.tsx:287-297`), and the Antigravity reading is reused for only 30 s (`QUOTA_CACHE`, `src-tauri/src/usage/quota.rs:19`). So a message in a Claude Code chat starts `agy`, two MCP servers and Codex, up to twice.

Goal (owner, 2026-12-16): check quotas when they can have changed, and only for the provider that was used.
- Startup: check all providers.
- After a reply: only that chat's provider. A Claude Code chat never starts `agy` or Codex. Antigravity: one `agy usage` after the reply.
- Switching chats: no check; show the last reading.
- When a limit's reset time passes: one refresh of that provider.
- Usage tab refresh button (and opening the Usage tab): check all providers.

## Decision
- Claude Code and Codex need no program after a reply. Claude Code's card is the latest reading its runs report (`note_claude_rate_limit`). Codex's card is read on every request from the newest `rate_limits` in Codex's session files, which every Codex turn writes (`read_codex_session_quota`, no process). Both cards already show a window as full once its reset time passes (`apply_resets`).
- Backend decides, frontend only says "refresh" on the Usage tab. `get_provider_quotas` takes `refresh` (a list of providers). `agy usage` runs only when:
  - it was asked for;
  - it was never read (startup);
  - an Antigravity run ended anywhere (`note_agy_used`, set by both Antigravity parsers as a reply ends or fails: chats and job workers);
  - a non-available reading is over 60 s old (so a sign-in shows up);
  - a reset time passed (at most every 5 min).

  The Codex probe runs only when asked or never run. Asked-for and used re-reads keep a 5 s minimum gap.
- The cache lock is held only to decide; a second lock serialises `agy usage` runs, and a caller that waited reuses the run it waited for. Cached requests answer at once (7 ms in the dev app) while a run is going.
- Rejected after review: deciding in `ChatView` from the chat's tool. It missed model-switched threads, a new chat whose key changes, a reply that ended while another chat was open, and job workers. A timer (every few minutes) was rejected by the owner: check when it can have changed instead.

## Changes
Branch `feat/T-124-quota-refresh-on-use`, PR #119 (merged as `b037851`). Commits: `9fbcbe6` docs: open T-124 for quota checks only on use (T-124); `73bad32` feat: check a provider's quota only when it can have changed (T-124); `14ec89c` docs: close T-122 and note agy's background updater in T-123 (T-123).
- `src-tauri/src/usage/quota.rs`: `read_provider_quotas(roots, refresh)`, `agy_quota`, `agy_stale`, `agy_reset_passed`, `note_agy_used`; Codex probe only on request or first use. Removed `QUOTA_CACHE` and `CODEX_PROBE_CACHE` (30 s).
- `src-tauri/src/usage/mod.rs`: `get_provider_quotas` takes `refresh`.
- `src-tauri/src/providers/antigravity_acp.rs`, `antigravity.rs`: call `note_agy_used` as a reply ends.
- `src/usage/api.ts`, `devMock.ts`, `UsageView.tsx`: `getProviderQuotas(refresh)`; the Usage tab refreshes all.
- `src-tauri/src/usage/tests.rs`: tests for `agy_stale` and `agy_reset_passed`.

## Verification
Run on 2026-12-16 in the dev app (`npm run dev:debug`, `cdp.mjs`), with a process logger (every new process, its parent and command line) running the whole time:
- Startup: one `agy usage` and one Codex probe.
- Switching chats: no process started.
- Sending in a Claude Code chat (throwaway chat in `C:\Documents\Script\cx-t122-probe`): only `claude --resume`; no `agy`, no Codex.
- Usage tab: opening it and "Refresh quotas" each ran `agy usage` and the Codex probe.
- An Antigravity chat (throwaway, same folder, `agy acp`): the next plain request ran `agy usage` once (2.9 s); the one after answered from cache (7 ms).
- After the review fixes, re-run: startup, a chat switch, the Claude Code send, the Antigravity chat and the cached requests (the Antigravity line above is from this run). The Usage tab was tested only before the fixes; its code path (`refresh: ["antigravity","codex"]`) is unchanged by them.
- Checks: `npm run format:check`, `lint`, `typecheck`, `build`, `cargo fmt --check`, clippy and `cargo test` (874 passed) all pass.
- QA (`qa-checker`) on the first version: all checks passed; no secrets or debug leftovers; every caller matches the new signatures.
- Review (`code-reviewer`): stale non-available readings, the lock held during `agy usage`, and the frontend tool guess (several cases) were fixed as above. Codex staleness was checked: covered by the session-file reading. Accepted: a failed first Codex probe waits for the Usage tab (session files still update the card); a reset time that stays past costs one `agy usage` per 5 min at most.
- Not tested: an Antigravity reply that succeeds (Gemini quota at 0% today; a failed one takes the same `note_agy_used` path through `fail`), a job worker on Antigravity, a sign-in after a not-signed-in startup.
