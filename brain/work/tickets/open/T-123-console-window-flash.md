# T-123: A console window flashes open and shut

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-16 · **Closed:** -
- **GitHub Issue:** -

## Summary
The owner sometimes sees a console window flash open and shut, most reliably right after clicking the chat box when the app has been idle. The program that opens it is not known yet.

## Cause
Unknown. Ruled out so far:
- Central's own spawns: every `Command::new` outside tests hides its console (`CREATE_NO_WINDOW`), and the terminal panel uses ConPTY.
- Claude Code's SessionStart hooks (2026-12-16): every fresh `claude --resume` runs four `node` hooks from the synced Vercel plugin. A Claude Code process started with no console the way Central starts it (`windowsHide`) went through a full cycle: a background task, a hard kill of its tree, then a resume that ran all four hooks. The console watcher (polls every 15 ms) saw no new console window. The plugin's own child processes also set `windowsHide: true`.

- Central's usage check (2026-12-16, suggested by a friend of the owner): `get_provider_quotas` runs `agy usage` (cached only 30 s, so after idle almost any action runs it again). `agy usage` starts the owner's two Antigravity MCP servers (`node ...\.gemini\config\mcp-servers\ollama-mcp.mjs` and `gateway-mcp.mjs`). The quota check also starts `codex app-server`. Called twice from the dev app with the console watcher and a process poller running, every one of these processes got a hidden console (`conhost.exe 0x4`) and no window appeared. The same held for three hidden `agy usage` runs outside the app.

Still candidates:
- `agy` updates itself: `agy.exe` was replaced at 05:32:40 on 2026-12-16 (`~\.gemini\antigravity-cli\updater\update_status.json`: "Update successful"), started by something other than these tests. How the updater runs, and whether it shows a window, is unknown.
- ASUS Armoury Crate (`asus_framework.exe`) runs `powershell.exe -c gwmi win32_process ...` every 30 s at :15 and :45 past the minute.

## Decision
No change to Central until a flash is matched to a program. Next step (owner): run `%TEMP%\watch-console-windows.ps1 -Minutes 240` in their own PowerShell, reproduce, and report the time. The log names the window's host process and every process started in the 5 s before it.

## Changes
None yet.

## Verification
TBD
