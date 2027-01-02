# T-231: One copy of the model code

- **Type:** change, with two bug fixes
- **Status:** in progress
- **Opened:** 2027-01-02 · **Closed:** -
- **GitHub Issue:** -

## Summary
The owner asked whether the code that connects models to Central is duplicated, to make the code base smaller. It was, in four places. One of the copies had drifted into a bug: after switching a Claude Code chat to a local or API model in the same session, Auto mode was passed on to Claude Code.

## Cause
- **Auto on a local model:** Claude Code's own Auto mode only works with Claude models (T-209). New chats and plain replies turn it into Accept edits; the model switch had its own copy of the setup without that step. Reproduced in the dev app: `claude.exe` ran with `--permission-mode auto --model llama3.1-8b-64k:latest`.
- **Stop shown as a failure:** found while testing. Ollama answers a closed connection with the error "context canceled", which could end a stopped plain chat as failed. Older than this ticket.

## Decision
- **Resume setup:** `plan_resume` serves plain replies and switches, for all four CLIs; both kinds of in-session switch share `resume_session`.
- **Plain chats:** one HTTP driver, `providers/api_stream.rs`. Central API and Strata are settings of the OpenAI provider instead of providers of their own. After Stop, whatever still arrives is ignored.
- **Removed, as only tests used it:** OpenAI's Responses mode, three `harness_a_command` functions, `StrataHarness`, two Claude Code command builders.
- **Names:** one table in Rust (`ProviderKind`) and one in the UI (`src/lib/providers.ts`).
- **Kept apart:** the parsers of Claude Code, Codex, Antigravity, Grok, Anthropic, OpenAI and Ollama. Each reads another format, so one parser for all would be harder to follow.
- **Left for later, not worth the risk now:** the small local servers (approvals, subagents, job tools, Ollama relay), the Claude and Gemini web pages, the small chat files. About 300 to 400 lines together; the servers guard what agents may do.

Other changes in behaviour:
- A switch in a Claude Code chat whose folder is gone is refused, like a plain reply, instead of trying from the home folder.
- "OpenAI" and "OpenAI $" now read "OpenAI API" and "OpenAI API $".
- Errors in Central API and Strata chats name them, not "OpenAI API".

## Changes
Branch `fix/T-231-merge-model-code`. Code and tests: 1,145 lines added, 2,163 removed (1,018 fewer).

Phone: no new command or screen, so no new phone decision.

## Verification
- **Checks:** `cargo test` (1,340 passed), clippy, `cargo fmt --check`, typecheck, lint, Prettier, UI tests (317 passed), `vite build`.
- **Dev app, Auto mode:** the same switch to Ollama before and after: `--permission-mode auto`, then `acceptEdits`. Also `acceptEdits` when switching to a plain Ollama chat and back to the earlier Claude Code session.
- **Dev app, plain Ollama chat:** new chat, reply that knows the history, Stop (ended as failed before the fix; of three tries after it two ended as cancelled, and one reply had finished before Stop). The chats and their names were still there after a restart.
- **Dev app, Strata** (qwen4-35b-a3b-ud-iq4_xs, 64k): plain chat (new, reply that knows the history, Stop ends as cancelled); a new Claude Code chat in Auto (ran as `acceptEdits`, wrote a file); Haiku chats switched to Strata in Auto with full history (`acceptEdits`, history known). One switch was refused once, right after a reply, and its error text wasn't recorded. It didn't come back in 8 more switches, so its cause is unknown.
- **Screens:** opened pictures of Roster, the member form, Usage, a chat and the build job dialog. `align`: nothing off; two "check" notes on parts this ticket didn't change (indented rows in Extensions, "Build job options").
- **Review:** a Gemini Hydrogen reviewer in three passes by file group and a follow-up on the Stop fix. No bugs; two of its small suggestions were taken.
- **Not tested live:** OpenAI, Grok API and Central API chats (no key or server connected) and a paid Anthropic reply; those run against local test servers in `cargo test`. Codex, Antigravity and Grok switches, light theme and a narrow window were not tried either.
