# T-186: Rename chats, and new chats name themselves

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-27 · **Closed:** -
- **GitHub Issue:** -

## Summary
The sidebar had no way to rename a chat, and a new chat was often titled with the whole first message.

## Decision
- **Rename** in a chat row's menu (Projects, Chats, Archived), a dialog approved from
  [the mockup](../../../design/mockups/chat-rename-proposal.png). "Use original name" drops it.
- The name is Central's own (`chat-names.json`), shared by every segment of a switched chat.
  Claude Code, Codex and Antigravity files are not written, so they keep their own titles.
- A new chat's model opens its first reply with `<chat-title>…</chat-title>`, the same inline way
  as the next-message suggestion (T-101): no extra model call. The owner's name always wins.
  The instruction is in every chat's system prompt, not only the first turn's, so the prompt cache holds.
- Rejected: a second model call to name the chat (costs quota); editing the tools' chat files.
- Folder (project) headings keep their folder names.

## Changes
`chats/names.rs` (new), `chats/{mod,model,runs,next_prompt}.rs`, `providers/chat_guide.rs`, `lib.rs`,
`ChatNameDialog.tsx` (new), `ProjectsTree.tsx`, `App.tsx`, `nextPrompt.ts`, `api.ts`, `devMock.ts`,
`edit.svg` icon. Branch `feat/T-186-rename-and-name-chats`.

## Verification
Dev app, dark theme, test chats in a `-scratch` folder (all archived afterwards):
- A new chat named itself on Claude Code (Haiku), Codex and Antigravity; the tag didn't show, also
  after a reload, and a second turn didn't name it again.
- Rename from the row menu and from Archived; empty name, 200 characters, bad id, "Use original name";
  the chat header followed the new name.
- Not run: a plain (local or API) chat, as Ollama and FreeLLMAPI were off; a model switch after a
  rename in the app; narrow window.

Checks: typecheck, lint, Prettier, `cargo fmt`, clippy, `cargo test` (1131 passed on the last run; the timing test
`a_closed_client_closes_the_upstream_request` failed once and passed alone).

Review (Codex reviewer, GPT-6-Luna): one bug, a quoted title tag could rename a chat; fixed (the tag
must open the reply), naming re-tested on Claude Code, and the follow-up found nothing. Only chats
started from now on name themselves; old chats are left as they are.

After merging `main` (0.1.13, the reworked run loop): 1147 Rust tests and every other check passed,
a new chat named itself and was renamed in the dev app, and the reviewer found no regression.
Light theme checked in the browser mock: ![menu](../shots/T-186/menu.png) ![dialog](../shots/T-186/dialog.png)
