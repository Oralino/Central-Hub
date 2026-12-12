# T-048: Task list box in chats

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-12
- **Renumbered:** opened as T-045; renumbered 2026-12-11 (kept in order after T-046 and T-047).
- **GitHub Issue:** -

## Summary
The owner wants the task list Claude Code shows while it works (a pinned checklist of steps with their status) inside Central Hub's chats.

## Decision
Owner approved the mockup on 2026-12-11:
- A "Tasks" box pinned between the chat and the composer while a reply runs: done steps ticked and struck through, the current one with a spinning ring, pending ones dashed, and an "N of M" count. Collapsible.
- When the reply ends it folds to one line ("5 of 5 done"), opens on click, and hides once the next message is sent.
- Source: headless Claude Code builds its list with `TaskCreate` (`subject`) and `TaskUpdate` (`taskId`, `status`); these already reach the hub as `ToolUse` events, so the list is rebuilt live and from the session JSONL when a chat is reopened. Checked in the owner's sessions: `TaskCreate` / `TaskUpdate` / `TaskList` are the names in use.
- Antigravity (owner asked 2026-12-11): its agent keeps a step list with `update_steps` (`steps`: `[{title, status}]`, the whole list each call, often as a JSON string). Read live from the `agy` stream and, on open, from the conversation's own logs (`~/.gemini/antigravity-cli/brain/<id>/` or `~/.gemini/antigravity/brain/<id>/.system_generated/logs/chunks/transcript/*.jsonl`).
- Local models: Ollama and Strata on the Claude Code engine run through the same Claude Code parser, so they get the box whenever the model calls `TaskCreate` / `TaskUpdate`. Plain chats are plain chat with no tools, so they have no steps to list; not changed.

