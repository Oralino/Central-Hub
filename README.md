# Central

A lightweight Windows desktop app for running a team of AI coding agents. Set up an agent roster, launch isolated build jobs where each worker runs in its own git worktree, review changes, and merge into a dedicated job branch.

**Status:** Beta (`v0.1.6`) for Windows 10/11 (x64). Core MVP features and the LLM orchestrator (raw model API, Claude Code CLI or Antigravity, via ephemeral localhost MCP) are implemented.

## Download (Beta)

The Windows x64 installer is published on the [latest release page](https://github.com/Oralino/Central-Hub/releases/latest) (see all versions on [Releases](https://github.com/Oralino/Central-Hub/releases)):

- **`Central.Hub_<version>_x64-setup.exe`** — Windows x64 NSIS installer. Once installed, the app updates itself from later releases.

Requires Windows 10/11 (x64) with Microsoft Edge WebView2 Runtime (preinstalled on Windows 11). The beta build is unsigned, so Windows Defender SmartScreen may show a warning on first launch (*More info* -> *Run anyway*).

## Features

- **Chats & Projects:** Import project folders (with scratchpad/temp folders hidden) and resume or start new Claude Code, Codex and Antigravity chats, including optional folderless chats, inline build job cards, a task list, and archive and delete from the sidebar. Switch models inside an open chat with a context handoff. Chat with local and API models too, either through Claude Code's tools or as plain chats the hub saves itself, with a "This computer" card that shows free memory and loads or unloads local models.
- **Extensions Manager:** Inspect, toggle, edit, and back up MCP, skill, and agent configurations with masked secrets and diff previews.
- **Agent Rosters:** Create and save team presets with an orchestrator row and worker rows by provider, model, effort, harness, and count.
- **Build Jobs:** Each job gets its own `hub/job-<id>` branch and per-task git worktrees with a live task board, agent controls, and log stream.
- **Usage & Limits:** SQLite usage ledger per job, agent, and chat; Claude Code and Antigravity quotas; and optional cost, token, and max-runtime limits.
- **Providers & Settings:** Supports Claude Code CLI, Antigravity CLI, Anthropic and OpenAI APIs (keys stored in Windows Credential Manager), Ollama (with configurable context window), Strata (the hub can start and stop its models), and FreeLLMAPI; worker permission mode (`file edits only` default, `Full access` opt-in). Codex CLI runs chats and build-job workers.
- **App:** close to the system tray, and signed auto-updates from GitHub Releases.
- **Design:** the Telemetry design system (dark by default, light, warm dark and Charcoal themes) and custom themes with an image, GIF or video background.

## Stack

Tauri 2 (Rust) with a React + TypeScript + Tailwind CSS UI rendered by WebView2. Windows only.

## Setup and build from source

Needs Windows 10/11, Node 20+, Rust (stable, MSVC), and the Visual Studio C++ Build Tools.

```
npm install
npm run tauri dev      # run with hot reload
npm run tauri build    # exe and NSIS installer in src-tauri/target/release/bundle/nsis/
npm run typecheck      # TypeScript check
```

From `src-tauri/`:

```
cargo test             # Rust unit tests
```

## Releases and auto-updates

Central checks standard GitHub Releases (`releases/latest/download/latest.json`) on startup and every 4 hours, downloads and verifies Ed25519-signed NSIS installers in the background, and prompts to restart when ready (configurable in **Settings > General**).

To publish a new auto-updating release:
1. Ensure the `TAURI_SIGNING_PRIVATE_KEY` secret is configured in GitHub repository **Settings > Secrets and variables > Actions** (matching `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`).
2. Bump the version to `X.Y.Z` in `package.json`, `src-tauri/Cargo.toml`, and `src-tauri/tauri.conf.json` (and in `package-lock.json` and `src-tauri/Cargo.lock`), update the version under **Status** above, then merge to `main`.
3. Push a matching tag `vX.Y.Z` (`git tag vX.Y.Z && git push origin vX.Y.Z`). The `.github/workflows/release.yml` workflow builds the signed NSIS installer, generates `latest.json`, and publishes the GitHub Release.

Icons: [Tabler Icons](https://tabler.io/icons) (MIT).

## License

Licensed under the [GNU General Public License v3.0](LICENSE).
