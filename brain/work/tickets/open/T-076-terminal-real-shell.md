# T-076: Terminal: a real shell, keeping the agent's command list

- **Type:** change
- **Status:** open
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -

## Summary
The terminal artifact (T-064) runs one command at a time, each in a fresh PowerShell. There is no `cd` that lasts, no input after Enter, no `python` or `ssh`. This ticket puts a real shell in the same slot and keeps its one extra: the list of commands the agent ran.

## Decision
- **Shell:** ConPTY through `portable-pty`, in the artifact's folder, shown with xterm.js. The shell and its scrollback (5,000 lines) live outside React, so they survive switching tabs and chats.
- **Kept from T-064:** "The agent ran" (`agentCommands`), each command with Type (at the prompt, not run), Run (adds Enter) and Copy, plus Clear for the list.
- **Added:** a Stop button while a command runs (Ctrl+C), shown only when the shell is busy; "send selection to chat"; closing a busy terminal asks first; quitting kills every shell and what it started.
- **Safety:** only the owner types into the shell; the agent has no tool for it. Commands from the list go in as if the owner typed them.
- **Replaces** the command box (`TerminalArtifact.tsx`, `artifacts/terminal.rs`). **Rejected:** keeping both, which leaves two terminals.
- New dependencies: `portable-pty`, `@xterm/xterm`, `@xterm/addon-fit`, `@xterm/addon-web-links`.

## Changes
Branch `feat/T-076-terminal`, ported from the private branches (P-004 terminal, P-010).
- Core: `src-tauri/src/terminal/` (sessions, `terminal_open/write/resize/close/is_busy/info`, `terminal-output` and `terminal-exit` events, kill-all on exit), `lib.rs`.
- UI: `terminal/{api,client,devMock,sessions}.ts`, `TerminalTab.tsx` (or the artifact body), icons.

## Verification
- Rust tests; a real `cmd.exe` on ConPTY; the UI against a mock shell.
- The owner tried it in the built app on 2026-12-12, including Stop on `ping`.
- To add: screenshots of the drawer open, the Stop button, and send-to-chat.
