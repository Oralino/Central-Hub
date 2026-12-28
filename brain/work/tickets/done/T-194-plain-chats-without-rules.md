# T-194: Plain chats don't get the rule files

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-27, **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
"Say hello" in a plain chat used about 6,000 tokens, on every message. Groq's free tier allows 8,000 a minute.

## Cause
Shared rules (T-133) put the owner's whole global rule file, and the project's, into a plain chat's system message. Measured on Google and Groq: 10 and 80 tokens for the message alone, 346 and 410 with Central's own instructions, 6,147 and 5,951 with the global rules.

## Decision
Owner, 2026-12-27: plain chats don't get the rules. The engine decides, for local and API models alike: Claude Code or Codex tools bring the rules, Text only is just the conversation. Changes T-133's "global rules apply to all agents" for plain chats only; the tool loop, build jobs, CLI chats and subagents are unchanged. Neither linked files, typed rules nor project files are sent.

## Changes
Branch `feat/T-193-routers`. `chats/runs.rs` (`plain_provider`), `rules/deliver.rs` (`plain_system` removed), `rules/mod.rs` (`get_chat_rules`: no Rules row for a plain chat), `RulesSettings.tsx` text.

Merged in PR #173, kept in #176. Commits:
- `5d6beee` fix: leave the rule files out of plain chats (T-194)

## Verification
- **Dev app, real Google and Groq keys:** "Say hello" as Text only: 366 tokens on Google (was 6,250) and 639 on Groq; a second message 378; no Rules row. The same with Claude Code tools still has its rules. That chat switched to Text only with full history: it remembered its answer, 401 tokens. Settings > Rules text. Test chats archived.
- **Checks:** fmt, clippy, cargo test (1265), typecheck, lint, format, build, npm test (244).
- **Review:** one reviewer (Gemini): no bugs, one outdated comment, fixed.
- **Not tested:** a plain chat on Ollama, Strata or a paid API (the same code builds their system message).
