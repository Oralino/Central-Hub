# T-116: Tool setup in Settings: install or locate the CLI tools

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-15 · **Closed:** 2026-12-15
- **GitHub Issue:** -

## Summary
A new user may not have Claude Code, Codex CLI, Antigravity (`agy`), Ollama or Strata installed, so jobs and providers fail before the hub can help. Settings gets a "Tools" section that shows each tool's status, installs it from the app, or lets the user point the app at an existing exe ("Locate…").

## Decision
Install recipes are hard-coded, shown to the user before running, and run only on an explicit click:
- Claude Code: the official `irm https://claude.ai/install.ps1 | iex` PowerShell installer.
- Codex: `npm install -g @openai/codex` (needs Node.js).
- Ollama: `winget install --id Ollama.Ollama`, falling back to opening https://ollama.com/download.
- Antigravity: opens https://antigravity.google/download.
- Strata: locate-only (no public installer).

Installers run in a Job Object, stream their output to the UI, can be cancelled, and time out after 15 minutes. Located paths are saved in their own file `tool-paths.json` in the app data folder (not `settings.json`, so a settings save can't overwrite them), and every finder (`find_claude`, `find_codex`, `find_strata`, `agy_exe`, new `find_ollama`) checks the saved path first.

Rejected: bundling installers in the app (size, staleness); silent auto-install (owner must approve each run).

## Changes
- Merged in PR #108 (2026-12-15).
New `src-tauri/src/tools/` module with commands `tool_setup_statuses`, `tool_set_path`, `tool_clear_path`, `tool_install`, `tool_install_cancel`; finders updated in `chats/runs.rs`, `providers/openai.rs`, `providers/strata.rs`, `extensions/roots.rs`; UI in `src/settings/ToolsSection.tsx`, `api.ts`, `devMock.ts`, `SettingsView.tsx`. Branch `hub/job-1797317974-1`. Commits: TBD.

## Verification
TBD: dev-app test through the debug port, `qa-checker` and `code-reviewer` still to run.

Open question for the owner: the UI was built from existing Settings patterns without a design mockup; owner design sign-off pending.