# T-130: Subagents on any model

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-20 · **Closed:** -
- **GitHub Issue:** -

## Summary
Let any chat's main agent start subagents on other models: a Claude chat can use Gemini, GPT or a local model as subagents, and a Gemini, Codex or local-model chat can use Claude the same way. The owner can open each subagent and read its whole conversation, live, the way a chat reads.

## Decision
- **How:** Central runs one localhost "hub agents" MCP server (same pattern as `orchestrator/hub_mcp.rs` and the approval server: a random bearer token per run, which identifies the chat). Tools: `list_models`, `start_subagent(model, role, prompt)`, `wait_subagent(id, timeout)` (each call blocks for 5 min at most, so MCP tool timeouts never hit), `cancel_subagent(id)`. Central runs the subagent with its existing adapters (Claude Code, `codex app-server`, `agy acp`, Ollama, Strata, APIs) and returns its final answer, cut to a set size.
- **How each parent gets the tools:** Claude Code (including Ollama and Strata chats on the Claude Code engine) through `--mcp-config`; Codex through the `config` object on `thread/start` / `thread/resume` (`mcp_servers.<name>.url` + `bearer_token_env_var`, token only in the child env); Antigravity through `session/new` / `session/resume` `mcpServers` (agy 1.5.32 `initialize` reports `mcpCapabilities: {http: true}`); Plain-engine chats through the hub's tool loop, offering only these tools.
- **Access (owner, 2026-12-20):** the main agent states a role. `reviewer` and `qa` are read only; `coder` and `writer` can edit. That is capped by the model's setting and by the parent chat's own mode (a Plan-mode chat can't start a writer). In "Ask every time" chats, starting a writer asks the owner.
- **Per-model settings (owner, 2026-12-20):** Settings › Subagents lists every model (each Claude model, each Gemini, each Codex model, each local model, each API model) with Off / Read only / Read and write. Off hides it from `list_models`, so the main agent can't call it. Paid-API models start Off. The whole feature is off until turned on.
- **No nesting (owner, 2026-12-20):** subagents never get these tools.
- **Where writers work (owner, 2026-12-20):** one writer at a time works in the chat's folder; a second writer started while one runs gets its own worktree and branch, with "Merge into chat" on its card. Reviewers and QA read the chat's folder.
- **Seeing inside (owner, 2026-12-20):** clicking a subagent's card or its Subagents row opens its conversation in a side-panel tab: the brief, thinking, tool steps, replies and the answer it returned; live while running, readable afterwards, read only with Stop. Claude Code's own subagents open the same way from their transcript files.
- **Defaults:** 3 subagents running at once per chat (owner, 2026-12-20: adjustable 1 to 8; above that it's memory and waiting, not speed; at most one local-model subagent at a time since local models share the GPU), 400k token budget per chat; Stop on the chat, closing it or quitting stops every subagent (Job Objects).
- **Rejected:** a proxy that points Claude Code's own subagents at another model (Claude parents only, translates every request, the `model` field takes Claude names only); each CLI's own subagent system (own models only); each CLI as an MCP server of the others, e.g. `codex mcp-server` (pairwise wiring, edits global configs, no shared quotas, usage, Stop or Subagents row).
- Mockup: [cross-model-subagents-proposal.html](../../../design/mockups/cross-model-subagents-proposal.html).
- Always-hard areas: process lifecycle, worktrees, credentials, cost limits, the tool loop.

## Contract between core and UI (first PR)
- **Settings** `AppSettings.subagents`: `{ enabled: boolean (false), maxRunning: number (3, 1..=8), budgetTokens: number (400000, 10000..=5000000), models: Record<modelKey, "off"|"read"|"write"> }`. A missing key takes the model's `defaultAccess`.
- **Model keys:** `claude:<alias>` (opus, sonnet, haiku), `agy:<family id>`, `codex:<model id>`, `local:<source>:<model>` (ollama, strata, freellm; run on the Claude Code engine), `api:anthropic:<model>`, `api:openai:<model>`.
- **`list_subagent_models() -> SubagentModel[]`**: `{ key, label, provider: "claude"|"antigravity"|"codex"|"ollama"|"strata"|"freellm"|"anthropic"|"openai", group: "Claude Code"|"Antigravity"|"Codex"|"Local"|"Paid API", paysFrom: string, paid: boolean, defaultAccess, unavailable: string|null }` (`unavailable` says why a listed model can't run as a subagent yet, e.g. OpenAI API has no tool-using engine).
- **Subagent rows:** the existing `Subagent` event (parent's `chat-event`) gains `hub: HubSubagentInfo | null`: `{ modelKey, model, provider, role: "reviewer"|"qa"|"coder"|"writer", access: "read"|"write", place: "chat"|"worktree", tokens: number, brief: string }`. Hub subagent ids start `hub-`.
- **Inside a subagent:** live `subagent-event` `{ subagentId, event }` (the same event shapes as `chat-event`); `get_subagent_log(subagentId) -> { subagent: Subagent, events: ProviderEvent[] }` (kept in memory and saved to `<app data>/subagents/<id>.json` when it ends, so it opens after a restart); `cancel_subagent(subagentId) -> boolean`.

## Plan
1. Probes: `agy acp` loads tools from a per-session HTTP MCP server on a real prompt; Codex app-server loads them from the `config` object; `--mcp-config` tools still load under `CLAUDE_CODE_SIMPLE=1` (small-context Strata).
2. Hub agents server + Claude Code parents, read-only subagents, subagent tab.
3. Codex and Antigravity parents.
4. Plain-engine parents through the tool loop.
5. Writers, the worktree for a second writer, Merge into chat.

## Probes (2026-12-20, phase 1)
A throwaway localhost Streamable HTTP MCP server (one `ping` tool, bearer token checked) and each CLI in an empty temp folder:
- **Antigravity** (`agy acp` 1.5.32): `session/new` with `mcpServers: [{type: "http", name, url, headers: [{name: "Authorization", value: "Bearer …"}]}]` connected with the token, listed the tool and called it on a real prompt. The call comes with a `session/request_permission` (title `MCP Tool ping`), which the hub rejects today outside Full access: the hub must allow its own subagent tools there.
- **Codex** (`codex app-server` 0.177.4): `thread/start` `config` with `mcp_servers.<name>.url` + `mcp_servers.<name>.bearer_token_env_var` (token only in the child env) connected and listed the tool, but with `approvalPolicy: "never"` the call failed ("requires approval"). Adding `mcp_servers.<name>.default_tools_approval_mode = "approve"` made it complete.
- **Claude Code** with `CLAUDE_CODE_SIMPLE=1`: `--mcp-config` + `--strict-mcp-config` tools still load in simple mode (`init` listed `mcp__probe__ping`, server connected). The prompt itself failed with "Not logged in", since simple mode skips the plan login; Strata chats point at their own endpoint, so this doesn't apply to them.

## Changes
- Mockup: `brain/design/mockups/cross-model-subagents-proposal.html` (+ `.png`).
- Core (lead): `src-tauri/src/subagents/` (`mod.rs` registry, queue, budget, launcher, commands; `catalog.rs`; `parent.rs`; `server.rs`; `tests.rs`), `AppSettings.subagents` (`store/model.rs`), `Subagent.hub` (`providers/mod.rs`, four parsers), wiring in `chats/runs.rs` (`cli_start`, `launch_with_reservation`), `chats/mod.rs` (hidden sessions), `lib.rs`, `approvals/mod.rs` (module visibility).
- UI (engineer): `src/settings/SubagentsSettings.tsx`, `src/components/SubagentCards.tsx`, `SubagentParts.tsx`, `SubagentsRow.tsx`, `src/artifacts/SubagentArtifact.tsx` (+ store, kinds, panel), `src/chats/api.ts`, `liveRuns.ts`, `ChatView.tsx`, `src/settings/api.ts`, dev mocks.
- Branch `feat/T-130-cross-model-subagents`. Commits and PR: TBD.

## Verification
Dev app (`npm run dev:debug`, driven with `scripts/cdp/cdp.mjs`, 2026-12-20):
- Settings › Subagents: the switch saves `enabled`; the per-model table lists Claude Code, Antigravity, Codex and Anthropic API models (Anthropic API Off by default; Ollama and Strata weren't running, so not listed); Opus set to Off saved as `claude:opus: off`.
- **Claude Code parent (Haiku) → Antigravity subagent (Gemini Neon):** `hub_list_models` gave 13 models (Opus hidden); the reviewer read `package.json` and answered `0.1.5` (correct); card and Subagents row showed Done with 24.7k tokens; the subagent tab showed the brief, thinking, the `read_file` step and the answer. The Antigravity session stayed out of the sidebar.
- **Codex parent (GPT-6-Luna) → Claude Code subagent (Haiku):** answered `central-hub` (correct). No Claude Code session file was saved for the subagent.
- **Antigravity parent (Gemini Neon) → Codex subagent (GPT-6-Luna, qa):** answered `12`, the real number of `package.json` scripts. No Codex session file was saved for it (ephemeral).
- **Stop:** `cancel_subagent` on a running Gemini Carbon subagent ended it as failed; the parent was told "stopped by the owner"; no `agy` process was left.
- **Limit:** with 1 at once, two subagents started together: the second queued, then ran; both answered. Its "0 ahead of it" message misled the parent, so it now says why it waits and that `hub_wait_subagent` waits through the queue.
- One run was lost to the dev app restarting itself mid-test (`tauri dev` reported `build.rs` changed); it was rerun.
- Settings were put back to off afterwards.
Checks: `cargo test` 967 passed (17 new subagent tests), clippy and fmt clean; typecheck, lint, format:check, `npm test` (109) pass.
QA (`qa-checker`): every check passed (typecheck, lint, format, `npm test`, build, `cargo fmt`, clippy, `cargo test` 967); the `eprintln!`, chunk-size and test-URL notes are old code or intended.
Review (`code-reviewer`): no deadlock or cross-chat access found. Fixed: an answer was lost when a stop or the budget landed just after it; ended subagents stayed in memory all session (now text and prompt are dropped and only the newest 30 kept; older ones load from disk); logs were written while holding the lock (now on their own thread); the tab could miss events while its listener started (now the log loads once the listener is live); the access buttons' names lacked the model ("Off for Fable 5.2" now) and the row's label hid its state; the Settings text promised writers, which aren't available yet; a crashed event thread left a subagent running forever (now a drop guard ends it). Not changed: Antigravity's permission title has no server name, so a tool of another server with the same `hub_*` name would also be allowed (no such server exists; noted); a run id is never reused, so a replaced token can't strand subagents.
Retest after the fixes (dev app): a new Haiku chat → Gemini Carbon reviewer, tab opened while it ran: it showed the live steps. It found two more bugs, fixed and retested: Antigravity refuses commands in read-only mode, and a subagent that then ended with an empty reply was reported "finished" with no text (now it ends failed, naming the refused steps, and the brief tells it to read files when a command is refused); the tab kept "Starting" and Stop after the end, because a new chat changes key after the tab opened (status rows now also go on the subagent's own stream). Retest: a new Antigravity chat (Gemini Neon) → Codex reviewer: correct answer; the tab followed it live and ended on Done. `cargo test` 968 + 2 new subagent tests, clippy, fmt, typecheck, lint, format, `npm test` pass. Settings put back to off.
Not tested: Ollama/Strata subagents and parents (servers not running), the token budget in the app (unit-tested), light theme, a narrow window.
