# T-005: Plugins, MCP servers and skills tab

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-09 · **Closed:** 2026-12-09
- **GitHub Issue:** -

## Summary
Owner request (2026-12-09): the hub should be able to use Claude mods/plugins, MCP servers and similar extensions, and show all of them in their own tab. Needs a UI mockup approved before building, and a decision on which sources it reads (Claude Code's plugins, MCP config, skills and agents; Antigravity's and Codex's equivalents) and whether the tab only views them or also enables, disables and adds them.

## Decision
Owner answers (2026-12-09), after mockup v1 of the tab:
- **Full management:** list, details, turn on/off, and also add, edit and remove MCP servers and install plugins, writing to each tool's own config (Claude Code: `~/.claude.json`, `~/.claude/settings.json`, `~/.claude/plugins`; Antigravity: `~/.gemini/config/mcp_config.json`, `plugins/`, `skills/`; Codex: `~/.codex/config.toml` once installed). These are explicit owner actions, unlike provider settings (CLAUDE.md always-hard rule), so every write shows a preview and keeps a backup.
- **Sharing across tools, per extension:** an extension can be made available to hub agents on other tools (e.g. Antigravity's `ollama` MCP server for Claude Code workers). The hub passes it to that worker process only (`--mcp-config` style), never by editing the other tool's config.
- **claude.ai connectors:** shown read-only (Gmail, Drive, Vercel and so on), managed on claude.ai.
- Inventory found on this PC: Claude Code MCP `3daistudio`, plugin `team-progress` (Agent Progress Mod), skill `developing-with-streamlit`, 6 agents; Antigravity MCP `gateway`, `ollama`, `render`, 4 plugins, 2 skills, 6 migrated agents; Codex not installed.

Owner answers (2026-12-09), after the preview-dialog and add/edit-form mockups (both approved):
- **Backups** go to the hub's own folder (`<app data>/backups/<tool>/`), last 20 per file.
- **Undo** is offered after each change. It restores the backup only if the file is still exactly what the hub wrote.
- **Claude Code MCP off switch:** park the entry under `centralHubParkedMcpServers` in the same `~/.claude.json`. Turn on moves it back.

Lead's design decisions:
- Every write is plan (masked preview from the exact bytes) then apply (byte-compare, backup, atomic write, read-back). Rejected: running `claude mcp add`/`agy mcp add` for MCP writes, because the exact change can't be previewed and env values would pass through command lines. Plugin install and uninstall do use the tools' CLIs, because they download files; the config files are backed up first and Undo isn't offered.
- The splice writer copies untouched top-level members byte for byte, because the real `~/.claude.json` mixes `\uXXXX` escapes and raw UTF-8.
- Skills and agents are read-only (Show in folder): neither tool has an off switch for them. Codex is read-only until it is installed.
- Sharing is stored in the hub's `extensions.json` and reaches a worker only through `worker_mcp_config` (wired up when the job runner exists).

## Changes
- Branch `feat/T-005-extensions`.
- Core: `src-tauri/src/extensions/` (`model`, `roots`, `scan`, `mask`, `jsonfile`, `writer`, `share`, `mod`, `tests`), fixtures in `src-tauri/tests/fixtures/home/`, `lib.rs` (state and commands), `Cargo.toml` (serde_json `preserve_order`, `toml`, dev `tempfile`).
- UI: `src/extensions/` (view, row, details, preview dialog, MCP form, modal, dev mock, `api.ts` contract), `src/App.tsx` (view switch), `src/components/Sidebar.tsx` (Extensions item).
- Docs: DESIGN.md (Extensions screen), ARCHITECTURE.md, WALKTHROUGH.md.
- Commits: `9a5e6b5` feat: add extensions core with scanners, masked previews and backed-up config writes (T-005); `a2dbd1e` feat: add Extensions tab with search, filters, preview dialog and add/edit form (T-005); plus this docs commit.

## Verification
- `cargo test`: 33 passed. Fixture tests cover the scanners for every tool and kind, masking, plan-writes-nothing, apply with backup and undo restoring exact bytes, refusal when the file changed after the preview, add/edit/remove, keep/set of hidden values, park/unpark, backup pruning and sharing. `cargo clippy -D warnings`, `cargo fmt --check`, `npm run typecheck` and `npm run build` are clean.
- Real configs on this PC, read-only (`real_home` ignored test): every expected item listed (Claude Code MCP `3daistudio`, plugin `team-progress`, 6 agents, skills; Antigravity `gateway`, `ollama`, `render`, 4 plugins with their skills, agents and MCP servers; 9 claude.ai connectors; Codex not installed), no warnings, and all four config files splice without touching other lines. No real config was written during the work.
- UI checked in the browser with the dev mock (list, search highlight, details, preview dialog). The packaged app was built, but the screen wasn't driven against real data, because computer use couldn't target the uninstalled exe.
- Idle RAM (release, window visible): 79.8 and 79.1 MB private working set (target 80; baseline 79).
- `code-reviewer`: 10 findings. Fixed: masked-arg keep mapping (numbered placeholders, and the core accepts keep only for hidden args), "(changed)" marker for secret-only edits, `sse` type kept, CLI readers no longer block after exit, editing servers with unusual names, masked CLI error text, redacted `Debug`, plan pruning, backup-suffix order. Tightened which args are shown in the clear. `qa-checker`: all checks passed, no secrets in the tree or bundle.
