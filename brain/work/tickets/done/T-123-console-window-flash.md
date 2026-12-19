# T-123: A console window flashes open and shut

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-16 · **Closed:** 2026-12-16
- **GitHub Issue:** -

## Summary
The owner sometimes sees a console window flash open and shut, most reliably right after clicking the chat box when the app has been idle. The program that opens it is not known yet.

## Cause
Antigravity's own auto-updater, woken by Central's `agy` runs. Captured twice by the console watcher (2026-12-16 06:10:14 and 06:43:19, the second right after the owner clicked the chat box), and both times the chain was:
1. Central (`central-hub.exe`) runs `agy usage` for the quota card. The installed build reuses a reading for only 30 s, so after idle almost any action runs it again (T-124 changes that).
2. `agy usage` starts `agy.exe --bg-updater` when its update check is due (`~\.gemini\antigravity-cli\last_check.timestamp`). The updater is detached: unlike every other process in the chain it has no console.
3. The updater runs `agy.exe --version`. A console program started by a process with no console gets a new console, which Windows hands to Windows Terminal (`OpenConsole.exe -Embedding`). A Terminal window flashes open and shut.

Ruled out on the way:
- Central's own spawns: every one hides its console (`CREATE_NO_WINDOW`); the terminal panel uses ConPTY.
- Claude Code's SessionStart hooks (four `node` hooks from the synced Vercel plugin): no window in a full start, kill and resume cycle.
- `agy usage` itself, its two MCP servers (`ollama-mcp.mjs`, `gateway-mcp.mjs`) and `codex app-server`: all get a hidden console. The flash only comes when the update check is due, which is why earlier tests missed it.
- ASUS Armoury Crate's PowerShell every 30 s: never matched a window.

## Decision
Every `agy` the hub starts gets `AGY_CLI_DISABLE_AUTO_UPDATE=true` in its own environment only (`process::tool_env`, applied in `spawn_in_job` and the extension writer's `run_cli`). agy then logs "Auto-update disabled via environment variable AGY_CLI_DISABLE_AUTO_UPDATE" and starts no updater, so there is no window. The variable was found in the agy binary. It must be `true`: `1` was tested and agy still started the updater.
- agy still updates itself when the owner runs it outside the hub (a terminal, the Antigravity IDE). The hub never relied on agy's self-update: the Tools tab installs agy from a download.
- Consequence: an owner who uses agy only through the hub never gets its self-updates, and the Tools tab shows the installed version. Update agy by running it once outside the hub or reinstalling from the Tools tab.
- Known limits (review): only an `agy` started by name gets the variable (`agy.exe`, or an `agy.cmd`/`agy.bat` shim). An agy started through a differently named wrapper, or by a shell a worker opens, does not. The fix depends on agy honouring `true`; tested on agy 1.5.32. If a later version changes that, the flash returns silently.
- Rejected: changing Windows' default terminal (a console window would still flash); editing agy's `last_check.timestamp` (writes another tool's state); fewer `agy` runs alone (T-124 helps, but the first run after the check is due would still flash).

## Changes
- Merged in PR #121 (2026-12-16).
Branch `fix/T-123-agy-updater-flash`.
- `src-tauri/src/providers/process.rs`: `tool_env` (the variable for `agy` only) and `add_tool_env`, which puts it on a `Command`; `spawn_in_job` calls it. Tests `only_agy_gets_its_updater_turned_off` and `launchers_put_the_updater_switch_on_agy_only`.
- `src-tauri/src/extensions/writer.rs`: `run_cli` calls `add_tool_env` too.

## Verification
Run on 2026-12-16:
- Outside the app, with `agy`'s update check made due by backdating `last_check.timestamp` (restored to its real time after each run): `agy usage` with `AGY_CLI_DISABLE_AUTO_UPDATE=1` still started `--bg-updater`, `--version` and `OpenConsole` (a window). With `=true`, agy logged that auto-update was disabled and started no updater.
- Dev app (`npm run dev:debug`, `cdp.mjs`), check due, with the console watcher and a process logger running:
  - `get_provider_quotas`: `agy usage` ran (its MCP servers too), no `--bg-updater`, no window; agy's log said auto-update was disabled.
  - an Antigravity chat (throwaway, `agy acp`): no `--bg-updater`, no window.
- After the review fix (one `add_tool_env` for both launchers, plus a test on the built command), the quota check was run again in the dev app with the check due: same result, no updater, no window.
- Checks: `cargo fmt --check`, clippy (`-D warnings`) and `cargo test` (877 passed). QA (`qa-checker`) on the first version: format, lint, typecheck, build, Rust checks all pass; no secrets or debug leftovers; ticket links resolve.
- Review (`code-reviewer`): no bugs. Fixed: a test on what reaches the command, not just the helper. Recorded as known limits above: differently named agy launchers, no self-update through the hub, dependence on agy honouring `true`. Every other agy launch site goes through `spawn_in_job`.
- Not tested: the extension writer's `agy` path (an extension install); an update installed by agy run outside the hub.
