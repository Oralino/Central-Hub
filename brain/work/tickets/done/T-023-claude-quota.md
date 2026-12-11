# T-023: Show Claude Code quota percentages

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
The Usage tab says "Claude Code CLI does not expose quota percentages." Goal: show the 5-hour and weekly usage of the owner's Claude plan.

## Decision
Claude Code 2.1.334 prints a `rate_limit_event` in `claude -p --output-format stream-json` output whose `rate_limit_info.unifiedWindows` holds `five_hour` and `seven_day` with `utilization` (0 to 1) and `resetsAt` (Unix seconds). Checked 2026-12-11 on a one-word haiku run: 0.11 and 0.42.
- Every Claude Code run the hub makes (chats, jobs) records the latest reading. No credentials are read.
- A "Check now" button on the Usage tab runs a tiny `claude -p` probe for a fresh reading (owner approved spending a few tokens, 2026-12-11).
- Rejected: reading the OAuth token from `~/.claude/.credentials.json` and calling Anthropic's usage endpoint (a credential the hub must not handle, undocumented endpoint, a token refresh could sign Claude Code out); a statusline hook (it would change the owner's global Claude Code settings, and statuslines don't run in print mode).
- The field is version-dependent: older Claude Code versions send no `unifiedWindows`, and the card then keeps saying no reading is available.

## Changes
- `src-tauri/src/usage/quota.rs`: latest Claude reading (`note_claude_rate_limit`, `parse_claude_rate_limit`), `read_claude_quota` returns it, `check_claude_quota` probe; only the Antigravity entry is cached now.
- `src-tauri/src/usage/model.rs`: `ProviderQuota.as_of_ms`. `usage/mod.rs` + `lib.rs`: `check_claude_quota` command.
- `src-tauri/src/providers/claude_cli.rs`: `rate_limit_event` lines record a reading (no chat event).
- `src/usage/{api.ts,devMock.ts,UsageView.tsx}`: "as of" text, "Check now" button, local-time reset text.
- Probe: `claude -p --output-format stream-json --verbose --model haiku --no-session-persistence --system-prompt "Reply briefly." --tools "" --strict-mcp-config`, empty temp folder, API key env vars removed, via `process::start`, 60 s idle limit.

## Verification
- Unit tests in `usage/tests.rs` (real line: 0.11 to 89%, 0.42 to 58%; empty info ignored; one window; clamping).
- Real probe (ignored test `claude_probe_gets_a_real_reading`): 2.0 s, returned 81% / 57%.
- cargo fmt, clippy -D warnings, cargo test; npm typecheck, lint, format:check all pass.
- Code review (2026-12-11) fixes: the probe now polls for the reading every 200 ms and stops as soon as it lands, instead of waiting for the next stream event; a window whose reset time has passed shows as 100% left.
- Dev UI (mock): the Claude Code card shows the pool, "as of" and Check now. Branch `feat/T-022-sidebar-quota-antigravity`.
- Owner tested it in the running dev app on 2026-12-11. Screenshots: [T-022-031-shots](T-022-031-shots/).
