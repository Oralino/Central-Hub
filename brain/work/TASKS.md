# Tasks

Index of open and in-progress tickets. Closed ones: [DONE.md](DONE.md). Template: [tickets/_TEMPLATE.md](tickets/_TEMPLATE.md).

## In progress
- [T-139 A CLI's own agents ignore Settings › Subagents](tickets/in-progress/T-139-built-in-agents-ignore-subagent-settings.md): with Subagents on, Claude Code, Codex and Antigravity chats start agents only through Central, except their search and web helpers
- [T-136 Send nearly identical rule files once](tickets/in-progress/T-136-near-identical-rule-files.md): a project's drifted copies of `AGENTS.md`, `CLAUDE.md` and `GEMINI.md` all reach every agent
- [T-132 Update the CLI tools automatically](tickets/in-progress/T-132-tool-auto-update.md): Claude Code, Codex, Antigravity and Ollama are updated while nothing uses them; switch in Settings > Tools
- [T-131 Model lists update by themselves](tickets/in-progress/T-131-live-model-lists.md): Claude Code, Antigravity, Codex and API models are read from the tool or API that owns them
- [T-101 Tab suggestion and a worktree option in the branch picker](tickets/in-progress/T-101-tab-suggestion-and-worktrees.md): faint next-message guess after a reply, Tab to accept; a Worktree switch so a chat works in its own copy on a new branch, with Create PR, Merge to and Remove
- [T-121 Charts, question cards and images don't work in Codex, Antigravity and local-model chats](tickets/in-progress/T-121-provider-chat-rendering.md): one instructions text and one ` ```question ` card for every model; tested on Codex, Antigravity and Strata

## Open
- [T-140 Antigravity's research helper fails in Accept edits](tickets/open/T-140-antigravity-research-in-accept-edits.md): Central refuses the shell command it searches with
- [T-138 A build job blocks when a worker doesn't commit its files](tickets/open/T-138-uncommitted-worker-files.md): the lead sees an empty diff and the merge is refused
- [T-137 Rules imported with @file don't reach Codex and Antigravity](tickets/open/T-137-imports-in-codex-and-antigravity.md): they see only the `@docs/rules.md` line
