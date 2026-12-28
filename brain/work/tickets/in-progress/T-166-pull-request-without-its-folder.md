# T-166: A pull request stays "failed" when its folder is gone

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-25, **Closed:** -
- **GitHub Issue:** -

## Summary
Found with a real job after T-165 (deleted since, at the owner's request). The scratch repository's folder was deleted while its pull request was open with a failing check. Home, Needs you and the job keep saying that its checks failed, also after the pull request was closed on GitHub.

## Cause
`GitHub::refresh` (`src-tauri/src/github/mod.rs`) runs `gh` inside the job's folder. Without the folder every refresh fails, the poller only logs that, and the last state stays.

## Decision
`gh pr view`, `gh pr checks`, and `gh run view` (`check_log_excerpt`) fall back to `std::env::temp_dir()` and the saved PR URL (strictly validated by `valid_pr_url` as `https://<host>/<owner>/<repo>/pull/<number>`, with `--repo <host>/<owner>/<repo>` for `gh run view`) whenever the job's folder is gone. Permanent failures (not found, missing GitHub account, or a folder-gone failure that isn't transient) set `PrState::unreadable` instead of keeping stale CI failures; transient network/timeout/rate-limit/5xx errors keep the last known state. A new `dismiss_unreadable_pr` command (desktop-only in `phone/policy.rs`, refused while readable) sets `PrState::dismissed` so the PR leaves Home, Needs you, and the background poller; a successful manual refresh clears both `unreadable` and `dismissed` and restarts polling. Rejected: auto-closing or deleting the job's PR record on any error, which would lose state during offline blips.

## Changes
- `src-tauri/src/github/mod.rs` (`valid_pr_url`, `pr_read_target`, `pr_repo_slug`, `unreadable_reason`, `GitHub::refresh`, `GitHub::dismiss_unreadable`, `GitHub::check_log`, `watched_open_prs`, `dismiss_unreadable_pr` command) and `src-tauri/src/github/tests.rs`.
- `src-tauri/src/orchestrator/model.rs` (`PrState::{unreadable, dismissed}`), `src-tauri/src/notify/mod.rs` (`pr-unreadable:` Needs you row), `src-tauri/src/lib.rs`, `src-tauri/src/phone/policy.rs` (`dismiss_unreadable_pr` desktop-only).
- `src/review/` (`prUnreadable.ts`, `api.ts`, `devMock.ts`, `display.ts`, `PullRequest.tsx`, `ReviewAnswer.tsx`), `src/home/` (`HomeOverview.tsx`, `home.ts`), `src/jobs/` (`api.ts`, `devMock.ts`, `JobAnswer.tsx`), `src/needsyou/` (`NeedsYouView.tsx`, `devMock.ts`, `useNeedsYou.ts`).
- `tests/review/prUnreadable.test.ts` and `tests/home/home.test.ts`.

## Verification
- Automated tests: `cargo test --lib github` (34 passed, including folder-gone URL fallback, check log URL fallback, not-found/missing-account unreadable state, transient error preservation, dismiss/re-watch lifecycle, and legacy JSON compat), `npm test` (240 passed including `prUnreadable.test.ts` and `home.test.ts`), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `npm run lint`, `npm run typecheck`, `npm run build`.
- Dev app (`npm run dev:debug` + `cdp.mjs`): called `inv("dismiss_unreadable_pr")`, `inv("refresh_pr_checks")`, and `inv("pr_check_log")` against a finished scratch job without a PR — all wired and rejected cleanly with `"This job has no pull request."`. Not tested in the dev app: a live GitHub pull request whose local folder was deleted (covered by `github::tests` with `FakeGitHub` and removed temp dirs) or light theme.
- Independent review (`codex-qa-2` on Gemini Hydrogen): flagged `check_log_excerpt` passing an empty URL when the folder is gone; fixed with `pr_repo_slug` + `--repo` and confirmed resolved on follow-up review; QA searches clean.
