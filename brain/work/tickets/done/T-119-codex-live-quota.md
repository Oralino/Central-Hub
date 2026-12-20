# T-119: Codex quota card lags behind the Codex app

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-15 · **Closed:** 2026-12-15
- **GitHub Issue:** -

## Summary
The Codex quota card showed 97% left while the Codex app showed 89%. It was read only from the last session file (written when a Codex turn runs) or a notification during a hub chat, so use elsewhere never showed. Also, the free plan's single 30-day window was labelled "weekly".

## Cause
T-114 reads Codex's quota only from session files and `account/rateLimits/updated` notifications. Neither is sent when Codex is used outside the hub.

## Decision
- `probe_codex_live` (`usage/quota.rs`) asks a short-lived `codex app-server` for `account/rateLimits/read`, stores it like a live notification, reuses it for 30 s, and falls back to the session files on any failure. It stops waiting on any reply to the request (a signed-out account does not wait out the 10 s limit) and is skipped under `cfg(test)`. Free: no model request.
- Window names come from the window length Codex reports, not the plan name: a long window of 14 days or more is "monthly" (`QuotaPool.long_window`), else weekly. A free plan sends one 30-day window; paid plans send 5-hour plus weekly (covered by a test with the documented sizes, not a live paid account). Rejected: switching on `planType`, which would break on plan types we cannot test.

## Changes
- `src-tauri/src/usage/quota.rs`, `model.rs`, `tests.rs`
- `src/usage/api.ts` (`longWindowName`), `UsageView.tsx`, `src/components/UsageDialButton.tsx`, `src/home/HomeSidePanel.tsx`, `src/chats/quotaHelper.ts`
- Branch `fix/T-119-codex-live-quota`; commit `476c59c` fix: read Codex quota live and label the free plan's 30-day window monthly (T-119). Shipped in one PR with T-120.

## Verification
- Dev app (`dev:debug`): `get_provider_quotas` returned 89% with `longWindow: "monthly"`, matching the Codex app; a repeat call came from the cache. Usage tab tile and Codex card show "Monthly window".
- `code-reviewer`: 2 findings fixed (early exit on any reply, probe skipped in tests); the second change (label) was not re-reviewed. `qa-checker`: clippy, fmt, cargo test on the first version. After the label change: typecheck, lint, clippy, usage tests.
- Not tested: a paid Codex account, the chat chip and Home side panel on screen, a signed-out Codex, light theme, narrow window.
