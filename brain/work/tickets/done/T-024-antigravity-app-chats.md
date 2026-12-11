# T-024: Read Antigravity chat history and continue app chats

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
Antigravity chats show "Earlier messages of this chat stay in Antigravity; the hub can't read them." Chats started in the Antigravity app can't be continued from the hub.

## Decision
- History: each chat is a SQLite file (`~/.gemini/antigravity{,-cli}/conversations/<id>.db`); table `steps` holds one protobuf `step_payload` per step. The app and the CLI use the same format. Decoded without a schema (wire format only), mapped by step type (found 2026-12-11 across all chats on this PC): 14 user input, text at field 19.2; 15 agent response, text at 20.1; 132 tool step, tool name at 5.4.2; 101 system/subagent messages, 17 errors and 23 are left out. Read-only.
- Continue an app chat: on the owner's click, after a confirm, the hub copies the app's file into the CLI's `conversations` folder under the same id with SQLite `VACUUM INTO` (a consistent snapshot even while Antigravity has it open). The original is never touched and an existing CLI file is never overwritten. Then `agy --conversation <id>` continues it with full history. Tested 2026-12-11 with the owner's OK on the old app chat "Testing Text Visibility Perception" (be79849d…): the CLI resumed at step 4, replied, and the app's file hash was unchanged.
- The copy and the app's original then diverge; the hub shows and continues the CLI copy.
- Rejected: ACP `session/load` (lists and loads only the CLI's own chats); a new chat seeded with pasted history (loses the real chat, costs more tokens).

## Changes
- `src-tauri/src/chats/agy_history.rs` (new): the decoder. `chats/mod.rs`: transcript wiring (CLI copy preferred), `copy_app_chat` and the `copy_antigravity_chat` command. `extensions/roots.rs`: `agy_app_conversation`. `chats/model.rs`, `runs.rs`: comments and the app-chat message. `lib.rs`: command registered.
- `src/components/ChatView.tsx`: Continue-a-copy note, confirm dialog; live Antigravity replies are dropped once the reloaded history ends with the reply. `src/chats/api.ts`, `devMock.ts`.
- Branch `feat/T-022-sidebar-quota-antigravity`.

## Verification
- Unit tests in `chats/tests.rs`: step mapping (user, reply join, tool, skipped types), keeping the newest 300, cut and malformed payloads, copy makes a chat continuable, the app's file is byte-identical afterwards, an existing CLI file is never overwritten, no temp file left, bad ids refused.
- Ignored test `real_agy_history` on the owner's 40 conversation files: no errors, 14 ms at most per file (release).
- Code review (2026-12-11) fixes: unique temp name plus a process-wide lock, and publish with a hard link (fails if the target exists) instead of a rename that replaces on Windows; the copy result only updates the chat still on screen.
- Dev UI (mock): app chat shows its history, the note and the button; the dialog copies and the composer appears.
- Not yet checked in the packaged app on a real app chat through the button (the manual copy test above covered `agy` itself).
- Owner tested it in the running dev app on 2026-12-11. Screenshots: [T-022-031-shots](T-022-031-shots/).
