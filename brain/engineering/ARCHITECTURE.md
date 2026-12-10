# Architecture

Owns: stack, layout, modules, data flow, platform facts, known limits. What it must do: [REQUIREMENTS.md](../product/REQUIREMENTS.md). Why each part is built this way: [WALKTHROUGH.md](WALKTHROUGH.md).

Status: scaffolded (T-001). Built: layout shell (`src/`), design tokens, the provider event contract and mock provider (`src-tauri/src/providers/`). Other modules are placeholders. Update this file as code lands.

## Stack
- **Tauri 2**: Rust core (`src-tauri/`) plus a web UI (`src/`) rendered by Windows' built-in WebView2. Chosen over Electron for RAM (target: idle hub under ~80 MB).
- **UI**: React 19 + TypeScript + Tailwind CSS v4 (`@tailwindcss/vite`; tokens in `src/styles.css` via `@theme`, no `tailwind.config`) + Tabler icons (`@tabler/icons-react`), built with Vite (owner decision 2026-12-09; chosen over Svelte for its library ecosystem and agent familiarity; RAM cost is small since WebView2 dominates).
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

## Built so far
- `src/styles.css`: DESIGN.md colour tokens as CSS variables for light and `.dark`, mapped to Tailwind colours (`bg-side`, `text-fg-2`, `text-claude` and so on).
- `src/theme.ts`: follows the Windows theme through `prefers-color-scheme` (WebView2 reports it), toggling `dark` on `<html>`.
- `src/components/`: `Sidebar`, `ChatView`, `ContextPanel`: static shell, nothing wired to the core yet.
- `src-tauri/src/providers/mod.rs`: `ProviderEvent` (Started, TextDelta, ToolUse, Usage, Done, Failed, Cancelled; serialised with a `kind` tag for the UI), `Usage`, `TaskRequest`, `RunningTask` (event `Receiver` plus cancel), and the `Provider` trait.
- `src-tauri/src/providers/mock.rs`: scripted provider on a thread, with tests for streaming, cancel and serialisation.
- `src-tauri/src/memory.rs`: WebView2 low memory target while the window is minimized (T-006).
- Window: 1280x800, minimum 1000x640, native title bar, Tauri's default WebView2 flags. CSP limited to self and Tauri IPC. Bundle target: NSIS installer only.

## Core design
- **Provider adapter**: one trait per agent kind: start a task, stream events (text, tool use, usage, done/error), cancel. Every provider reports into the same event stream, so the UI and usage tracking do not care which model ran.
- **Hub tools for the orchestrator**: `assign_task`, `task_status`, `review_result`, `merge_task`, `finish_job`. Offered through a local MCP server when the orchestrator is Claude Code CLI, and as API tool definitions when it is API-backed, so both modes behave the same.
- **Workers**: each task runs in its own git worktree and branch of the target repo; the orchestrator merges finished branches into a job branch the owner reviews. The hub never touches the owner's checked-out branch.
- **Harness choice for raw models** (setting per agent): (A) Claude Code CLI pointed at the model's endpoint; (B) the hub's tool loop, limited to the worktree plus a command allowlist.
- **Processes**: agent processes run in a Windows Job Object so cancelling or a hub crash kills the whole tree.

## Platform facts (checked 2026-12-09)
- Installed: Claude Code CLI, Node, Python 3.13, git, Rust (cargo), .NET, Ollama 0.40.19 (`H:\AI Apps\ollama`), Antigravity app (`%LOCALAPPDATA%\Programs\antigravity`) and its CLI `agy` 1.5.27 (`~\.gemini\bin\agy.exe`), Strata (`H:\Strata`).
- Not installed: Codex CLI, Gemini CLI.

## Provider endpoints (T-003, T-004)
| Provider | How the hub runs it | Output and usage | Notes |
|---|---|---|---|
| Antigravity | `agy -p "<task>" --output-format stream-json --model <id> --effort <lvl> --mode <accept-edits\|auto\|plan>` in the worktree (`--add-dir` for more folders). Also `agy acp` (Agent Client Protocol over stdio) for long sessions | NDJSON: `init` (conversation_id, model, tools), `step_update` (text_delta, tool steps, per-step `usage`), final `result` (status, response, usage) | Models: `agy models` (Gemini 4 Neon/Carbon/Hydrogen, Gemini orchestrators, Claude Opus/Sonnet 5.5). Quota: `agy usage` (5-hour and weekly, Gemini vs Claude/GPT pools). Base prompt ~23k input tokens per run. Plan mode writes its plan under `~\.gemini\antigravity-cli\brain\` |
| Ollama | harness A: Claude Code with `ANTHROPIC_BASE_URL=http://127.0.0.1:11434` (Ollama supports this officially: `ollama launch claude`). Harness B: OpenAI-compatible `http://127.0.0.1:11434/v1` or native `/api/*` | Anthropic Messages format at `/v1/messages`; OpenAI format at `/v1` | Server is not always running: the hub checks `/api/version` and can start `ollama serve`. Local models: `/api/tags` (e.g. qwen38-27b-64k, tools + thinking) |
| Strata | harness A: Claude Code with `ANTHROPIC_BASE_URL=http://127.0.0.1:8080` (no `/v1`), model `strata`, plus `CLAUDE_CODE_MAX_CONTEXT_TOKENS`/`MAX_OUTPUT_TOKENS` set to the served context and `CLAUDE_CODE_SIMPLE=1` for small windows. Codex: Responses API at `http://127.0.0.1:8080/v1` | Anthropic Messages and OpenAI Responses | `strata connect <harness> --output json` returns the exact env and limits for the running launch; the hub reads it rather than hard-coding. Start/stop goes through `strata runtime` or the management bridge (`MANAGEMENT_PROTOCOL.md`) |
| OpenAI / Codex | `codex exec --json "<task>"` (JSONL); or the OpenAI API directly | events `thread.started`, `turn.started`, `turn.completed` (usage: input, cached input, output, reasoning tokens), `turn.failed`, `item.*`, `error`; `-o` writes the final message | Not installed; flags and ChatGPT-plan sign-in in exec mode to verify after install |
| Claude Code | `claude -p --output-format stream-json` | stream-json with usage | the reference adapter |

**Rule:** the hub passes provider settings as environment variables on each worker process only. It never runs `strata connect --write` or edits `~/.claude/settings.json` or `~/.codex/config.toml`, because those change the owner's own Claude Code and Codex setup.

## Known limits and open questions
- **Idle RAM** (T-006, release build, empty shell): 79 MB private working set for the whole app visible (7 processes), 66 MB minimized; runs vary by about 2 MB, so it sits right at the 80 MB target. The Rust process is about 4 MB private; the rest is WebView2. Working-set totals (about 350 MB) double-count memory WebView2 shares between processes, so the target uses private working set. Kept: `src-tauri/src/memory.rs` (WebView2 low memory target while minimized). Removed at the owner's request: browser flags that saved 12 MB by turning off WebView2's update checks, sync, crash reporting and pings and running its network service in-process. Rejected: `--disable-gpu`.
- Each Claude Code worker is its own Node process (roughly 150-300 MB while running); worker count drives total RAM more than the hub does.
- Local models through Claude Code need its prompt to fit their context window; `CLAUDE_CODE_SIMPLE=1` (3 tools) is the fallback for 32K windows, which limits what those workers can do.
- Codex CLI: confirm flags and auth once installed.
- Antigravity ACP vs print mode for long multi-turn tasks: decide when building the adapter.