- Rule chosen while building: a `TaskCreate` after every shown task is completed starts a fresh list (a new plan); ids keep counting. On opening a chat, the saved list shows only while some step is unfinished, so an old finished plan doesn't reappear.
- Found live (2026-12-11): headless `claude -p` (2.1.334) leaves `TaskCreate` / `TaskUpdate` / `TaskList` out of its default tools, so hub-run Claude Code chats had no task tools. `--tools` replaces the whole default set ("default" can't be combined with names), so the hub reads the default list once per session from a throwaway run's `system/init` (closed local port, dummy token, no session file, stopped right after init) and passes that list plus the task tools to chat runs (`claude_cli::probe_default_tools`, `chat_tools_arg`, `add_chat_tools`). Build-job workers keep Claude Code's default. Owner approved turning them on. After review: the probe is isolated (`--setting-sources ""`, `--strict-mcp-config`, provider switches and OAuth token removed), takes about 0.4 s, and a failed read is retried at most once a minute; the MCP resource tools it can't see are added by name.
- Task nudge (owner asked 2026-12-12): with the task tools, hub chats get `--append-system-prompt` asking the model to plan work of three or more steps with TaskCreate and keep statuses current with TaskUpdate (`claude_cli::TASK_NUDGE`). It is part of the instructions, not a message, so it shows in no transcript, session file or handoff; it is visible in the `claude.exe` command line. Live with the local qwen (Ollama): the flag reaches the process and the relay keeps it in the joined system prompt, but qwen did not start lists unprompted, even with firmer wording (kept gentle, so Claude models aren't pushed into lists for small jobs). Live on Haiku 5.5 (2026-12-12): a quick read-and-count job got no list (as the nudge says); a small coding job (script, tests, run, fix) got no TaskCreate either: Haiku reported its plan through `mcp__team-progress__progress` instead, because hub chats load the owner's global CLAUDE.md, whose "Progress band" rule sends plans to that tool.
- Team-progress calls (owner asked 2026-12-12): the box also reads the team-progress plugin's `progress` tool (`title`, `tasks`, `done`, `finished`; omitted fields keep their value, a new title starts a fresh plan). Tasks before `done` are completed, the next is in progress, all are completed on `finished`. Read live and from saved sessions, like `TaskCreate`. The plan shows what the agent last reported: Haiku sometimes ends a reply without a final `finished` call, so a plan is now marked finished when a reply ends normally (live on a successful result; in saved sessions at a new prompt or a final `end_turn`). TaskCreate lists are left as they are, since they span turns. Haiku's three saved plans now read as complete; `cargo test` 318 passed.

## Changes
- `src-tauri/src/providers/tasks.rs` (new; later `apply_progress` for team-progress calls): `PlanTask`, `TaskBoard` (replays `TaskCreate` / `TaskUpdate`, `from_session` reads a session JSONL, main agent only), `claude_session_path`; tests.
- `providers/mod.rs`: `ProviderEvent::Tasks`. `providers/claude_cli.rs`: `Parser` holds a `TaskBoard` (`with_tasks`) and emits `Tasks` when a call changes it. `chats/runs.rs` `plan_run`: seeds a resumed run's board from its session file so ids line up.
- `chats/model.rs`, `chats/mod.rs`: `Transcript::tasks` for Claude Code chats (plain and stitched).
- Antigravity: `providers/tasks.rs` `apply_steps` and `from_agy_logs`; `providers/antigravity.rs` `Parser` emits `Tasks` on `update_steps` (every update of that step is read, the tool line still shows once); `chats/mod.rs` `agy_tasks` fills `Transcript::tasks` for Antigravity chats (plain and stitched).
- `src/chats/api.ts` (`PlanTask`, `tasks` event, `Transcript.tasks`), `liveRuns.ts` (`LiveChat.tasks`, reset to null on send), `src/components/ChatTasks.tsx` (new box), `ChatView.tsx` (renders it above the composer), `devMock.ts` (a prompt with "plan" works through a mock list).
- Merged via [PR #29](https://github.com/Oralino/Central-Hub/pull/29): `9edcbe5` (`feat: switch models with handoff, queued Strata send, chat tasks, and full-access mode (T-046, T-047, T-048, T-049)`), merge commit `2405f90`.

### Review (2026-12-11)
`code-reviewer`: no problems in other `ProviderEvent` consumers, `agy_tasks` path safety or the shown-list rules. Fixed: a resumed run whose session file isn't at the encoded-folder path (long or non-ASCII folders) is now found by id across `~/.claude/projects/*/` (`find_claude_session`). Left as is: `from_session` and `from_agy_logs` read the whole file on each transcript load and resumed send (a cheap line filter skips most lines); cache by mtime if large sessions feel slow.

- Review of the lifecycle and tool changes (2026-12-11): fixed probe isolation, a Strata Stop whose cleanup failed now shows "Strata didn't stop it" instead of Stopped, the cancel is checked on every pass (a chatty step can't hide it), the Strata window is recorded at Ready and forgotten on stop, a failed probe is retried, and the Ollama window comes from what `/api/ps` reports it running at.

## Verification
- `cargo fmt`, clippy, `cargo test` (314 passed, 0 failed, 5 ignored, with Antigravity step and log tests); `typecheck`, `lint` pass.
- Running Tauri app: three real Antigravity chats return their `update_steps` lists from their logs (for example "Push branch and open PR", "Watch CI and rebuild locally", ...); a chat with no steps returns none.
- Dev mock: a "plan" prompt shows the box open and ticking through while it runs (`../shots/T-048/a-running.jpg`), folds to "4 of 4 done" when it ends (`b-folded.jpg`), opens on click (`c-opened.jpg`), and hides when the next message is sent.
- Running Tauri app: `load_transcript` on a real session that used `TaskCreate` returns its list; a session without task calls returns none.
- Live (2026-12-11): a Claude Code chat on the local qwen model (Ollama) created three tasks; the box went 0 of 3, 1 of 3, then folded to "3 of 3 done" (`../shots/T-048/d-live-claude-code-local.png`); re-checked after the review fixes (0 of 2, 1 of 2, "2 of 2 done"), no probe process left behind. Antigravity not seen live (Gemini 5-hour quota at 0%).
- Team-progress (2026-12-12): Haiku's saved session returns its plan (2 completed, 1 in progress); live, a Haiku coding job drove the box 0 of 3, 1 of 3, 2 of 3 (`../shots/T-048/e-live-haiku-team-progress.png`). `cargo test` 317 passed.
- Follow-up review & live Antigravity check (2026-12-12):
  - `code-reviewer` on `tasks.rs` and `claude_cli.rs`: no issues in `claude_cli.rs`; fixed `TaskBoard::from_session` in `tasks.rs` to skip `isSidechain: true` lines before user-prompt / `stop_reason` tracking and reset `turn_ended` on non-sidechain user prompts (+ unit test).
  - Live Tauri dev app (`t034-probe`, CDP): Antigravity `gemini-4-neon` drove the Tasks box live via `update_steps` (`0 of 3 → 1 of 3 → 3 of 3 done`, `../shots/T-048/f-live-antigravity.png`). Unprompted Claude `TaskCreate` skipped (Claude Code 5h quota at 0%).
  - `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (319 passed, 0 failed, 5 ignored).
