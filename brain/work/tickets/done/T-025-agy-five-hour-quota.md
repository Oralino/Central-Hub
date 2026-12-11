# T-025: Antigravity 5-hour quota missing on the Usage tab

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
The Usage tab showed only the weekly Antigravity quota, with no 5-hour window and no reset times.

## Cause
agy 1.5.27 prints `agy usage` as tab-separated rows with "Five Hour" spelled out and the reset time as a bare RFC 3339 column, for example `Gemini Models	Five Hour Limit Remaining	100%	2026-12-11T10:02:42Z`. The parser (T-015) only knew "5-hour", "5 hour" and "5h", and read a reset time only after the word "reset".

## Decision
Also accept "five hour" and "five-hour", and take a bare `YYYY-MM-DDThh:mm:ssZ` column as the reset time; the Usage tab already shows such a time in local time. Older wordings still work.

## Changes
`src-tauri/src/usage/quota.rs` (`FIVE_HOUR_LABELS`, `extract_reset`), `src-tauri/src/usage/tests.rs`. Branch `feat/T-022-sidebar-quota-antigravity`.

## Verification
New test `parse_agy_usage_tab_rows_with_spelled_out_five_hour` uses the real output (both pools 100% for 5 hours, 56% and 50% weekly, three reset times, one row without). All usage tests, clippy and fmt pass.
