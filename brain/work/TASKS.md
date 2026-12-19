# Tasks

Index of open and in-progress tickets. Closed ones: [DONE.md](DONE.md). Template: [tickets/_TEMPLATE.md](tickets/_TEMPLATE.md).

## In progress
- [T-128 A message shows twice in Codex and Antigravity chats](tickets/in-progress/T-128-doubled-live-messages.md): the reloaded history now leaves out the turns the live view still shows
- [T-127 A new message ends a chat's background workers without asking](tickets/in-progress/T-127-next-message-ends-workers.md): the message is steered into the process still running them, so they keep going; Stop interrupts only that answer; files, a model or mode change ask first
- [T-126 Chats keep "working" after a subagent or a command is done](tickets/in-progress/T-126-hang-detection.md): subagents end on the CLI's exact task notice, the answer after a background task isn't cut off, a run ends with its process instead of its leftovers
- [T-125 Artifacts belong to the chat that opened them](tickets/in-progress/T-125-per-chat-artifacts.md): browser tool calls name their chat run, one browser per chat in the core, every side panel tab owned by its chat
- [T-121 Rename the app to Central](tickets/in-progress/T-121-rename-central.md): display name only; identifiers, saved keys, data folder and repo URL unchanged
- [T-122 A message sent after idle vanishes until the chat is reopened](tickets/in-progress/T-122-resume-notice-hides-message.md): Claude Code 2.1.334's resume notice has no `reason`, so its empty result ended the reply early
- [T-123 A console window flashes open and shut](tickets/in-progress/T-123-console-window-flash.md): agy's background updater opens it; the hub now starts agy with its auto-update off
- [T-104 A dev app started from an agent chat carries that chat's session variables](tickets/in-progress/T-104-session-env-leak.md): the hub drops the parent session's variables from every CLI it spawns; owner to confirm the stuck "working" symptom is gone
- [T-108 Codex as a chat model](tickets/in-progress/T-108-codex-chats.md): start, continue, list and read Codex chats; Codex group in the picker
- [T-109 Codex usage counts cached input twice](tickets/in-progress/T-109-codex-cached-input.md): input tokens now exclude cached input, for workers and chats
- [T-110 Send a message while a chat is working](tickets/in-progress/T-110-send-while-working.md): Steer (Enter) or Queue (Ctrl+Enter) while a reply runs; Antigravity moves to `agy acp`, Codex to `codex app-server`
- [T-111 A stopped Claude Code chat shows `<synthetic>` as its model](tickets/in-progress/T-111-synthetic-model.md): the transcript reader skips Claude Code's placeholder model
- [T-112 Antigravity chats show "Antigravity" instead of their model's name](tickets/in-progress/T-112-antigravity-model-names.md): the model comes from the conversation file, named as in the picker
- [T-114 Codex plan usage on the Usage tab and in the chat's usage chip](tickets/in-progress/T-114-codex-usage.md): `get_provider_quotas` returns a Codex entry read free from the session files and app-server updates; UI is a separate task
- [T-117 Reviewer and QA workers never get write access](tickets/in-progress/T-117-read-only-reviewer-qa.md): read-only by role kind in every launcher; not yet tested in the dev app
- [T-116 Tool setup in Settings](tickets/in-progress/T-116-tool-setup.md): a "Tools" section shows each CLI tool's status, installs it from the app, or locates an existing exe; located paths in `tool-paths.json`
- [T-116 Users can't see that the agent is thinking, and the steps vanish when a reply ends](tickets/in-progress/T-116-live-thinking.md): "Thinking…" in the Working row from the thought's start; the newest reply's steps stay open
- [T-119 The reply fold can only be closed from its top, and long folds bury their progress texts](tickets/in-progress/T-119-fold-controls.md): sticky header and "Collapse steps"; sections folded under each progress text; "Jump to steps" after 5 steps while the fold is open

## Open
- [T-113 Show Antigravity subagents in chats on `agy acp`](tickets/open/T-113-antigravity-acp-subagents.md) (owner): needs one real subagent run once Antigravity quota resets
- [T-114 Codex plan usage in the Usage tab and chat chip](tickets/in-progress/T-114-codex-plan-usage.md): frontend done; live Codex quota reader not in this branch
- [T-107 Choose the default team in the Roster tab](tickets/in-progress/T-107-default-team.md): Default team switch; Start job and Home start from it
