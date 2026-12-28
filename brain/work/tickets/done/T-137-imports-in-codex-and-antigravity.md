# T-137: Rules imported with @file don't reach Codex and Antigravity

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
When a project's `AGENTS.md` (or `GEMINI.md` for Antigravity) pulls in another file with a line like `@docs/rules.md`, Codex and Antigravity see only that line. The imported rules reach neither. The Rules row lists the file as loaded, with the size of the full text. Found while testing [T-136](T-136-near-identical-rule-files.md).

## Cause
The hub treated a file such as `AGENTS.md` as loaded by the CLI and sent nothing of it. Only Claude Code writes `@file` imports in. Codex and Antigravity see the bare line. Fixed on the way: Claude Code on Central API also writes imports in, and is now treated so.

## Decision
When Codex or Antigravity loads a rule file itself, the hub sends the files it imports as entries of their own, with nested imports written in. Left out: a file that is a rule file of its own, because it is loaded or sent already; a file outside the project; a missing file; and for subagents an import that only stands in a "main agent only" section. The Rules row now counts the text the CLI really has, and lists each import. Rejected: sending the whole file again, which would repeat its own text.

## Changes
Branch `fix/T-137-open-tickets`, PR #177 (`b911968`, `32fe489`).
- `src-tauri/src/rules/mod.rs` (`collect`, `imports_of`, `Loads::writes_imports_in`, deduplicating shared imports across native files and keeping non-verbatim display paths).
- `src-tauri/src/rules/tests.rs`.
- `src/components/ChatRulesRow.tsx` (index-qualified React key in `RulesList`).

## Verification
- Automated tests: `cargo test --lib rules` (44 passed, including `@file` imports for Codex & Antigravity, subagent main-only filtering, outside-project containment, and shared import deduplication without `\\?\` prefix), `npm test` (240 passed), `cargo clippy --all-targets -- -D warnings`, `npm run lint`, `npm run typecheck`, `npm run build`.
- Dev app (`npm run dev:debug` + `cdp.mjs`):
  - Scratch folder `t137-verify-scratch` with `AGENTS.md` and `GEMINI.md` importing `@docs/extra.md` (codeword `ORCHID-137-EXTRA`) and `@docs/main-only.md` (`ORCHID-137-MAIN`): live Codex (`gpt-6-luna`) and Antigravity (`gemini-4-carbon`) chats both returned `ORCHID-137-EXTRA`.
  - Scratch repo `t138-scratch` with `AGENTS.md` importing `@docs/rules.md` (`PELICAN-42`): live Antigravity build-job worker (`gemini-4-neon`) read and wrote `PELICAN-42` into `codeword.txt`.
  - Live Antigravity chat subagent (`codex-qa-2` on Gemini Hydrogen, `hub-b505313a5645`) in `t137-verify-scratch` with `<!-- main agent only -->` guarding `@docs/main-only.md`: `list_chat_subagents` showed `docs/extra.md` (`sent`, non-verbatim path) and excluded `docs/main-only.md`, and the subagent returned only `ORCHID-137-EXTRA` without seeing `ORCHID-137-MAIN`.
  - `get_chat_rules` returned each imported file once (`state: "sent"`) with non-verbatim path and accurate token counts, with zero React duplicate-key console errors in `ChatRulesRow`.
- Independent review (`codex-qa-2` on Gemini Hydrogen): no findings; QA searches clean.
