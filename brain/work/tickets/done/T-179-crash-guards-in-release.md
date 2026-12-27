# T-179: The crash guards did nothing in release builds

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
Four places catch a panic so one failure (an odd line from a CLI, a handoff, a Strata load, a model being readied) ends only that piece of work. In a release build any panic closed Central instead.

## Cause
The release profile set `panic = "abort"`, which ends the process before `catch_unwind` or a drop guard can run. Dev and test builds unwind, so nothing showed it.

## Decision
The setting is gone, and `lib.rs` refuses to compile if it comes back. Locks taken with `.lock().unwrap()` outside tests now recover from a poisoned lock like the rest of the code, or one caught panic would fail every later use. Rejected: removing the guards, since they protect long-running work. A panic in a thread without a guard no longer closes the app, so what such a thread leaves behind is handled in T-183.

## Changes
Branch `fix/T-176-keep-unmerged-work`. `Cargo.toml`, `lib.rs` and the files with plain lock unwraps. PR #164 (merged). Commits: acbe5c9 "fix: let crash guards work in release builds (T-179)".

## Verification
- `npm run tauri build -- --no-bundle` succeeds with the `compile_error!` guard in place, so the shipped build unwinds. The exe is 32.5 MB.
- All checks pass (1,136 Rust and 198 frontend tests). Review by Codex (GPT-6-Luna): no findings.
- Not tested: a forced panic in the release app, and its idle RAM (a release check).
