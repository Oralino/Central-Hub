# T-161: A calmer Jobs tab

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-24, **Closed:** 2026-12-24
- **GitHub Issue:** -

## Summary
Redesign the Jobs tab in the style of Usage (T-157), Extensions (T-159) and Roster (T-160). Today a job list, four stat cards, a timeline, a task board, an agents panel, a live log and a terminals dock share one screen and repeat the same facts. A cancelled job with one task says "Cancelled" four times in red, lists seven agents that never worked and shows an empty terminal.

## Research
- One row per agent with its task, state and whether it waits for you, with output only when a row is opened: [Parallel agents need a dashboard, not chat](https://dev.to/tl77/parallel-agents-need-a-dashboard-not-chat-4ic3).
- CircleCI's users complained that a waiting run looked the same as a running one, that duration was gone from the row, that the order of jobs kept changing and that logs jumped while reading. They liked the failed job opening by itself: [New pipeline view feedback](https://discuss.circleci.com/t/new-pipeline-view-feedback/54483).
- Read an agent's output first, then its changes, then the checks: [GitHub on mission control](https://github.blog/ai-and-ml/github-copilot/how-to-orchestrate-agents-using-mission-control/).

## Decision
Approved by the owner on 2026-12-24 from the interactive mockup [jobs-redesign.html](../../../design/mockups/jobs-redesign.html).
- **The list is its own page**, and a job opens over the full width with a way back.
- **Answer first**, with the one thing to do: the review and QA prompts become part of it instead of a box below it.
- **The tasks stay a board** (owner, 2026-12-24; the first version of the mockup had rows): Next, Working, Checking and Done, with Needs you, Failed and Cancelled only when they hold a card. Columns sit between hairlines instead of in boxes. A job that has ended drops its empty columns.
- **A card opens under the board to its agent's output**, with Take over, Stop agent, Changes and Files. This replaces the agents panel and the terminals dock.
- **Three views:** Tasks, Activity (timeline and everyone's output) and Review.
- **Cancelled is grey**, since it was the owner's choice. Red is only for failures.
- **New:** Cancel job and Stop agent ask first, because uncommitted work is lost.
- **Output per task, not per agent:** log lines now carry their task's id. An agent works on several tasks, and the old dock mixed them.
- **A shell closes only when its task stops being held.** That is now checked for every job, also when it isn't on screen.
- **Shared `Answer`** (`src/ui/`) instead of a fourth copy, and no middle dots in `src/jobs` and `src/review` (T-158).
- Dropped: the agents' mascots in Jobs, an agent's peak memory after it ended, and the output's own xterm (plain text is lighter and can be selected).
- **Review view** (second mockup in the same file, approved 2026-12-24; the owner asked to keep some of today's look): answer first, the five-cell strip, one section at a time, comments as cards and checks in frames. One column was chosen over today's side cards. Dropped: the verdict, writer and "locked" cards, which repeated the strip and the answer, and Abandon job, which is the same command as Cancel job.
- **"Override verdict" is now "Accept anyway"**, "Send back to worker" is "Send back to the agent".
- **Finish job shows whenever only that is left.** The core sets no prompt after a passed QA run, and keeps the QA prompt when the owner accepts the work, so Tasks said "Nothing needs you" or stayed on "QA failed".

- **Messages to an agent name the branch of the waiting work.** "Send instructions" sent the agent to the job branch, where the work under review isn't. The window shows the whole text before it is sent.
- **A failed GitHub check goes to a new chat**, because a finished job has no agent left.
- **A busy button takes no clicks**, in `Button` itself instead of in every dialog: it only showed a spinner, so a second click could send twice.
- **One steady line announces the answer** (`Announcer`): a live title was lost when the view changed the component around it.

## Changes
Branch `feat/T-161-jobs-redesign`, made from `feat/T-160-roster-redesign` (merged since, PR #152). PR [#153](https://github.com/Oralino/Central-Hub/pull/153).
- Commits: `edf8465` fix: messages to an agent name the branch of the waiting work, and GitHub logs are readable; `c390a55` feat: a calmer Jobs tab and Review view; `8dfba89` docs: Jobs and Review mockup, design notes and tickets.
- `src-tauri/src/`: `waiting_branch` (`orchestrator/review.rs`), `diff_comments_message` and `readable_log` (`github/mod.rs`), with tests.
- `src/review/messages.ts` and `src/jobs/currentTasks.ts`, each with a test; `openChatWith` in `src/claudeweb/seed.ts`, heard by `App`.
- `src/jobs/`: `JobsView`, `JobList`, `TaskBoard`, `JobTimeline` and `LiveLog` rewritten; new `JobAnswer`, `TaskPanel`, `HeldShell`, `JobActivity`; `JobMetrics`, `AgentPanel`, `TerminalsDock`, `DockResizer`, `useDockLayout`, `dockFormat` and `dockTerminals` removed.
- `src/review/`: `GateBanner` renders as the job's answer; `ReviewTab` rewritten; new `ReviewAnswer`, `PullRequest`, `CommentsSection`, `CheckList`; `VerdictCard` removed; middle dots removed.
- `src/artifacts/`: `DiffArtifact` jumps to a comment's line and says when nothing is merged yet; middle dots removed (T-158).
- `src/lib/useFillHeight.ts`, shared by Activity and Review.
- `src/ui/`: new `Announcer`, `Button` ignores clicks while busy, `Dialog` `bodyDescribes`, `Answer` (used by Usage, Extensions, Roster and Jobs), `GatePrompt` built on it, `ProviderLogo` can name its provider.
- `TaskStrip` is grey except for running, blocked and failed tasks, also on Home.
- Docs: DESIGN.md, COMPONENTS.md, ARCHITECTURE.md.

## Verification
- **Dev app with the real jobs**, every write command answered by a stand-in so nothing reached the core: the list, the three ended jobs (one of them in all three views) and a made-up live job. Take over opened a real PowerShell in the task's folder with the keyboard in it, it survived switching views, and Hand back closed it. Cancel job worked. Forced errors for take over, stop and cancel show beside what was clicked and not on another job.
- **Browser mock**: all review and QA states, blocked tasks (permission with retry, approval, round limit), failed, finished and running jobs; arrows, Enter, Esc (also in the shell and in dialogs) and where focus goes; 2752, 1280, 900 (light) and 700 px wide without sideways scrolling.
- Typecheck, ESLint, Prettier, frontend build, `cargo fmt`, clippy and the 173 unit tests pass. Rust tests: 1116 pass; one, in `subagents`, fails about 1 time in 40 for a reason older than this branch (fixed in T-164).
- **Real jobs in the dev app** (owner's request), in a scratch folder with Haiku writers, a Sonnet lead and a Codex reviewer, all at Low: took over a working agent (its token use stood still, PowerShell in its folder), handed it back; both writers were refused `git commit` (T-138) and asked for the owner, their files were committed by hand and the blocks dismissed; review run, stopped, run again and approved; QA run and passed; Finish merged both tasks. In a second job Stop agent stopped only that agent and Cancel job ended the rest. No process was left behind and the folder's `main` did not change.
- **Found by the real job and fixed:** an empty Changes section while the work waits for review (unmerged tasks are now listed there), "Nothing needs you" while the job waited for Finish, full folder paths on the cards.
- **Browser mock, Review view**: all its states and actions, four window sizes, light theme.
- **Review** (codex-qa): an error could show on the wrong job, and the board scanned the whole log every second. Both fixed, follow-up without findings.
- **A third real job, with a real pull request** (owner's request), in a private throwaway repository: Allow and retry (twice, full access for that task only), a review that found a bug planted by hand and asked for changes, the writer's fix, an approved second round, QA, Finish, Create pull request, a failing GitHub check, the hand-over of its log, a passing run after the README was repaired, and Merge. It found, and this ticket fixed: replaced tries counted as failures; "still working" while the writer waited for the owner; "Send back" offered again after the fix was done; a raw GitHub message instead of the log, and its timestamps and colour codes; "Send back to the agent" for CI, although a finished job has no agent left (now "Hand to an agent"); CI "Waiting" after the merge.
- **Themes and names:** dark, warm, charcoal and light; every button, field and list on the page has an accessible name.
- **More real jobs:** Keep waiting, the round limit, Send instructions (the text shown was the text received, and the agent did it), Take over at the limit, Accept anyway, QA, Finish, a failing GitHub check handed to a new chat (sent to Haiku, which started on it), and a job interrupted by a restart.
- **NVDA 2026.3.3**, in the dev app: the list, opening a job, the board, an opened task, Cancel job, comments, rounds, checks with their log, the pull request form, the timeline and the output. With the window in front it said "QA is running, 0 of 1 checks done", "Review and QA are done" and "Ready for a pull request" by itself. It found, and this ticket fixed: comment cards, rounds and output lines read as one word, and "No output yet" on a job that had ended.
- **Second review** (codex-qa, in four parts, all code since the first one), with follow-ups on the fixes, the screen reader changes and the docs. Fixed: a crash in `readable_log` on a line with a special character, double sending through busy buttons, a changes picker with nothing chosen after the picked task was merged, and an old announcement that stayed behind. The other findings were checked and don't apply.
- **Those fixes in the dev app:** three clicks on Refresh made one call, and the button kept the focus; the picker moved to the work under review when the picked task was merged (task events made up in the window); the announcement is empty in Activity and back in Tasks.
