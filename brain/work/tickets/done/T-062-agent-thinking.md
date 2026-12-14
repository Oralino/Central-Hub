# T-062: Show the agent's thinking in chats

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
Chats showed nothing while a model reasoned before replying, and the reasoning was dropped. The owner asked to see what each agent is thinking, as a "Thought for 12s" block, closed by default and streaming live (mockup approved 2026-12-12).

## Decision
- New provider event `thinking_delta`. Read from Claude Code's stream (`thinking_delta`), the Anthropic API (`thinking_delta`), Ollama's `/api/chat` (`message.thinking`) and OpenAI-compatible servers (`reasoning_content` or `reasoning`). Never added to the reply text.
- Current Claude models stream thinking with empty text unless summaries are asked for. Claude Code chats run with `--settings {"showThinkingSummaries":true}` (that process only; the owner's settings files are untouched). Anthropic API chats ask for `thinking: {type: "adaptive", display: "summarized"}` only on models that always think (Opus 5.x, Sonnet 5.x, Haiku 5.x, Fable, Mythos), so billing doesn't change; older models are left alone.
- History: Claude Code transcripts give a `Thinking` message per non-empty thinking block, timed from the gap to the line before it. Hub chats keep `thinking` and `thoughtSeconds` on the reply's stored message, so model history and turn counts are unchanged and older files still read.
- Thread segment coordinates (`start_index`, `left_at_count`) don't count `Thinking` messages, so threads saved before this change keep their place. Handoffs and model history take only user and assistant text.
- UI: new kit component `Thought` (COMPONENTS.md). Jobs' live log ignores thinking for now.
- Rejected: a new stored role for Hub chats (older app versions couldn't read the file, and every history builder would need to skip it).

## Changes
Branch `feat/T-062-agent-thinking`.
- Rust: `providers/mod.rs` (`ThinkingDelta`), `claude_cli.rs`, `anthropic_api.rs`, `ollama.rs`, `openai.rs`, `chats/model.rs` (`Role::Thinking`, `thought_seconds`), `chats/claude.rs`, `chats/hub.rs`, `chats/runs.rs`, `chats/mod.rs`.
- UI: `src/ui/Thought.tsx`, `src/chats/liveRuns.ts`, `src/components/ChatView.tsx`, `src/chats/api.ts`, `src/jobs/api.ts`, `formatElapsed` moved to `src/lib/format.ts`, dev mock.
- Docs: DESIGN.md (Continued chat, Thinking), COMPONENTS.md (Thought).

## Verification
- New tests: Claude Code, API, Ollama and OpenAI-compatible parsing; transcript thinking with times and empty blocks dropped; segment coordinates; Hub chat round trip and an old file.
- `cargo test --lib`: 322 passed; the 10 that fail on Linux fail the same way on `main` (Windows-only). `cargo fmt --check` and clippy clean for the changed files. `npm run typecheck`, `lint`, `format:check` pass.
- Dev UI (mock): live, closed and open states; screenshots in `shots/T-062/`.
- Not yet checked on Windows with a real Claude Code run.
