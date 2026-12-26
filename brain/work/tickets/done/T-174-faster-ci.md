# T-174: CI takes over six minutes

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
A CI run took 6.2 to 7.6 minutes. The owner asked why and for a faster one, with every check kept.

## Cause
Everything ran one after another in one job. In a run of 384 s: running the Rust tests 141 s (many create git repos, worktrees and processes, slow on Windows), compiling them 61 s, clippy 53 s, frontend checks 35 s, setup about 90 s. The Rust cache was a full hit, so it wasn't the cause.

## Decision
- Three parallel jobs: `frontend`, `rust-lint` (format, clippy) and `rust-tests`. The Rust jobs use an empty `dist` folder, so they don't wait for the frontend build.
- A final job named `check`, which `main`'s branch rule requires. It fails unless all three succeeded, also when one was cancelled or skipped.
- No debug info in CI builds; the tests' temp folder is on the runner's work drive.
- Not done: splitting the Rust tests over two machines (only if this is still too slow).

## Changes
Branch `chore/T-174-faster-ci`. `.github/workflows/ci.yml`, `CLAUDE.md`. PR https://github.com/Oralino/Central-Hub/pull/161, commit `644a8ea` ci: run the checks in parallel jobs (T-174).

## Verification
Runs on GitHub, first job start to last job end:

| Run | Total | frontend | rust-lint | rust-tests |
|---|---|---|---|---|
| Before (one job, cache hit) | 384 s | - | - | - |
| After, no cache for the tests | 286 s | 94 s | 100 s | 275 s |
| After, all caches hit | 244 s | 79 s | 75 s | 232 s |

- Running the Rust tests took 94 and 114 s, 141 s before; compiling them 56 s, 61 s before. One or two runs each, so read them as rough.
- All 1,129 Rust tests ran. A cancelled `rust-tests` job made `check` fail, as it should.
- Review: GPT-6-Luna (Codex), one inaccurate comment, fixed.
- Not tested in the dev app: the change touches only the GitHub workflow.
