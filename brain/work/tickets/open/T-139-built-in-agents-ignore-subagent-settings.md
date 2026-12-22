# T-139: A CLI's own agents ignore Settings › Subagents

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-22 · **Closed:** -
- **GitHub Issue:** -

## Summary
With Subagents on, a Claude Code chat gets Central's subagent tools, but keeps Claude Code's own `Agent` tool too. Rule files and habit make it use that one, so it runs Claude models only, whatever the owner set to Read or Read and write. On 2026-12-22 a chat on this repository ran `code-reviewer` and `qa-checker` (Haiku) that way, although Haiku was not enabled. Anyone who downloads Central can meet the same.

## Cause
`subagents/parent.rs` adds the `central_agents` tools; nothing takes the `Agent` tool away in a chat (`--disallowedTools` is used only for build jobs and subagents). Central's text tells the agent when its tools are useful, not that they replace the built-in ones. This repository's `CLAUDE.md` also asks for `qa-checker` and `code-reviewer` by name.

## Decision
The owner on 2026-12-22: this must work for everyone who uses the app, and Claude Code's helpers for searching code (`Explore`) and reading web pages (`web-fetch`) stay.

Proposed, probed on Claude Code 2.1.355:
- With Subagents on, each Claude Code chat gets a `PreToolUse` hook on `Agent` in the run's own `--settings`. It asks Central's local subagent server (type `http`, the run's token in a header through `allowedEnvVars`), which allows `Explore` and `web-fetch` and refuses every other agent with "start this with hub_start_subagent on an enabled model". Nothing goes into the owner's Claude settings. With Subagents off there is no hook.
- An allowlist, so agents from the owner's folder, a project or a plugin are covered without knowing their names.
- The hook also removes a `model` the chat asks for, so `Explore` stays on the chat's own model. `web-fetch` runs on Haiku (Claude Code's choice).
- `onFailure: "block"` (Claude Code 2.1.295 or later): if Central can't be reached no agent starts.
- `--disallowedTools "Agent(general-purpose)"` and the like for the other built-in ones, so the chat doesn't see them offered.
- Central's text tells the chat to start the nearest role when a rule file names an agent (`code-reviewer`, `qa-checker`), and to prefer another provider than its own for reviews.
- Change this repository's `CLAUDE.md` so the QA and review steps run on enabled models through Central.
- **Rejected:** removing the `Agent` tool (loses both helpers; `web-fetch` is the chat's only way to read a page when it is on); `--tools "default,Agent(Explore,web-fetch)"` (turns the whole tool off, probe); deny rules alone (need every agent's name); text alone (can be ignored).

To check while building: a `--settings` that already has hooks, whether Codex's and Antigravity's own agents need the same, forks and agent teams, Claude Code chats on local models.

## Probes (2026-12-22, Haiku, empty folder)
| Way | `code-reviewer`, `general-purpose` | `Explore` | `web-fetch` |
|---|---|---|---|
| nothing | ran | ran | ran |
| `--disallowedTools "Agent(name)"` | refused, gone from the list | ran | ran |
| `--tools` with an allowlist | refused | refused | refused |
| command hook | refused with Central's text | ran | ran |
| http hook plus deny rules | refused with Central's text | ran; asked for Sonnet, stayed on Haiku like the chat | read example.com |
| http hook, server gone | refused | refused | refused |

## Verification
To do: a chat asked for a review with only Gemini and Codex enabled uses one of them; `Explore` and `web-fetch` still work; with Subagents off, the built-in agents work as before.
