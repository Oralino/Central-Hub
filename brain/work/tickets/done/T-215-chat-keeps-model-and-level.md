# T-215: A chat forgets its model and thinking level after the first reply

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-31 · **Closed:** 2026-12-31
- **GitHub Issue:** -

## Summary
Start a chat on Opus 5.6 (High): the button changes to `opus`, without the level, while the first reply runs. Picking High again makes the next message start a new session with a handoff. After that the button is right.

## Cause
Four gaps, all about a chat that never switched models:
- The level was kept nowhere. `Transcript.effort` came only from a switched thread's segment.
- A reply was started with `claude --resume <id>` and no `--effort`. Claude Code keeps the model of a resumed session, but not the level (checked with 2.1.358: a `low` chat resumed on `medium`). So replies after the first really ran on the owner's default level, also in switched chats whose button still said High. The session files of this project show it: most go from `high` to `medium` after the first reply.
- During the first reply the button showed the model's id (`opus`), because the history isn't read yet.
- Picking the level again counts as a model switch, and a switch carries the chat over with a handoff. That was the "reset".

One more case: a chat stopped or failed before its first reply began has no model in its file, so it went on with Claude Code's default model (a Haiku chat resumed on Opus).

## Decision
- **The session file is the source for the level.** Claude Code writes `effort` on every reply line, and Codex in `turn_context`. This also works for chats made before the fix. Order: the switched segment's level, the file's last one, what was picked. `ChatsState::effort_of` is used for the button and for the reply, so they agree.
- **`chat-picks.json`** keeps a new Claude Code chat's model and level for the case above. Rejected: making it the main source, since a chat continued in a terminal would then be shown wrong.
- **Every Claude Code reply gets `--effort`**; `--model` only when the file names none.
- **Picking what the chat already runs on is not a switch.** A real change of level still is one, with the "Carry this chat over as" choice (T-046).
- **A sent switch stays on the button** (`sentSwitch`) until the chat's own data names it. Before, the button went back to the old level while the new session started, or for the whole reply on an in-place "Full history" switch.
- **Codex had the same bug.** Central named the model on every reply but no level, and Codex then ran on the model's default. Its replies now get the last level found in the chat's file. The button also shows Codex's model by name after the reply, not by id (`GPT-6-Luna`, not `gpt-6-luna`).
- Antigravity already read both from its own file (T-110, T-112).

Limit: a chat that already lost its level shows the level it really ran at last. Pick the level once to put it back.

**Phone:** no new command or screen; the phone uses the same chat view.

## Changes
Branch `fix/T-215-keep-model-and-steers` (with T-216 and T-217), PR [#186](https://github.com/Oralino/Central-Hub/pull/186), merged as `69062f1`. Commits: `dc8a885`, `1fa0dc3`.
- `src-tauri/src/chats/picks.rs` (new), `mod.rs` (`effort_of`, `picked_model`), `claude.rs` and `codex.rs` (`last_effort`), `runs.rs`, `handoff.rs`, `providers/claude_cli.rs` (`keep_choice`), `providers/mod.rs` (`Effort::from_word`)
- `src/components/ChatView.tsx`, `modelControlProps.ts`, `src/chats/liveRuns.ts`, `api.ts`

## Verification
Dev app over the debug port, Claude Code 2.1.358, Haiku on Low (the default is Medium, so a lost level shows), in `~/central-scratch/t215-scratch`. The level of each reply was read from the session files:
- New chat: the button says "Haiku 5.5 (Low)" during and after the first reply. The next two replies ran on `low` in the same session.
- Picking the same model again, and High then back to Low: the next message stayed in the same session.
- Low to High with a handoff: a new session on `high`, and the reply after it was on `high` too.
- Back to Low, and an in-place switch to High with Full history: the button showed the new level all the way.
- Chat reopened after a reload: level still there.
- New chat stopped before its first reply, then continued: Haiku on `low`, from `chat-picks.json`.

Other providers and the phone (same dev app, Low everywhere):
- **Codex** (GPT-6-Luna): the second turn had no level in Codex's own file before the fix; after it, the next reply recorded `low`. The button keeps the name and level.
- **Antigravity** (Gemini Neon): the button keeps "Gemini Neon (Low)" over two replies.
- **Local model**: Antigravity to `llama3.1-8b-64k` on Ollama (Claude Code engine), a second reply there, then to Haiku on Low: the button was right during and after each switch, and Haiku ran on `low`.
- **Phone view** at 390 x 844 in headless Chrome, through a test bridge to the dev app (the installed Central holds the phone port): new chat, steer, second message and reload, all replies on `low`.

Checks: `cargo test` 1292 passed, `npm test` 280 passed; clippy, `cargo fmt --check`, typecheck, lint, format check and build pass. Review and QA searches by Gemini Hydrogen, with two follow-ups on the later changes: no findings.

Not tested: a real phone and the phone server itself (not changed), Strata, a Hub (plain) chat, light theme. Codex has no "max", so Max is sent as Extra high (as before) and shows as that after the reply.
