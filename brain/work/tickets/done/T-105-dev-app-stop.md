# T-105: Stop the dev app without killing the release app

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
`npm run dev:debug` could only be stopped with Ctrl-C in its terminal. An agent that starts it in the background has no such terminal, so it stopped the dev app with `taskkill /F /IM central-hub.exe`, which also killed the owner's installed Central Hub.

## Cause
No supported way to stop the dev app from outside its terminal, so a kill by image name was the nearest tool. Image-name kills hit every Central Hub on the PC.

## Decision
- `dev:debug` writes its pid to `central-hub-dev-debug.pid` in the temp folder and refuses to start while that pid is a live process (a second start would hide the first from the stop command).
- New `npm run dev:debug:stop` (`scripts/cdp/dev-debug-stop.mjs`) kills only that process tree, after checking the pid is a node process running `scripts/cdp/dev-debug.mjs` (guards against a stale file and a reused pid). If the check itself fails it kills nothing and exits 1; a stale file is removed.
- CLAUDE.md (Verification 1 and 4) and `scripts/cdp/README.md` forbid stopping the dev app by image name, port or `pkill`.
- Rejected: killing by the owner of port 9223 (also finds the wrong process if another tool uses the port) and a stop mode inside `cdp.mjs` (that script drives a running page; lifecycle belongs with `dev-debug.mjs`).

## Changes
`scripts/cdp/dev-debug.mjs`, `scripts/cdp/dev-debug-stop.mjs` (new), `scripts/cdp/README.md`, `package.json`, `CLAUDE.md`. Branch `fix/T-105-dev-app-stop`.

Merged in PR #99.

## Verification
Dev app run with `dev:debug` in the background and driven with `cdp.mjs`:
- With a release `central-hub.exe` also running, `dev:debug:stop` ended the dev tree only; the release process and its pid survived, port 9223 closed, the pid file was removed.
- A second `dev:debug` while the first ran printed "already running (pid ...)" and exited 1.
- `dev:debug:stop` with no pid file: no-op message, exit 0.
- Not tested: a reused pid belonging to a different node process, and a failing PowerShell lookup (reasoned from the code only).
- `npm run lint`, `format:check`, `typecheck`, `build`: pass (qa-checker). Code review: 4 should-fix points on the stop script (lookup failure treated as stale, loose command-line match, second start overwriting the pid file, unguarded taskkill) were fixed.
