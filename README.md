# Central Hub

A lightweight Windows desktop app for running a team of AI coding agents. You set up an orchestrator (for example Claude Opus) that plans a build, hands tasks to worker agents on other providers, reviews their work and merges it into a branch for you to review.

Supported providers (planned): Claude Code CLI, Anthropic API, OpenAI / Codex, Ollama, Strata, Antigravity.

**Status:** early development. The app shell builds and runs; agents are not wired up yet.

## Planned features
- Agent roster editor: choose how many agents, their provider, model, effort and role; save presets.
- Build jobs: give a goal and a project folder; each worker gets its own git worktree.
- Live progress: per-agent status, logs and the task board.
- Token and cost tracking per agent and per job.

## Stack
Tauri 2 (Rust) with a React + TypeScript + Tailwind CSS UI. Windows only.

## Setup and build
Needs Windows 10/11, Node 20+, Rust (stable, MSVC) and the Visual Studio C++ Build Tools. WebView2 ships with Windows 11.

```
npm install
npm run tauri dev      # run with hot reload
npm run tauri build    # installer in src-tauri/target/release/bundle/nsis/
```

Icons: [Tabler Icons](https://tabler.io/icons) (MIT).

## License
Licensed under the [GNU General Public License v3.0](LICENSE).
