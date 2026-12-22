# T-132: Update the CLI tools automatically

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-21 · **Closed:** 2026-12-22
- **GitHub Issue:** -

## Summary
Central updates the CLIs it drives when a new version is out (owner, 2026-12-21). This replaces T-116's rule that every installer run needs a click, for updates only; first installs still ask.

## Decision
The owner approved the [mockup](../../../design/mockups/tool-auto-update-proposal.html), on by default, with Ollama included (2026-12-21).
- **Switch:** Settings > Tools, `autoUpdateTools`. Checks 45 s after launch and every 6 hours. With it off, a check still shows what is new and "Update now" installs it.
- **Newest version from:** Claude Code's release channel (the one in the owner's Claude settings), npm's registry for Codex, the manifest agy's own updater reads, and `winget list` for Ollama. Strata has no source.
- **Updaters:** `claude update` and `agy update`. Codex from npm: `npm install -g --prefix <its folder>`, because `codex update` would have npm replace the codex.exe that runs it. Ollama: `winget upgrade --location <its folder>`, because Windows can remember an older folder and would install a second copy there.
- **Never during use** (`tools/gate.rs`): every CLI process and Ollama request of the hub counts as a use; an update starts only at zero, and new runs wait up to 20 s, then say the tool is being updated. Codex and Ollama are replaced file by file, so Codex must also be closed in other windows and Ollama must have no model loaded.
- **Closing Central doesn't stop an updater.** It runs outside the kill-on-close jobs, so no tool is left half installed. A marker file (`tool-update.json`) lets the next launch keep the tool closed until it is done.
- The version read afterwards decides whether an update worked. A failure is shown and tried again at the next check, not in a loop. Ollama is left running or closed, as it was.
- After an update the model lists are read again (T-131).

Rejected: running installers inside the jobs (quitting would break a tool); matching Codex by process name (the ChatGPT app has its own `codex` processes).

Known limits: a Codex or Claude Code started in Central's terminal isn't counted by the gate (Codex is still caught by the file check). An updater is ended after 15 minutes. If Ollama was closed when its update began, one opened during the update is closed at the end; if Central quits during an Ollama update, Ollama may stay closed. An Ollama moved to another port with `OLLAMA_HOST` is never seen as free while it runs. Different from the mockup: each row keeps its path on a second line.

## Changes
- New: `src-tauri/src/tools/gate.rs`, `src-tauri/src/tools/updates.rs`, `src/settings/toolUpdate.ts`, `tests/settings/toolUpdate.test.ts`.
- `tools/mod.rs`, `providers/process.rs` (a job holds its tool's use), `providers/mod.rs`, `providers/ollama_relay.rs`, `providers/openai.rs`, `extensions/writer.rs`, `chats/runs.rs`, `chats/claude_models.rs`, `store/model.rs`, `lib.rs`; `ToolsSection.tsx`, `SettingsView.tsx`, `api.ts`, `devMock.ts`.
- PR #128 (with T-131), branch `feat/T-132-tool-auto-update`. Commit: eae1e98 feat: update the CLI tools automatically while nothing uses them.

## Verification
- **Dev app (debug port), on the owner's real tools:**
  - Switch off, then a check: Claude Code and Antigravity up to date, Codex and Ollama "Update available" with "Update now".
  - Codex 0.177.4 to 0.179.0 with a codex.exe held open outside Central: waited, then updated within seconds of it closing.
  - Switch on: Ollama 0.40.19 to 0.40.25 without a click, in its own folder (`H:`), no copy on `C:`.
  - A leftover updater at launch: Codex showed "Updating" and stayed closed until it ended.
  - Central killed during a Codex update: npm finished and Codex worked at 0.179.0.
- **QA:** lint, format, build, 117 frontend tests, `cargo fmt`, clippy, 970 Rust tests, secret and leftover searches: all passed.
- **Review, two rounds:** six findings, the real ones fixed (Ollama requests count as use, shorter wait, marker for an updater that outlives Central, lock recovery); the second round found no bugs, and its edge cases are under Known limits.
- **Not tested live:** a real `claude update` or `agy update` to a newer version (both were current; `agy update` was run and reported so), so whether agy's update flashes the T-123 window is open; closing Ollama again after its update, and the picker's "is being updated" message (both added after the live runs); an update waiting on a running Central chat (unit test only); a failed update; light theme; narrow window.
