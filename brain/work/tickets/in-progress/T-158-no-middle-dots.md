# T-158: Remove the middle dot from the rest of the app

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-24 · **Closed:** -
- **GitHub Issue:** -

## Summary
The owner doesn't want the middle dot (U+00B7) as a separator anywhere in the app. The rule is in [UI-RULES.md](../../../design/UI-RULES.md), Copy. T-157 cleaned `src/usage` and `src/home`, T-159 `src/extensions`, T-160 `src/roster` and `src/strata`; about 240 uses remain in `src`, most in ChatView, SettingsView, AgentModal, ProjectsTree and SubagentParts. Some are code comments, which may stay. The Rust core also builds such text for the UI in `chats/mod.rs` (context reset, model switch), `subagents/mod.rs` and `subagents/quota.rs`.

## Decision
Replace each by meaning (comma, brackets, colon, a sentence or a new line), not with one find and replace. First check that no code splits text on the dot. Update the tests that expect it (`tests/chats`, `tests/lib`, `tests/roster`, `tests/settings`) and DESIGN.md's examples. When done, widen the ESLint rule from those folders to all of `src`.

## Changes
None yet.

## Verification
None yet.
