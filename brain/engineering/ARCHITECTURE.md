# Architecture

Owns: stack, layout, modules, data flow, platform facts, known limits. What it must do: [REQUIREMENTS.md](../product/REQUIREMENTS.md). Why each part is built this way: [WALKTHROUGH.md](WALKTHROUGH.md).

Status: scaffolded (T-001). Built: layout shell (`src/`), design tokens, the provider event contract and mock provider (`src-tauri/src/providers/`), the Extensions tab (T-005: `src-tauri/src/extensions/`, `src/extensions/`), and the sidebar's imported projects and chats (T-009: `src-tauri/src/chats/`, `src/chats/`). Other modules are placeholders. Update this file as code lands.

## Stack
- **Tauri 2**: Rust core (`src-tauri/`) plus a web UI (`src/`) rendered by Windows' built-in WebView2. Chosen over Electron for RAM (target: idle hub under 90 MB; was 80 MB until T-009).
- **UI**: React 19 + TypeScript + Tailwind CSS v4 (`@tailwindcss/vite`; tokens in `src/styles.css` via `@theme`, no `tailwind.config`) + Tabler icons (`@tabler/icons-react`), built with Vite (owner decision 2026-12-09; chosen over Svelte for its library ecosystem and agent familiarity; RAM cost is small since WebView2 dominates).
- **SQLite reader**: `rusqlite` (bundled) for reading Antigravity's chat index (T-009).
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
  extensions/     Extensions tab: scanners, masked previews, config writer, sharing (T-005)
  chats/          read-only import of other tools' chats for the sidebar (T-009)
