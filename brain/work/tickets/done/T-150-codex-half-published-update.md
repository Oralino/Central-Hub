# T-150: A Codex update can leave Codex unable to start

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-22
- **GitHub Issue:** -

## Summary
After an automatic update Codex showed "Version unknown", `codex --version` failed with
`Missing optional dependency @openai/codex-win32-x64`, and Central could not repair it.

## Cause
OpenAI published the `@openai/codex` 0.180.0 launcher at 20:52 and its Windows program package
(`0.180.0-win32-x64`) at 21:03 (local time). Central installed at 21:02. npm skips an optional
dependency it can't get without failing, so the launcher was left without its program. With no
readable version, the next check offered no update, so there was no way out from Central.

The npm log of that run had rotated away, so the failed download itself is inferred from the
times and the missing package. Central's own update log had been overwritten by the updater
tests, which wrote to the same file in `%TEMP%`.

## Decision
- A new version of an npm Codex counts only once the registry also has this PC's program
  package; until then the check reports that it is still being published.
- If an update leaves Codex without its program, the previous version is installed again.
- An npm Codex with its program missing is offered the newest version although its own can't be
  read, so the automatic update or "Update now" repairs it. Judged by the file being there, not
  by a failed `--version`, which can also just time out.
- The updater test writes its logs to a temporary folder.
- Rejected: waiting a fixed time after a release (still a guess), and reinstalling whenever the
  version can't be read (a timeout would download about 500 MB).
- Not covered: the first install from Settings > Tools does not wait for the program package; a
  broken result is repaired by the next check.

## Changes
Branch `fix/T-150-codex-half-published-update`, [PR 143](https://github.com/Oralino/Central-Hub/pull/143); the fix is commit
`66f0312` (`fix: don't leave Codex broken by a half-published release`).
- `src-tauri/src/tools/updates.rs`
- `src/settings/toolUpdate.ts` (shows why an update is offered), `tests/settings/toolUpdate.test.ts`

## Verification
- Checks: typecheck, lint, format check, `npm test`, build, `cargo fmt --check`, clippy with
  warnings as errors and `cargo test` (1095 passed, 14 ignored).
- Dev app, against this PC's broken Codex, with auto-update switched off for the run and back on
  after: "Check for updates" reported Codex as broken with 0.180.0 available, the other tools as
  up to date, and Settings > Tools showed the reason and "Update now" (dark theme).
- Review (team reviewer, local Qwen): its bug claim, a wrong registry address, is false
  (`codex/0.180.0-win32-x64` answers 200, the address it proposed 404). The program path it
  asked to check matches the real 0.179.0 package. Its other points are rare cases left as they
  are: an install that loses the whole package folder but keeps the shim, and a broken install
  that keeps failing is downloaded again at each 6-hour check.
- Dev app, second run (auto-update off for the run, back on after): a real click on "Update now"
  reinstalled the broken Codex; it went from "Updating" to "Up to date" at 0.180.0, and
  `codex --version` prints `codex-cli 0.180.0`.
- Not tested: the rollback, the unattended repair with auto-update on, and a release that is
  still being published (unit test only); light theme.

## Closed
Merged in [PR 143](https://github.com/Oralino/Central-Hub/pull/143). Commits:
- `66f0312` fix: don't leave Codex broken by a half-published release (T-150)
