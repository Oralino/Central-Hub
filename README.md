# Central Hub

A lightweight Windows desktop app for running a team of AI coding agents. Set up an agent roster, launch isolated build jobs where each worker runs in its own git worktree, review changes, and merge into a dedicated job branch.

**Status:** Beta (`v0.1.0-beta.2`) for Windows 10/11 (x64). Core MVP features and the LLM orchestrator (raw model API and Claude Code CLI via ephemeral localhost MCP) are implemented.

## Download (Beta)

Pre-built Windows x64 binaries are published on the [v0.1.0-beta.2 release page](https://github.com/Oralino/Central-Hub/releases/tag/v0.1.0-beta.2) (see all versions on [Releases](https://github.com/Oralino/Central-Hub/releases)):

- **`Central.Hub_0.1.0_x64-setup.exe`** — Windows x64 NSIS installer (recommended)
- **`central-hub.exe`** — Standalone Windows x64 executable

Requires Windows 10/11 (x64) with Microsoft Edge WebView2 Runtime (preinstalled on Windows 11). The beta build is unsigned, so Windows Defender SmartScreen may show a warning on first launch (*More info* -> *Run anyway*).

## Features

- **Chats & Projects:** Import project folders (with scratchpad/temp folders hidden) and resume or start new Claude Code and Antigravity chats, including optional folderless chats and inline build job cards.
- **Extensions Manager:** Inspect, toggle, edit, and back up MCP, skill, and agent configurations with masked secrets and diff previews.
- **Agent Rosters:** Create and save team presets with an orchestrator row and worker rows by provider, model, effort, harness, and count.
- **Build Jobs:** Each job gets its own `hub/job-<id>` branch and per-task git worktrees with a live task board, agent controls, and log stream.
- **Usage & Limits:** SQLite usage ledger per job, agent, and chat; Claude Code and Antigravity quotas; and optional cost, token, and max-runtime limits.
- **Providers & Settings:** Supports Claude Code CLI, Antigravity CLI, Anthropic API (keys stored in Windows Credential Manager), Ollama (with configurable context window), Strata, and FreeLLMAPI; worker permission mode (`file edits only` default, `Full access` opt-in) and theme selection. Detects Codex CLI (OpenAI/Codex workers deferred).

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

Central Hub checks standard GitHub Releases (`releases/latest/download/latest.json`) on startup and every 4 hours, downloads and verifies Ed25519-signed NSIS installers in the background, and prompts to restart when ready (configurable in **Settings > General**).

To publish a new auto-updating release:
1. Ensure the `TAURI_SIGNING_PRIVATE_KEY` secret is configured in GitHub repository **Settings > Secrets and variables > Actions** (matching `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`).
2. Bump the version to `X.Y.Z` in `package.json`, `src-tauri/Cargo.toml`, and `src-tauri/tauri.conf.json`, then merge to `main`.
3. Push a matching tag `vX.Y.Z` (`git tag vX.Y.Z && git push origin vX.Y.Z`). The `.github/workflows/release.yml` workflow builds the signed NSIS installer, generates `latest.json`, and publishes the GitHub Release.

Icons: [Tabler Icons](https://tabler.io/icons) (MIT).

## License

Licensed under the [GNU General Public License v3.0](LICENSE).