src/              UI: roster editor, job runner, live progress, usage
```

## Built so far
- `src/styles.css`: DESIGN.md colour tokens as CSS variables for light and `.dark`, mapped to Tailwind colours (`bg-side`, `text-fg-2`, `text-claude` and so on).
- `src/theme.ts`: follows the Windows theme through `prefers-color-scheme` (WebView2 reports it), toggling `dark` on `<html>`.
- `src/components/`: `Sidebar` (Projects and Chats come from `src/chats/ProjectsTree.tsx`, T-009), `ChatView` (an imported chat's history, read-only until T-010), `ContextPanel` (static).
- `src-tauri/src/providers/mod.rs`: `ProviderEvent` (Started, TextDelta, ToolUse, Usage, Done, Failed, Cancelled; serialised with a `kind` tag for the UI), `Usage`, `TaskRequest`, `RunningTask` (event `Receiver` plus cancel), and the `Provider` trait.
- `src-tauri/src/providers/mock.rs`: scripted provider on a thread, with tests for streaming, cancel and serialisation.
- `src-tauri/src/memory.rs`: WebView2 low memory target while the window is minimized (T-006).
- **Extensions** (T-005), `src-tauri/src/extensions/`:
  - `roots.rs`: where each tool keeps things, from one home folder (tests use a fixture home). `scan.rs`: one scanner per tool producing `Extension` rows (id `<tool>:<kind>:<name>`). Claude Code: `~/.claude.json` `mcpServers` (plus parked ones, project-scope ones read-only, and `claudeAiMcpEverConnected` as read-only claude.ai connectors), `~/.claude/plugins/installed_plugins.json` with on/off from `~/.claude/settings.json` `enabledPlugins`, `~/.claude/skills/*/SKILL.md` (and `skills/synced/*` as claude.ai skills), `~/.claude/agents/*.md`. Antigravity: `~/.gemini/config/mcp_config.json` (`"disabled": true` = off), `plugins/*/plugin.json` with on/off from `config.json` `plugins.<name>.enabled`, plugin skills, agents and MCP servers as read-only child rows, `skills/*`. Codex: `~/.codex/config.toml` `[mcp_servers]`, read-only; shown as not installed when `~/.codex` is missing.
  - `mask.rs`: env and header values always masked; secret-looking args, URL user info, query strings and token-like path segments masked. Nothing unmasked reaches the UI, a preview or an error.
  - `writer.rs`: every change is `plan` (re-read the file, build new bytes and a masked diff; writes nothing) then `apply` (only from "Back up and save": byte-compare with what the plan read, back up to `<app data>/backups/<tool>/<file>.<UTC time>.bak` keeping 20 per file, write a temp file and rename it over, read back). Undo restores the backup only if the file still matches what the hub wrote. Claude Code has no off switch for user MCP servers, so "off" moves the entry to `centralHubParkedMcpServers` in the same file. Plugin install and uninstall run `claude plugin ...` or `agy plugin ...` (no window, 3-minute timeout, `taskkill /T` on timeout) after backing up their config files; no undo.
  - `jsonfile.rs`: splice writer: top-level members a change doesn't touch are copied byte for byte, changed ones are rendered in the file's indent, line endings, final newline and BOM, and the result is re-parsed and compared before use. Needed because `~/.claude.json` mixes `\uXXXX` escapes and raw UTF-8, which no serializer reproduces.
  - `moves.rs` (T-008): the off switch for skills and agents. Turn off renames the skill folder or agent file into `.hub-disabled` beside it (`~/.claude/.hub-disabled/{skills,agents}`, `~/.gemini/config/.hub-disabled/skills`); Turn on renames it back. It's a single same-drive rename, it never overwrites, and nothing is deleted, so no backup is needed. Skills inside plugins and claude.ai synced skills stay read-only.
  - `backups.rs` (T-008): the Backups dialog lists backups per config file. Restore splices back only the top-level keys the hub manages in that file (for `~/.claude.json`, the two MCP maps), so Claude Code's own state isn't rolled back. It runs through the same plan and apply path.
  - `share.rs`: "Available to hub agents on" lives in the hub's own `<app data>/extensions.json` (ids and tool names only). `worker_mcp_config(tool)` builds the `mcpServers` JSON for one worker (for Claude Code, its `--mcp-config` file) from servers shared with that tool and turned on; it never edits another tool's config. The job runner will call it once jobs exist.
  - Commands (`mod.rs`): `list_extensions`, `get_mcp_form`, `plan_change`, `apply_change` (blocking thread, one apply at a time), `discard_plan`, `set_shared`, `reveal_extension`, `list_backups`. Undo records (paths, an FNV-1a fingerprint and a label, no contents) are saved to `<app data>/undo.json`, newest 100. UI contract: `src/extensions/api.ts`; `src/extensions/devMock.ts` stands in for the core when the UI runs in a plain browser (`npm run dev`).
- **Chats** (T-009), `src-tauri/src/chats/`, read-only:
  - `claude.rs`: `~/.claude/projects/<enc>/<id>.jsonl` (top level only; `<id>/subagents/` is skipped). Per file it does a head read until the first `cwd` and the first real prompt (cap 1 MB), and a tail read of the last 64 KB for the newest `custom-title`/`ai-title`. Updated time is the file mtime. It caches by (length, mtime). `read_transcript` reads one whole file only when that chat is opened: prompts, assistant text and tool names, newest 300.
  - `antigravity.rs`: `conversation_summaries` in `~/.gemini/antigravity/` and `~/.gemini/antigravity-cli/`, opened `SQLITE_OPEN_READ_ONLY` (`rusqlite`, bundled). It keeps rows with `nesting_depth = 0`, dedupes by id (newest wins), and takes the folder from the first `workspace_uris` entry, percent-decoded. Transcripts (protobuf in `conversations/<id>.db`) are not read.
  - `mod.rs`: `build_index` merges folders by lowercase path (Claude Code worktrees count as their repo) and orders folders and chats newest first, with tools in a fixed order. It also has `ChatsState` and the commands `list_chats` and `load_transcript` (both on blocking threads). Codex shows as installed or not, with no scanner yet.
  - Measured on the owner's PC (2026-12-10, release build): 477 Claude Code sessions (~880 MB) and 12 Antigravity chats in 52 folders. A cold scan took 0.73 s; a cached rescan took 6 ms.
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
- **Idle RAM after T-009** (2026-12-10, release build, window visible, 3 runs each): `main` at 276a653 measured 79.7–80.2 MB. With the real sidebar it measured 85.5–87.3 MB. About 2.5 MB of that is the Rust process after scanning 477 session files (allocator high-water), and about 3.5 MB is one WebView2 helper process rendering the filled tree. The page's JS heap grew only 0.5 MB. The owner raised the target to 90 MB (2026-12-10).
- Each Claude Code worker is its own Node process (roughly 150-300 MB while running); worker count drives total RAM more than the hub does.
- Local models through Claude Code need its prompt to fit their context window; `CLAUDE_CODE_SIMPLE=1` (3 tools) is the fallback for 32K windows, which limits what those workers can do.
- Codex CLI: confirm flags and auth once installed. The Extensions tab reads Codex's MCP servers but doesn't write them yet.
- Extensions: preview plans live in memory and expire after 15 minutes. A running Claude Code session may hold its own copy of `~/.claude.json`; the hub's write is atomic and checked, but such a session picks up the change only when restarted. Turned-off skills and agents sit in `.hub-disabled`; a future tool version that scanned dot-folders would load them again (neither does today).
- Antigravity ACP vs print mode for long multi-turn tasks: decide when building the adapter.
