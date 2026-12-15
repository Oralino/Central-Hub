# T-091: PR and CI loop

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-13 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
A finished job can now go to a pull request without leaving the app.
The Review tab of a job shows a 5-cell strip (Review, QA, PR, CI, Merge), the job diff with line comments, an editable PR title and body built from the task summaries, the PR's CI checks and a Merge button.
Every step is a user click. Phase 2 of 5 of the roadmap prototype (T-090 to T-094, stacked local branches).

## Decision
- **One GitHub module:** `src-tauri/src/github/` holds the `GitHubApi` trait, the real `GhCli` (shells out to `gh` and `git push`) and a test-only `FakeGitHub`. Nothing else spawns `gh` or pushes.
- **Account:** only the account name is stored, per repo, in app settings (`githubAccounts`). The token is read with `gh auth token -u <account>` at call time and goes only to the child process environment.
- **Polling, no webhooks:** a thread polls the checks every 30 seconds while a PR is open.
- **Merge is user-only:** a Tauri command that re-reads the checks and refuses unless all are green. No hub or MCP tool mentions PRs or merging (tested).
- **Finished jobs cannot be Blocked** (T-090 rule, tested). A failing CI therefore shows as a "Needs you" row ("CI failed: <check>") plus a toast, not as a Blocked job. "PR ready to merge" is a new notification kind.
- **Send to agent gap:** workers take one prompt per run and a finished job takes no new tasks. The message is delivered as a new task only while the job is live with a free worker; otherwise the UI shows the exact text to paste into the open chat. A real "resume a finished job's worker on its branch" needs engine work (follow-up).
- **Overlaps:** T-090 (Blocked, notifications), T-065 (diff and comment UI reused), T-043 (job snapshots, `pr` and `ci` fields with serde defaults).
- **Out of scope:** reviewer and QA agents (T-092), a privacy gate before push, security hardening.

## Changes
Branch `feat/T-091-pr-ci-loop` (local, from `feat/T-090-blocked-notifications`).
Backend: `github/`, Job `pr` and `ci`, `PrUpdated` event, `deliver_to_worker`, `prReady` notification.
Frontend: `src/review/`, Review tab in `JobsView`, `DiffArtifact` job mode, GitHub accounts card in Settings.
Screenshots: `brain/work/tickets/shots/T-091/`.

## Verification
- Local CI: format check, lint, typecheck, build, `cargo fmt --check`, clippy `-D warnings`, `cargo test` (533 passed, 12 ignored) all pass.
- Rendered in the browser dev mock: ready for PR, PR open with running checks, all green with Merge enabled.
- Not checked: any real `gh` call, push or PR (forbidden for this card), a real desktop toast.
