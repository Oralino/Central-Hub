# T-140: Antigravity's research helper fails in Accept edits

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-23
- **GitHub Issue:** -

## Summary
In an Antigravity chat in Accept edits, `research` tries to search with a shell command. Central refuses the command, the reply ends and the helper is listed as "stopped when the reply ended". Four of four tries on 2026-12-22 (1.6.2, Gemini Hydrogen); in Full access it answers. Found while testing [T-139](../done/T-139-built-in-agents-ignore-subagent-settings.md), whose check doesn't look at shell commands.

It also stops a coder: on 2026-12-23 Gemini Neon, a writer on the chat's team, ran `Get-ChildItem` to list the tests, was refused, and ended without writing anything. It finished the same task when told to use no shell commands. The message then said "it runs read only", which is wrong for a writer: `subagents/mod.rs` adds those words to every refusal.

## Cause
The hub answers Antigravity's request to run a command with a refusal outside Full access (`providers/antigravity_acp.rs`), as it can't ask the owner there.

## Decision
The owner chose approval cards (2026-12-23), over allowing read-only commands. Parked the same day until the side panel (T-151) is finished; no code written yet.

Found by probe (`agy acp`, Gemini Neon low, 2026-12-23):
- A request offers only `allow` (`allow_once`) and `deny` (`reject_once`). The command is in `toolCall.args.CommandLine`. An answer sent late is fine, and after Allow the reply goes on.
- After Deny the turn ends at once with no text, so the card's reason would be lost. A message sent before the turn ended was refused ("waiting for a permission"); sending it after the turn ends is untested.
- In Accept edits and in Plan, a file write was never asked about. Plan mode doesn't stop writes; in Accept edits one landed outside the chat's folder.

Plan for the build:
- Take the request before the parser refuses it, hand it to the approval broker (`approvals/`), and write the answer back through the run's input. The idle limit pauses meanwhile, as for Claude Code.
- `allow_own_tool` (`subagents/parent.rs`) still comes first, so the hub's own tools don't ask.
- A subagent's request shows in the docked card for other chats. Writers ask; reviewers and QA stay refused.
- The cards say "Claude Code" and "Claude CLI" in fixed text; that has to name the agent that asks.

## Changes
Branch `fix/T-154-T-140-browser-and-approvals`: `approvals/acp.rs` (new), the broker names who asks, Antigravity chats and writer subagents ask, "Ask every time" is offered for Antigravity, and a writer's error no longer says it runs read only. `App.tsx` now counts any chat in view, so an Antigravity chat shows one card, not also the corner one. Build-job workers are unchanged.

## Verification
In the dev app, Gemini Neon low, 2026-12-23:
- Ask every time: denied with a reason, the agent read it, used its file tool and finished. A file write showed a card and nothing was written while it waited.
- Accept edits: a shell command showed a card; "Allow for this chat" ran it and the same command then ran with no card.
- Stop with a card waiting removed it.
- A writer subagent's card showed with its name.

Checks: lint, format, build, `cargo fmt`, clippy and `cargo test` (1107 passed) pass. Review (GPT-6-Luna): one finding, that a command naming no folder can be saved for the chat. Not changed: Antigravity's requests carry no folder, so they run in the chat's, and one naming another folder is allowed once only.

Second round, same day:
- The built-in `research` helper in Accept edits: its command showed a card; allowed once, it finished and answered. This is the bug the ticket was opened for.
- Plan mode: a command and a file write each showed a card, and nothing was written while it waited. The earlier probe saw no request for a write in Plan; in the app there was one.
- Timeout: after 10 minutes the request was denied, the agent was told and carried on.
- Light theme and the smallest window (1000 x 640): the card fits and its buttons are reached by scrolling. No sideways scroll.

Display fixes, same day, after the owner asked for them:
- A new card scrolls into view, so the message box and the "1 file" chip no longer cover its buttons.
- In a narrow window the docked card sits above the message box, left of the rail.
- A write is "Editing" while it waits and "Denied" when refused, also after the chat is reread from Antigravity's history, and is only counted once it lands.

Checked in the dev app: allow, deny and reopen; the docked card at 1000, 1280 and 1920 wide. Checks: 1109 Rust and 143 frontend tests, clippy, lint, build. Review (GPT-6-Luna): one finding (a late Claude Code refusal could mark the wrong step), fixed; no more on the recheck. Claude Code's own refusals were not tried in the app.

## Closed
Merged in [PR 145](https://github.com/Oralino/Central-Hub/pull/145). Commits:
- `64c59d3` feat: ask the owner on a card in Antigravity chats, keep Central's commands to its own window (T-140, T-154)
- `5ff614a` feat: show what an Antigravity agent says its command does (T-140)
- `bea628c` fix: show one approval card in an Antigravity chat, record T-140 and T-154 (T-140, T-154)
- `782717c` fix: keep approval cards clear, call a step done only when it was, and count a new chat's first write (T-140, T-155)
