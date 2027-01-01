# Requirements

Owns: goal, features, owner decisions, scope, acceptance criteria. How it is built: [ARCHITECTURE.md](../engineering/ARCHITECTURE.md). How it looks: [DESIGN.md](../design/DESIGN.md). Work: [TASKS.md](../work/TASKS.md).

## Goal
A central hub where the owner sets up an orchestrator agent (e.g. Opus 5.5, medium effort) that delegates tasks to other LLM agents, so they work together to build apps. The owner chooses how many agents there are, which provider and model each uses, and what each is for. Agents can use the owner's existing `CLAUDE.md` / `AGENTS.md` files.

Target user: the owner, on their own Windows PC.

## Providers (agent kinds)
Each agent in the roster uses one provider. All are options; the owner enables the ones they use.

| Provider | How the hub talks to it | Notes |
|---|---|---|
| Claude Code CLI | spawns `claude` headless with the owner's plan login | loads `CLAUDE.md` and agents automatically |
| Anthropic API | HTTP with an API key | per-agent choice vs the CLI (owner decision) |
| OpenAI / Codex | OpenAI API with a key, or the Codex CLI if installed | added 2026-12-09 "in case I ever use it"; Codex CLI not installed today |
| Ollama | local HTTP API (installed at `H:\AI Apps\ollama`) | coding via either harness, see below |
| Strata | local inference server (`H:\Strata`, github.com/niko1221/strata) | supports `strata connect claude-code` |
| Antigravity | Antigravity's own headless CLI `agy` (found by T-003), so no desktop automation | uses the owner's Antigravity login and quota |
| Grok CLI | Grok's own headless CLI `grok`, over the Agent Client Protocol | added 2027-01-01 (T-230); signs in with `grok login`, else a saved xAI key; uses the owner's Grok plan |
| Grok API | HTTP with an API key | plain chats and the hub's tool loop for workers |

Raw-model workers (Ollama, Strata, and any API model) do coding work through a harness chosen in settings, per agent: **(A)** Claude Code CLI pointed at the model's endpoint, or **(B)** the hub's own tool loop (read, write, run command inside the worktree). Owner decision: both, selectable.

## MVP features
0. **Chat window (main screen)**: a chat like Claude Desktop with the orchestrator as the owner's assistant. The owner picks the LLM (any provider/model) and thinking level per chat; the assistant can answer directly or start and steer build jobs from the conversation. Recent chats are listed. Chats can be grouped in project folders in the sidebar, like Claude Desktop: a project links to a code folder on disk, its chats and jobs default to that folder, and loose chats stay outside any project. (Owner decisions 2026-12-09.)
   - **Project instructions:** the project's own instruction files are used as they are; the hub never creates a second copy. It detects `CLAUDE.md` (Claude Code), `AGENTS.md` (Codex and Antigravity), `GEMINI.md` and `.agents/rules/*.md` (Antigravity; legacy `.agent/rules/`). When none exist, the hub offers to (a) help write one through a short chat with the assistant, or (b) import one from the owner's existing setups: Claude (`~/.claude/CLAUDE.md`), Codex (`~/.codex/AGENTS.md`), Antigravity (`~/.gemini/GEMINI.md`, `~/.gemini/AGENTS.md`, `~/.gemini/config/rules/*.md` or its plugin rules, which strip a `trigger:` frontmatter on import), or another project. The owner picks the file name(s) and reviews the file before it is written. Default suggestion: `CLAUDE.md` plus `AGENTS.md`, which together cover all three agent tools. Per-project defaults (model, thinking level, roster) live in project settings.
1. **Agent roster editor**: add/remove agents; per agent pick provider, model, effort, role, harness and count; save rosters as presets. The same team works in chats, led by the model the owner talks to (owner, 2026-12-22, T-144).
2. **Run a build job**: give a goal and a target project folder; the orchestrator plans, assigns tasks to workers, reviews results and merges them.
3. **Live progress view**: per-agent status, logs and the task board while a job runs; cancel a job or one agent.
4. **Token/cost tracking**: usage per agent and per job; plan-based vs API-billed cost shown apart. Shows how much of each provider's 5-hour and weekly quota is left (Claude Code plan, Antigravity's Gemini and Claude/GPT pools, and any other provider that reports one).

5. **Extensions tab** (T-005): MCP servers, plugins/mods, skills and agents from Claude Code, Antigravity and Codex in one tab, with full management (add, edit, remove, turn on/off, install), each write previewed and backed up; per-extension sharing with hub agents on other tools; claude.ai connectors shown read-only. (Owner decisions 2026-12-09.) Any chat's agent can find an extension in a catalogue and suggest it on a card; only the owner can add it, in every permission mode (T-211, owner, 2026-12-29). Discover browses the same catalogue, with plugins for all three tools, community search on request, pasted servers and updates (T-212).

## Owner decisions (2026-12-09)
- Desktop app, lightweight (Electron rejected for RAM). Stack: Tauri 2 + Rust core, React + TypeScript + Tailwind CSS UI.
- Windows only.
- Orchestrator power: both Claude Code (plan login) and Anthropic API, selectable.
- Teamwork model: orchestrator assigns tasks; each worker works in its own git worktree/branch of the target project's repo; orchestrator merges into a job branch the owner reviews.
- Antigravity: drive the app itself rather than swapping in the Gemini API.
- OpenAI/Codex included as an optional provider.
- Every UI design step gets a visual mockup shown to the owner first.
- App name: Central. Repo: https://github.com/Oralino/Central-Hub (public).

## Owner decisions (2026-12-10)
- **Cost and token limits:** no limit by default, the same as Claude Code and Antigravity, which only stop at the account's 5-hour and weekly quotas. The hub shows how much of each quota is left. The owner can set a limit in Settings if they want one (for Claude Code it maps to `--max-budget-usd`). The hub keeps its own guard that stops a run with no output for 30 minutes.

## Owner decisions (2026-12-21)
- **Models and tools stay current by themselves:** model lists are read from each CLI and API (T-131). The CLIs, Ollama included, are updated automatically while nothing uses them, on by default with a switch in Settings (T-132). First installs still ask.

## Owner decisions (2026-12-27)
- **Central on the phone** (T-187): a home-screen app for iPhone and Android, served by Central on the PC and reached through Tailscale, with every feature that makes sense on a phone. New desktop features get a phone version when that makes sense. Risky steps ask for Face ID or fingerprint by default, with a setting to turn that off. A native app may follow later.

## Owner decisions (2027-01-01)
- Add Grok through its CLI and its API (T-230).

## Out of scope (for now)
- Mac/Linux.
- Shared chat room where all agents see one conversation.
- Hosting or cloud deployment of the hub.

## Acceptance criteria (MVP)
- Idle RAM of the whole app (Rust process plus its WebView2 processes; agent processes excluded) under 200 MB private working set with the window visible, measured with `scripts/measure-ram.ps1`. Owner decision 2026-12-09 (T-006): 80 MB; raised to 90 MB on 2026-12-10 (T-009) when the real sidebar brought it to 85–87 MB; raised to 200 MB on 2026-12-10 (T-011) after T-011 measured 87.1–90.9 MB. Measured on T-006: 79 MB visible, 66 MB minimized, with WebView2's own background features kept on (owner decision); runs vary by about 2 MB.
- A job with an orchestrator plus at least two workers of different providers completes on a test repo, leaving a reviewable job branch and no orphaned processes.
- Cancelling a job stops every agent process it started.
- API keys never appear in files, logs or the UI.
- Usage totals per job match the providers' reported token counts.

## TBD
- Whether `AGENTS.md` (Codex convention) is passed to non-Claude workers, and how.
