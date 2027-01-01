# T-207: The agent's messages move into the steps while a reply runs

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-28, **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
What the agent tells the owner during a reply showed full size, then shrank and moved into the list of steps and thoughts as soon as the next step began. The owner could not follow a running reply.

## Cause
`replyGroups.ts` treated the newest text as the answer and reclassified it as a progress text once anything followed it. `ReplyFold` then listed it with the thoughts and steps, and older replies closed that list.

## Decision
Mockup `brain/design/mockups/chat-messages-redesign.html`, approved by the owner on 2026-12-28.
- A reply shows in the order it came. Messages keep their place and size; the ones before the answer only dim once it is done.
- The work between two messages is one line that names files and commands (`WorkLine`), the same height running, done and closed.
- A switch in the chat's header shows Messages, Steps (default) or Everything, for every chat and after a restart.
- "Show only the answer" hides the rest of a finished reply. The Working row becomes the "Done in" row.
- A failed command stays visible under a closed line. Claude Code (also with local models), Codex and Antigravity all report it, live and in the saved history.
- Codex and Antigravity histories now keep what the live reply showed: every command of a call, what each Antigravity step worked on, thoughts and exit codes. Before, those vanished once the reply was saved. The added messages are not counted in a switched thread's saved positions (`Message.uncounted`), so older threads stay as they were.
- Rejected: each step's output, as the mockup showed. Central skips tool results because they can be huge; only the end of a failed command's output is kept (1,000 characters).
- Replaces the reply fold (T-097, T-116, T-119, T-167), "Jump to steps" and the thought under the Working row.
- Phone: it shows the same chat view, so it gets the new layout and the switch.

- **Slimmed down the same day** (mockup `brain/design/mockups/chat-messages-quieter.html`, approved by the owner). With real replies the lines were cluttered: the first mockup had only short sample commands, real ones are long scripts. The line is now a small grey "5 steps, 1 failed" under its message; the raw command, the check icon, the thinking time, the red row and the dimmed messages are gone. Opened steps read in the agent's own words, which Claude Code and Antigravity send with each command and Central dropped until now (`summary` on `ProviderEvent::ToolUse` and `Message`). Codex sends none, so its commands are shortened. This replaces the points above about naming files and commands, dimming and the failed row.
- **A step opens to the thought after it,** not to its command (owner, 2026-12-28: there is no point in seeing the command). A failed step also shows its output.
- Lesson: check a mockup of a list or a log with real data before asking for approval.

## Changes
Branch `feat/T-207-messages-stay-put`, PR [#179](https://github.com/Oralino/Central-Hub/pull/179), merged as `6fc0121`. Commits: `4b28914`, `d05d8b4`, `6bc41e4`, `c07eee4`, `e5dc813`, `391be8a`, `125b042`, `3bedcb0`, `ca55add`, `b41cfc5`, `e082e65`.
- New: `src/ui/WorkLine.tsx`, `src/chats/steps.ts` (the words for steps, from `ActivityTrail.tsx`), `src/chats/workView.ts`, `src/components/WorkingIndicator.tsx`, `src/components/chat/ChatViewControls.tsx`.
- Rewritten: `replyGroups.ts` (a reply is a list of parts in order), `ReplyView` in `ChatTranscript.tsx`, `useFollowEnd.ts`.
- Rust: `ProviderEvent::ToolFailed` and `Message.failed`, from the live output and the session files of Claude Code, Codex and Antigravity (`exit_failure` in `providers/mod.rs`; `codex.rs`, `agy_history.rs`, `codex_app_server.rs`, `antigravity_acp.rs`).
- Removed: `ReplyFold.tsx`, `foldSections.ts`, `foldPreference.ts`, `ActivityTrail.tsx`, their tests, the always-on `foldDecided` and `foldAnswered` options, the unused tool icons in `ChatTranscript.tsx`, and the header's "Running" badge (the Working row and the side panel show the time).

## Verification
- Dev app over the debug port, with a real Claude Code chat (Haiku 5.5) in a scratch folder, archived afterwards. A reply with three steps and messages between them, sampled every 30 ms from sending until after the history reload: no message moved or vanished. `ls ./missing-file` stayed visible as failed; the same command failing twice was marked twice. Scrolled up while text streamed: the view stayed and "Jump to latest" showed. The three views, the kept choice after a page reload, a narrow header (545px), Charcoal and light colours.
- Browser mock: the same measurement in a chat that switched models. It found a 20px jump when the model's name arrived, fixed by moving the name to the last row. "Show only the answer", the failed output and "Jump to latest" were clicked there.
- Checks: 248 frontend tests, 1223 Rust tests, typecheck, build, ESLint, Prettier, `cargo fmt --check`, clippy.
- Review by Gemini Hydrogen: six findings, five fixed, one rejected (an ended empty thought is always the newest part, so dropping it moves nothing).
- Codex (GPT-6-Luna), Antigravity (Gemini Neon) and a local model on Strata, through Claude Code and as a plain chat: live replies in a scratch folder, watched in the phone app (setup in [T-208](T-208-phone-chat-position.md)). Every message was sampled every 30 ms from sending until after the reply was saved: none moved. All three marked the failed command, live and saved.
- 30 saved Codex and Antigravity chats: Antigravity's now show 2,056 step details, 708 thoughts and 141 failed commands.
- Not tested: Ollama itself (it did not start on this PC), answering a live approval or question card.
- Steps opening to thoughts: clicked in the phone app and on the desktop, on the owner's own chat. Review by Gemini Hydrogen: one finding (a live thought without text yet), fixed with a unit test only.
- After slimming down: 240 frontend and 1224 Rust tests and all checks. The owner's own long chat looked at on the desktop and in the phone app, with a line and a step opened, and all three views. Live replies of Claude Code, Codex and Antigravity watched in the phone app to their end, sampled every 25 ms: no message moved.
