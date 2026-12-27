# T-186: Rename chats, and new chats name themselves

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-27, **Closed:** 2026-12-27
- **GitHub Issue:** -
- **PR:** #166, merged as `06aac70`

## Summary
The sidebar had no way to rename a chat, and a new chat was often titled with the whole first message.

## Decision
- **Rename** in a chat row's menu (Projects, Chats, Archived), a dialog approved from
  [the mockup](../../../design/mockups/chat-rename-proposal.png). "Use original name" drops it.
- The name is Central's own (`chat-names.json`), shared by every segment of a switched chat.
  Claude Code, Codex and Antigravity files are not written, so they keep their own titles.
- A new chat's model opens its first reply with `<chat-title>…</chat-title>`, the same inline way
  as the next-message suggestion (T-101), so most names need no extra call. The owner's name always wins.
  The instruction is in every chat's system prompt, not only the first turn's, so the prompt cache holds.
- **Backup call** (owner: it has to work for everyone, every time). Models skip the title line now and
  then; Codex did in more than half of 15 test chats. When a new chat's first reply has no name, `chats/naming.rs` asks
  that chat's own provider in a call of its own: Haiku for Claude Code, else the chat's own model.
  It tries three times, and again after the chat's next reply if the provider was busy, offline or
  Central was closed (`unnamed` in `chat-names.json`). Other chat apps (Open WebUI, LibreChat,
  OpenCode) name chats with a separate call too. A stronger instruction did not help Codex.
- Rejected: only the separate call (a call for every chat instead of just the missed ones); editing
  the tools' chat files.
- Folder (project) headings keep their folder names.

## Changes
`chats/names.rs` (new), `chats/{mod,model,runs,next_prompt}.rs`, `providers/chat_guide.rs`, `lib.rs`,
`ChatNameDialog.tsx` (new), `ProjectsTree.tsx`, `App.tsx`, `nextPrompt.ts`, `api.ts`, `devMock.ts`,
`edit.svg` icon. Branch `feat/T-186-rename-and-name-chats`.

## Verification
Dev app, dark theme, test chats in a `-scratch` folder (all archived afterwards):
- A new chat named itself on Claude Code, Codex and Antigravity; the tag didn't show, also
  after a reload, and a second turn didn't name it again.
- Rename from the row menu and from Archived; empty name, 200 characters, bad id, "Use original name";
  the chat header followed the new name.
- Not run: a chat on a paid API; narrow window.

Checks: typecheck, lint, Prettier, `cargo fmt`, clippy, `cargo test` (1131 passed on the last run; the timing test
`a_closed_client_closes_the_upstream_request` failed once and passed alone).

Review: one bug, a quoted title tag could rename a chat; fixed (the tag
must open the reply), naming re-tested on Claude Code, and the follow-up found nothing. Only chats
started from now on name themselves; old chats are left as they are.

After merging `main` (0.1.13, the reworked run loop): 1147 Rust tests and every other check passed,
a new chat named itself and was renamed in the dev app, and the reviewer found no regression.
Light theme checked in the browser mock: ![menu](../shots/T-186/menu.png) ![dialog](../shots/T-186/dialog.png)

### Audit before the merge
A second look at the branch found four bugs the first tests missed, as they used one-line questions
and no model switch. All are fixed:
- The title line showed in the steps when the model used a tool after it (`replyGroups.ts`).
- After a model switch "Use original name" gave the rename back: the thread was made with the shown
  title. `ChatsState.last` now keeps own titles, `summary` puts Central's names over them.
- Usage kept a switched chat's old name (`thread_title`).
- Search matched and showed the hidden line.

Also: a title after a short lead-in counts, the header follows a rename made in Archived, names go up
to 120 characters like the tools' titles, `names.rs` uses the shared `JsonFile`, and the open chat's
title comes from `chat_title` instead of a full scan.

Dev app: a chat that wrote its title before a tool step showed no tag in the open steps; a renamed
chat was switched to another model, renamed again (Usage followed) and reset to its first title;
search for the tag found nothing; an archived chat's rename reached the open header. All test chats
archived. Checks: 1149 Rust tests, 206 UI tests, clippy, fmt, lint, typecheck, build, Prettier.
Second review: one mismatch in counting emoji between the UI and the core, fixed.
PR: https://github.com/Oralino/Central-Hub/pull/166

### Backup call
Dev app, with the instruction taken out for the test so every first reply missed: 12 of 12 chats got a
name (Codex on two models, Claude Code, Antigravity), one of them after Central was closed before it
was named and then continued. With the final code: 7 of 7, also on a local Ollama model. The slowest
took about a minute, while the provider refused calls for coming too fast (12 test chats at once).
