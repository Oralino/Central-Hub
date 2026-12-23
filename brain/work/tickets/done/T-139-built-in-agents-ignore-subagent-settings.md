# T-139: A CLI's own agents ignore Settings › Subagents

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-22
- **GitHub Issue:** -

## Summary
With Subagents on, a Claude Code chat gets Central's subagent tools, but keeps Claude Code's own `Agent` tool too. Rule files and habit make it use that one, so it runs Claude models only, whatever the owner set to Read or Read and write. On 2026-12-22 a chat on this repository ran `code-reviewer` and `qa-checker` (Haiku) that way, although Haiku was not enabled. Anyone who downloads Central can meet the same.

## Cause
`subagents/parent.rs` adds the `central_agents` tools; nothing takes the `Agent` tool away in a chat (`--disallowedTools` is used only for build jobs and subagents). Central's text tells the agent when its tools are useful, not that they replace the built-in ones. This repository's `CLAUDE.md` also asks for `qa-checker` and `code-reviewer` by name.

## Decision
The owner on 2026-12-22: this must work for everyone who uses the app, and Claude Code's helpers for searching code (`Explore`) and reading web pages (`web-fetch`) stay.

The same day: it must also hold with Codex or Antigravity as the chat's lead.

- With Subagents on, each CLI asks Central before it starts an agent of its own. Only the search and web helpers pass; the refusal tells the chat to use `hub_start_subagent` on an enabled model. One decision, `own_agents::check`, for all three:

| Lead | How it asks | Kept | If Central can't answer |
|---|---|---|---|
| Claude Code | http hook on the subagents server, in the run's `--settings` | `Explore`, `web-fetch` | no agent starts (2.1.295 or later) |
| Codex | command hook in the thread's `config`, trusted by its own hash (`hooks/list` first, 0.25 s) | `explorer` with GPT-5.6; none with GPT-6 | hook can't be set up: Codex's agents are turned off; hook fails while running: the agent starts |
| Antigravity | command hook in Central's own folder, passed with `--add-dir` | `research` | the agent starts |

- The command hooks run `central-hub.exe --agent-hook <tool>`, which answers and exits before the app starts.
- An allowlist, so agents from the owner's folder, a project or a plugin are covered without knowing their names. Nothing goes into the owner's or a project's config, and their own hooks keep working. With Subagents off nothing is limited.
- GPT-6 models have a newer Codex agent tool (`collaborationspawn_agent`) without agent types: each agent is a copy of the lead and its task is encrypted. No search helper can be told apart, so none starts and the chat is told to search itself.
- Refused too: Claude Code's `Workflow`, Antigravity's `define_subagent`, `swarm` and `run_workflow`.
- A helper loses a `model` the chat picked, so it stays on the chat's own. `web-fetch` runs on Haiku (Claude Code's choice).
- Claude Code's other built-in agents are also denied by name, so the chat isn't offered them.
- Central's text says to start the nearest role when rules name an agent, and to prefer another provider for reviews.
- This repository's `CLAUDE.md` now runs one reviewer through Central for both the review and the QA searches (owner, same day); the lead runs the check commands. Measured on this change: a separate QA subagent cost 18,500 new tokens, the same searches as a follow-up 6,400.
- **Rejected:** removing the agent tools (loses the helpers); Claude Code's `--tools "default,Agent(Explore,web-fetch)"` (turns the whole tool off); deny rules or text alone; Codex's `--dangerously-bypass-hook-trust` (would run a project's hooks too); hook files in the owner's `~/.gemini` or the project.
- A fixed row in Settings › Subagents, "Each tool's own agents", says so (approved by the owner from the mockup [T-139-own-agents-row.png](../../../design/mockups/T-139-own-agents-row.png)).

## Probes (2026-12-22, Haiku, empty folder)
| Way | `code-reviewer`, `general-purpose` | `Explore` | `web-fetch` |
|---|---|---|---|
| nothing | ran | ran | ran |
| `--disallowedTools "Agent(name)"` | refused, gone from the list | ran | ran |
| `--tools` with an allowlist | refused | refused | refused |
| command hook | refused with Central's text | ran | ran |
| http hook plus deny rules | refused with Central's text | ran; asked for Sonnet, stayed on Haiku like the chat | read example.com |
| http hook, server gone | refused | refused | refused |

Codex 0.179.0 and Antigravity 1.6.2, same day: without a hook both start their own `code-reviewer` or `worker`. With it those were refused and `explorer` and `research` answered. Codex runs a hook in PowerShell (a quoted path needs `&`), Antigravity in cmd.exe; a windowed program in a path with a space works in both. A Codex hook of the owner's keeps its trust beside ours.

## Changes
`src-tauri/src/subagents/own_agents.rs` (new), `subagents/parent.rs`, `subagents/server.rs`, `subagents/mod.rs`, `subagents/tests.rs`, `orchestrator/hub_mcp.rs` (paths under `/hooks/`), `rules/deliver.rs` (`edit_settings` shared), `lib.rs`, `src/settings/SubagentsSettings.tsx`, `CLAUDE.md`. Evidence: `T-139-settings-row.png`. Branch `feat/T-139-agents-follow-settings`; PR [#131](https://github.com/Oralino/Central-Hub/pull/131); commits: `9c956d4` docs: open tickets for imports, uncommitted worker files and built-in agents (T-137, T-138, T-139); `99aca03` docs: record how built-in agents can follow the subagent settings (T-139); `e190766` feat: keep a chat's own agents to its search and web helpers while Subagents is on (T-139); `1df7d54` docs: one reviewer does both the review and the QA searches (T-139); `8477c4f` feat: say in Settings which of a tool's own agents still start (T-139).

## Verification
- **Dev app**, a scratch project whose rules ask for `code-reviewer` after a change: a Claude Code lead was refused its own and ran the review on GPT-6-Luna, a Codex lead on Gemini Neon, an Antigravity lead on Sonnet, all through Central. `Explore` (also in Plan mode), `web-fetch`, `explorer` and `research` still answered; `general-purpose`, `worker` and `self` were refused, in follow-up messages of Codex and Antigravity chats too.
- After the review: Antigravity's `define_subagent`, `swarm` and `run_workflow` refused, and `research` kept on the chat's model when another was asked for; the same for Codex's `explorer`; GPT-6-Luna's copies refused and its review run on Gemini Neon.
- Settings row checked in the app, dark and light. The reviewer found the text "every subagent follows the models above" too broad; kept, as the other subagents go through Central, which enforces the models.
- **Checks:** `cargo test` 1076 passed, 14 ignored; clippy, fmt, `npm test`, lint, format and build pass.
- **Review** through Central: Gemini Neon, 8 findings. Fixed: `run_workflow` and a picked model got past the check, non-ASCII output through PowerShell, the hook file was not written whole, `Task` as a tool name, two weak tests. Kept: Codex found only as `codex.cmd` loses `explorer` (safe side).
- **Second review** by GPT-6-Luna: one finding, kept as a known limit: turning Subagents off while Codex or Antigravity replies keeps the limit until that reply ends.
- **QA:** the checks above by the lead; the mechanical searches by the same reviewer as a follow-up: nothing found.
- **Not tested in the app:** the installed release build, Claude Code chats on local models, Claude Code's `Workflow` (not offered on this account; unit test), turning Subagents off during a reply.
- **Known limits:** a refused agent shows as failed in the Subagents list. Claude Code with `disableAllHooks` in the owner's settings asks nobody. A Windows user folder with a `%NAME%` in it breaks Antigravity's hook, and its agents then start.
- Found on the way: [T-140](../in-progress/T-140-antigravity-research-in-accept-edits.md).
