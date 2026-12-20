# T-114: Codex plan usage on the Usage tab and in the chat's usage chip

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-15 · **Closed:** 2026-12-15
- **GitHub Issue:** -

## Summary
Show the owner's Codex (ChatGPT) plan usage, the 5-hour and weekly remaining % and their reset times, on the Usage tab and in the chat box's usage chip, like Claude Code and Antigravity. This ticket covers the Rust side: `get_provider_quotas` returns a `codex` entry with one pool named "Codex". The UI is a separate task.

## Decision
- Two free sources, no process and no tokens: (A) the last `token_count` line with `rate_limits` in the newest Codex session files (`~/.codex/sessions/.../rollout-*.jsonl`, last 512 KB of the newest 5 files); (B) the app-server's `account/rateLimits/updated` notification during a hub Codex chat, kept in memory. The newer reading wins. Both spellings (snake_case and camelCase, `resets_at` and `resets_in_seconds`) are accepted.
- Windows are matched by length (<= 360 min five-hour, >= 1440 min weekly); a window that has reset shows as 100%, as for Claude Code. With no reading (also API-key sign-in, which has no plan limits) the card says to send a Codex chat message.
- Rejected: a probe process that spends tokens (as Claude Code's "Check now" does); the readings are already written by every Codex run.
- Seen on this PC: a free plan reports one window of 43200 minutes, shown in the weekly slot.

## Changes
- Merged in PR #105 (2026-12-15).
`src-tauri/src/usage/quota.rs`, `src-tauri/src/usage/tests.rs`, `src-tauri/src/chats/codex.rs` (`session_files` is `pub(crate)`), `src-tauri/src/providers/codex_app_server.rs`. Branch `hub/job-1797313197-1-task-3`.

## Verification
To be filled in by the lead (dev-app test through the debug port, QA, review).
