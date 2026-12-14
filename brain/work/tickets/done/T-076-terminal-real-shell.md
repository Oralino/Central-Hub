# T-076: Terminal: a real shell, keeping the agent's command list

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-13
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
Branch `feat/T-076-terminal`, cut from `upstream/main`, ported from a fork.
- Core: `src-tauri/src/terminal/` (`mod.rs`: sessions, `terminal_open/write/resize/close/is_busy/info`, `terminal-output` and `terminal-exit` events, kill-all on exit; `procs.rs`: process tree; `utf8.rs`: split-character joiner) and its tests, `lib.rs` registration and the `RunEvent::Exit` kill-all, `portable-pty` in `Cargo.toml`.
- UI: `src/terminal/{api,client,devMock,sessions}.ts`; `TerminalArtifact.tsx` is now the xterm.js terminal itself (shell and folder header, Stop only while a command runs, Clear screen, "The agent ran" disclosure with Type, Run, Copy and Clear list, Send selection to chat). The artifact id is the terminal id (hashed to a short plain id for Rust).
- `store.ts`: `onArtifactClosed` (closing the tab ends the shell), `clearAgentCommands`; the unused `command` option of the terminal spec is gone.
- `ArtifactPanel.tsx`: closing a terminal tab (or all tabs) while a command runs asks first (`ConfirmDialog`).
- Removed: `artifacts/terminal.rs` (one-command runner, `artifact_terminal_run/stop`, the `artifact-terminal` event) with its tests, the matching `artifacts/api.ts` and `artifacts/devMock.ts` parts, and the old command-box body. `providers::process` stays: the approvals module still uses it.
- Docs: ARCHITECTURE.md and DESIGN.md lines for the terminal.

## Verification
- `cargo test`: 432 passed, 6 ignored, including the terminal module's own tests with a real `cmd.exe` on ConPTY (output and exit code, typed input, busy detection, kill on close).
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build`: all clean.
- UI against the browser dev mock (`npm run dev`, mock shell): screenshots in `brain/work/tickets/shots/T-076/` (output, the drawer open, the labeled Stop button while the mock shell is busy).
- NOT run in a real Tauri window on this branch. The fork's version of this code was tried in a built Windows app on 2026-12-12, including Stop on `ping`. Still to do here: `npm run tauri dev`, run `ping -n 20 127.0.0.1`, Stop it, close a busy terminal tab (confirm), quit with a shell open (no leftover processes), and Send selection to chat.
