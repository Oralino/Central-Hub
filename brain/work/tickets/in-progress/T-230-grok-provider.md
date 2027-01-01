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

## Plan
1. **Probe (decides the rest).** Install the CLI, the owner signs in, record real ACP and streaming-json output in a scratch folder. Confirm: permission requests, modes, model and effort per session, resume, cancel, a second prompt during a reply, token usage, and whether the whole process tree stops. Update this plan with what differs.
2. **Chats.** Find, install and update the CLI; sign-in state; model list; the adapter; approvals; stop; resume; history; logo and names; the Settings row.
3. **Team and jobs.** Roster entry, reviewer (read-only) and writer members, build-job workers in worktrees, handoff between models, usage and prices, phone policy entries.
4. **Extensions and rules.** Show Grok's MCP servers and skills. Writing to `~/.grok/config.toml` only with the usual preview and backup.
5. **API.** Grok API entry in the API tab, Settings and Roster, with the key in Credential Manager.

All in one pull request, with dev-app tests, `align`, screenshots and a reviewer.

## Risks
- Grok loads Claude's MCP servers by itself, so Central must not add the same ones twice.
- The sandbox page doesn't mention Windows. Until proven otherwise, Central treats Grok as unconfined and relies on approvals and worktrees.
- A reviewer must be unable to write. If the probe can't show that, Grok is not offered as a reviewer.
- If a saved API key is used, it lives in Credential Manager and goes only into the process environment.
- Plan use may not be readable; then the Usage page shows tokens only and says so.

## Changes
Branch `feat/T-230-grok-provider`. So far: this ticket, the mockup, and the Grok logo files.

## Verification
Mockup picture opened and checked. No app code changed yet.
