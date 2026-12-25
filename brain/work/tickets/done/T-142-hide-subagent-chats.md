# T-142: Keep subagent chats out of the Projects list

- **Type:** change
- **Status:** done
- **Dates:** opened 2026-12-22, closed 2026-12-22
- **Branch:** `feat/T-141-subagent-local-models`, PR https://github.com/Oralino/Central-Hub/pull/133 (with T-141)

## Summary
Every subagent's session showed as a chat under its project in the sidebar.

## Decision (owner, 2026-12-22)
A subagent shows only in the chat that started it and in Activity; it stays readable there. The cards and the Activity row only held the running reply's subagents, so Activity now also lists the chat's earlier ones from their saved logs (the newest 200 are kept). Cards under a reply are unchanged. This reverses the 2026-12-20 decision (T-130). Central leaves these sessions out of the sidebar, Archived, Home's recent chats and Ctrl+K search. The session files are kept, so other tools' own lists (the Antigravity app) still show them.

## Changes
`chats/mod.rs` (`without_subagents`) and its test, `chats/stats.rs` (`list_chat_subagents`), `subagents/mod.rs` (`row`), `SubagentsRow.tsx`, `chats/api.ts`, ARCHITECTURE.

## Verification
Dev app over the debug port:
- None of 247 listed chats, no archived chat and no search hit was a subagent session.
- A chat's Activity row listed its finished subagents after a restart and opened one with its conversation.
- Listing and Activity checked again after the review fixes.

Checks: format, typecheck, lint, clippy clean; 1,081 Rust tests pass.

Review: Gemini Hydrogen through Central; three findings, two fixed and checked in a follow-up, one not applicable (the row shows no merge state).

Not tested: Ctrl+K and Home by clicking (their data was checked), a chat with a model switch, light theme (no visual change to the row).

## Closed
Merged in [PR 133](https://github.com/Oralino/Central-Hub/pull/133). Commits:
- `876515a` feat: keep subagent chats out of the sidebar and list past ones in Activity (T-142)
