# T-230: Grok as a provider

- **Type:** feature
- **Status:** in progress
- **Opened:** 2027-01-01 · **Closed:** -
- **GitHub Issue:** -

## Summary
Use Grok in Central like Claude Code, Antigravity and Codex: in chats, in build jobs and as a team member.
Mockup: [grok-provider.png](../../../design/mockups/grok-provider.png) ([source](../../../design/mockups/grok-provider.html)).

## Research (2027-01-01, docs.grok.com)
Read from the official docs. Nothing was installed or run, so how the CLI behaves on this PC is unconfirmed.

| Option | What it is | Fit |
|---|---|---|
| Grok Build CLI (`grok`) | Coding agent for the terminal. Installs on Windows through PowerShell. | Best: same shape as Antigravity |
| Grok API | Pay per token. OpenAI-style Responses API, and Chat Completions (marked legacy), at `https://api.grok.com/v1` | Possible later, in the API tab |
| Grok Bot | xAI's own app with always-on bots on their own computers | Not a fit: no local agent to drive was found in the docs read |

- **Driving it:** `grok agent stdio` speaks the Agent Client Protocol (ACP), which Central already speaks with Antigravity. One-off runs: `grok -p --output-format streaming-json`, with `--model`, `--effort`, `--resume`, `--cwd`.
- **Sign-in:** `grok login` (browser) or `XAI_API_KEY`. A signed-in session wins over the key. ACP also needs an `authenticate` call after `initialize`.
- **Models:** `grok models` lists them. API prices per 1M tokens, prompts under 200k: Grok 4.7 and 4.6 $2 in, $6 out (double from 200k); Grok 4.3 $1.25 in, $2.50 out. Grok 5 Beta's API is limited to selected enterprise teams. Grok 4.7 Fast exists only in Grok Build, not on its free tier.
- **Effort:** low, medium, high, xhigh on 4.7 and 4.6.
- **Plans:** Free, Plus, Premium, Super, Ultra. `/usage` shows use inside the terminal; no command for other programs was found.
- **Shared setup:** Grok reads `AGENTS.md` and `CLAUDE.md`, and MCP servers from `~/.claude.json` and `.mcp.json`.

## Decision
Owner, 2027-01-01: mockup approved; add both the CLI and the API; all four steps in one pull request; testing uses the free Grok plan.

Add the Grok CLI over ACP for chats and team members, and its print mode for build-job workers, as Antigravity does.
- **Shared ACP code:** move the protocol parts of `antigravity_acp.rs` into a module both use; keep Antigravity's own parts (its database, subagents, `agy` tool names) where they are. Rejected: copying the 1,772-line file.
- **Rejected:** API only. It needs Central's own tool loop and always costs per token.
- **Rejected:** Grok Bot, see above.

## What the probe found (grok 2.0.31, free plan)
- One process per reply; nothing is left running after it ends or is stopped.
- Ask mode asks for edits, commands and MCP tools over ACP. Auto lets its own checker decide.
- `--disallowed-tools` does nothing in agent mode. `--deny Edit`, `Write`, `Bash` and `MCPTool` do hold: writing, deleting and shell commands all failed.
- A denied step ends Grok's turn, so Central sends the reason as the next prompt, as with Antigravity.
- A second message waits for the running answer.
- The project's rule files are not loaded, only `~/.claude/CLAUDE.md` and Grok's own. Central sends the rest when a chat starts.
- The free plan offers one model at one thinking level, so no level can be picked there.
- Chats are saved in `~/.grok/agent-host/sessions/<id>/`, not where the manual says.

## Changes
Branch `feat/T-230-grok-provider`.
- **Core:** `providers/acp.rs` (message steering and MCP servers, shared with Antigravity), `providers/grok_acp.rs` (the protocol), `providers/grok.rs` (start, sign-in, models). Hooked into `chats/runs.rs`, `approvals/acp.rs`, `subagents/`, `orchestrator/launchers.rs`, `rules/`, `browser/mcp.rs`.
- **History:** `chats/grok.rs`: list, open, search, archive, delete, usage.
- **API:** source `xai` in `providers/openai.rs`, `api_models.rs`, `credentials.rs`, `usage/pricing.rs`; plain chats and tool-loop workers.
- **Extensions:** Grok's MCP servers (add, turn off, remove, with preview and backup) and skills (read only). Servers Grok already takes from Claude Code are marked.
- **UI:** model menu, Settings rows, chat, Roster, Usage, new `provider-grok` colour.
- **Phone:** Grok chats work as the other agents' do; `grok_sign_in` is desktop only, as it opens the PC's browser.

## Limits
- No sandbox on Windows: Grok relies on approvals, worktrees and, for reviewers, the deny rules.
- Grok's own subagents can't be turned off in agent mode.
- Rules changed later don't reach a chat that is already open.
- Sign-in to online MCP servers is done in Grok (`/mcps`).
- Grok can't lead a build job.
- On the free plan Grok stopped agent use while its own figure said 52.5% used, so the share on the Usage tab isn't a promise. The reply then shows Grok's reason.
- With an API key, a run of many requests counts as one long prompt for the price, so its cost can be shown too high, never too low.

## Verification
TBD
