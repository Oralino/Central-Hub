# Architecture

Owns: stack, layout, modules, data flow, platform facts, known limits. What it must do: [REQUIREMENTS.md](../product/REQUIREMENTS.md). Why each part is built this way: [WALKTHROUGH.md](WALKTHROUGH.md).

Status: planned, nothing built yet. Update this file as code lands.

## Stack
- **Tauri 2**: Rust core (`src-tauri/`) plus a web UI (`src/`) rendered by Windows' built-in WebView2. Chosen over Electron for RAM (target: idle hub under ~80 MB).
- **UI**: React + TypeScript + Tailwind CSS, built with Vite (owner decision 2026-12-09; chosen over Svelte for its library ecosystem and agent familiarity; RAM cost is small since WebView2 dominates).
- **Storage**: TBD (recommended: SQLite via `rusqlite` for jobs, events and usage; JSON files for presets).
- **Secrets**: Windows Credential Manager (e.g. the `keyring` crate). Never in config files.

## Planned layout
```
src-tauri/src/
  orchestrator/   job lifecycle, task board, the hub tools the orchestrator calls
  providers/      one adapter per provider: claude_cli, anthropic_api, openai (API + Codex CLI), ollama, strata, antigravity, mock
  harness/        the hub's own tool loop for raw models (option B)
  workspace/      git worktrees, branches, merges in the target repo
  usage/          token and cost accounting
  store/          settings, presets, job history
src/              UI: roster editor, job runner, live progress, usage
```

## Core design
- **Provider adapter**: one trait per agent kind: start a task, stream events (text, tool use, usage, done/error), cancel. Every provider reports into the same event stream, so the UI and usage tracking do not care which model ran.
- **Hub tools for the orchestrator**: `assign_task`, `task_status`, `review_result`, `merge_task`, `finish_job`. Offered through a local MCP server when the orchestrator is Claude Code CLI, and as API tool definitions when it is API-backed, so both modes behave the same.
- **Workers**: each task runs in its own git worktree and branch of the target repo; the orchestrator merges finished branches into a job branch the owner reviews. The hub never touches the owner's checked-out branch.
- **Harness choice for raw models** (setting per agent): (A) Claude Code CLI pointed at the model's endpoint; (B) the hub's tool loop, limited to the worktree plus a command allowlist.
- **Processes**: agent processes run in a Windows Job Object so cancelling or a hub crash kills the whole tree.

## Platform facts (checked 2026-12-09)
- Installed: Claude Code CLI, Node, Python 3.13, git, Rust (cargo), .NET, Ollama (`H:\AI Apps\ollama`), Antigravity (`%LOCALAPPDATA%\Programs\antigravity`, no CLI found in its folder), Strata (`H:\Strata`).
- Not installed: Codex CLI, Gemini CLI.
- Ollama's API did not answer on 127.0.0.1:11434 at check time (server likely not running).
- Strata: Python "control" CLI (`strata serve`, `strata connect claude-code|codex|opencode`), a Node host, and the DeepSeek `dsh` harness. Its Desktop management bridge is one-shot JSON over stdin/stdout (`python -m strata_control.management`, see `H:\Strata\control\docs\MANAGEMENT_PROTOCOL.md`).

## Known limits and open questions
- Each Claude Code worker is its own Node process (roughly 150-300 MB while running); worker count drives total RAM more than the hub does.
- Antigravity control method: TBD (spike: scriptable agent interface vs desktop automation).
- Whether Ollama exposes an endpoint Claude Code can use (harness A): TBD.
- Strata's endpoint address and auth for the hub: TBD.
