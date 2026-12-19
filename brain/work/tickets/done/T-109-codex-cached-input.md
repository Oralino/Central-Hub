# T-109: Codex usage counts cached input twice

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-15
- **GitHub Issue:** -

## Summary
Every Codex run (job workers and, since T-108, chats) recorded cached input twice in the usage ledger: once inside input tokens and again as cache reads. The Usage tab showed inflated Codex input tokens. Found while checking Codex chat usage for [T-108](T-108-codex-chats.md).

## Cause
Codex's `turn.completed` usage counts cached input inside `input_tokens`. `CodexParser` (`src-tauri/src/providers/openai.rs`) passed `input_tokens` and `cached_input_tokens` through as they were, while the ledger's convention (as for Claude) is that input excludes cache reads.

## Decision
`CodexParser` takes cached input out of input when it reports usage, so job workers and chats both follow the ledger's convention. Billing is plan for Codex, so no dollar cost was affected. Rows already in the ledger are left as they are.

## Changes
- Merged in PR #103 (2026-12-15).
`src-tauri/src/providers/openai.rs` (`CodexParser` usage and its fixture test). Branch `feat/T-108-codex-chats`, together with T-108. Not committed yet.

## Verification
Unit test: the parser fixture (input 100, cached 40) now reports input 60; a resumed reply's test splits 58,401 / 54,950 / 917 with a baseline into 476 / 15,291 / 5. Dev app, real Codex chat reply: ledger row 21 input, 15,764 cached, 5 output, matching the session file (before: input included the cached tokens). Nothing else reads Codex usage expecting cache inside input (quota, limits and meter have no Codex-specific code). Job workers use the same parser; a worker run was not run in the dev app. 815 Rust tests, clippy clean.
