# T-203: One unknown value resets all settings

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-28 · **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
A `settings.json` holding one value an older Central doesn't know (a new theme name, for example) is set aside as a whole, and every setting goes back to its default, the cost and token limits included. Found while fixing T-202. A `settings.json.1796982683525.bad` from 2026-12-11 is on the owner's PC; whether it had this cause is not checked.

## Cause
`store::io::load_json_or_recover` treats a value it can't read as a corrupt file. T-202 fixed this for `rosters.json` only.

## Decision
`settings.json` is recovered value by value. What this version can't read keeps its default in use, stays in the file and is written back with each save, until the owner changes that setting. Unknown keys are kept too. The file is copied to a `.bad` copy before the first save after a recovery. A cost, token or worker time limit that can't be read would mean no limit, so new build jobs are refused until the owner sets it again. A file that is no JSON object is still set aside.

## Changes
Branch `fix/T-137-open-tickets`, PR #177 (`1f33995`, `32fe489`).
- `src-tauri/src/store/` (new `settings_file.rs`, `mod.rs`, `io.rs`, `backgrounds.rs`, `tests.rs`).
- `src-tauri/src/orchestrator/mod.rs` (`start_job`).

## Verification
- Automated tests: `cargo test` (1216 passed, including `store::tests` for key-by-key recovery, preserving unknown keys and unreadable values across saves, `.bad` backup copy before first save, theme background preservation, list cap guard, and `orchestrator::tests` for refusing `start_job` when a cost/token/time limit is unreadable), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
- Dev app (`npm run dev:debug` + `cdp.mjs`): backed up `settings.json`, injected an unknown key (`futureExperimentFlag`), an unreadable theme (`"future-neon-99"`), and an unreadable limit (`"costLimitUsd": "not-a-number"`), and started the dev app:
  - Logged `settings.json has values this version can't read; they are kept: costLimitUsd, theme. Limits now at their default: costLimitUsd`.
  - `get_settings` kept all other real settings intact (`workerPermissions`, `customThemes`, `githubAccounts`) while defaulting `theme` to `"dark"` and `costLimitUsd` to `null`.
  - `start_job` was refused with `"This version of Central can't read your cost limit, so a job would run without it. Set it again in Settings; you can turn it off after that."`
  - First `save_settings` created a `.bad` backup (`settings.json.<ts>.bad`) and preserved `futureExperimentFlag`, `"theme": "future-neon-99"`, and `"costLimitUsd": "not-a-number"` on disk; setting `costLimitUsd = 5` and saving updated `costLimitUsd` to `5` while still keeping the unknown key and unreadable theme.
  - Restored the byte-identical backup of `settings.json` and removed the test `.bad` file afterward.
- Independent review (`codex-qa-2` on Gemini Hydrogen): no findings; QA searches clean.
