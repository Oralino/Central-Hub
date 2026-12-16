# T-121: Rename the app from "Central Hub" to "Central"

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-15 · **Closed:** 2026-12-16
- **GitHub Issue:** -

## Summary
The app's display name changes from "Central Hub" to "Central" everywhere a person sees or reads it: window title, tray tooltip and menu, installer product name, Settings and dialog text, error and approval messages, git author and stash messages the hub writes, prompts for orchestrator and worker agents, README, CLAUDE.md and the brain/ docs. The GitHub repository stays `Oralino/Central-Hub` for now (owner, 2026-12-15).

## Decision
Display name only. Kept on purpose, because changing them would break existing installs or saved data:
- Bundle identifier `com.oralino.centralhub`: the app data folder (chats, settings, backgrounds) is derived from it.
- Credential Manager targets `CentralHub:<provider>`: renaming would hide every saved API key.
- MCP server key `central-hub` (sent to worker CLIs and matched by tool names `mcp__central-hub__*`), `~/.central-hub/backups`, crate and package names (`central-hub`, `central_hub_lib`), the exe name `central-hub.exe` and the dev-app temp file names.
- GitHub URLs and the updater endpoint (`github.com/Oralino/Central-Hub/...`), and the local folder path.
- Closed tickets and design mockups keep the old name: they are a record of what was true then.

Known side effect (also flagged by the reviewer): `productName` feeds the NSIS installer's install folder, Start menu shortcut and uninstall entry. An existing "Central Hub" install that auto-updates gets "Central" installed next to it, not over it, leaving the old folder, shortcut and uninstall entry. Not tested with a real v0.1.4 to renamed update. Fine for the single beta owner (remove the old entry by hand); revisit with an NSIS cleanup hook before wider release.

## Changes
Branch `feat/T-121-rename-central`, PR #117 (merge `934883f`), commit `5010353` chore: rename the app from Central Hub to Central (T-121). About 50 files: `src-tauri/tauri.conf.json`, tray, Rust user-facing strings and agent prompts, React strings, `index.html`, wordmark SVGs, docs, scripts' messages, release workflow's release name.

## Verification
Run on 2026-12-16 on branch `feat/T-121-rename-central`:
- Checks: `npm run format:check`, `lint`, `typecheck`, `build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` all pass.
- Dev app (`npm run dev:debug`, driven with `cdp.mjs`): window title, page title and sidebar logo read "Central"; Settings > General shows the new name in the close-to-tray and notifications text; Providers still lists the saved-key targets `CentralHub:anthropic`, `CentralHub:openai`, `CentralHub:freellm` with "Key saved". The only "Central Hub" left on screen is the owner's project folder name. Dev app stopped with `npm run dev:debug:stop`.
- Code review (`code-reviewer`): no identifier changed by mistake, nothing matches on the old name. One finding, the installer side effect above (kept as documented, not tested).
- QA (`qa-checker`): all checks pass; two warnings that predate this change (`console.log` in a CLI script, `.gitignore` has no `!.env.example` line).
- Not tested in the app: tray menu and tooltip text, the "Central is closing" approval messages, the git author and stash message the hub writes, agent prompts (covered by `cargo test` and the review only), light theme, narrow window, and an auto-update from an installed v0.1.4.
