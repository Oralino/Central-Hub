# T-019: Git timeout kills only git, and an interrupted merge is not aborted

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-10 · **Closed:** 2026-12-10
- **GitHub Issue:** -

## Summary
`workspace/git.rs` `run_git_with_timeout` kills only the git process on timeout, not its children (no Job Object), and a `try_wait` error leaves the child running. A merge stopped by the timeout leaves `MERGE_HEAD`, so the next merge in `workspace/mod.rs` `merge_task` fails as dirty.

## Cause
Found in the review of the T-012 fixes; not yet worked on.

## Decision
Re-exported `providers/process.rs`'s `Job` (`pub(crate)`) and updated `run_git_with_timeout` to assign each spawned `git` process directly to a kill-on-close `Job` right after `cmd.spawn()` (handling `early_status` if it already exited), avoiding `CREATE_SUSPENDED` + `CreateToolhelp32Snapshot` overhead that slowed parallel `git` test calls by ~3-5x. Added `-c gc.auto=0` so `Job` termination never kills detached auto-gc repacks, bounded stdout/stderr pipe reads via `mpsc::channel` + `recv_timeout`, and terminated the job on normal exit, timeout, and `try_wait` errors. Updated `JobWorkspace::merge_task` / `merge_task_with_timeout` to capture `pre_merge_head` and run `recover_interrupted_merge` on merge errors (clearing stale `index.lock`, running `git merge --abort` when `MERGE_HEAD` exists, and running `git reset --hard` + `git clean -fd` in `_merge` if dirty or `HEAD` moved).

## Changes
- `src-tauri/src/providers/process.rs`: re-exported `Job` as `pub(crate)`.
- `src-tauri/src/workspace/git.rs`: Job Object lifecycle + `-c gc.auto=0` + bounded pipe drain + `run_git_with_identity_timeout` + `run_git_with_timeout_kills_child_tree_on_timeout` test.
- `src-tauri/src/workspace/mod.rs`: `merge_task_with_timeout` + `recover_interrupted_merge` + `interrupted_merge_is_aborted_so_next_merge_succeeds` test.
- Branch `fix/T-019-git-timeout-job-object`.

## Verification
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` (`193 passed; 0 failed; 3 ignored`) passed on the final edit.
- `code-reviewer` approved the final diff with no bugs, regressions, or data-loss/security issues.
- `npm run typecheck`, `npm run build`, and `qa-checker` secret/leftover checks passed (no frontend files changed).
