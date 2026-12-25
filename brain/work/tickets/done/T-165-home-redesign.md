# T-165: A calmer Home

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-25, **Closed:** 2026-12-25
- **GitHub Issue:** -

## Summary
Redesign Home in the style of Usage (T-157), Extensions (T-159), Roster (T-160) and Jobs (T-161). With real data, 4 of the 6 chats to pick up again were build-job workers, the top said "no jobs running" while something waited for the owner, the stat cards cut off their labels in a narrow page, and four plans filled the right panel.

## Research
- GitHub's new home shows active work first and moved the feed away: [New dashboard experience](https://github.blog/changelog/2026-10-01-new-dashboard-experience-now-the-default). Users reportedly complained about unused space and wrapped titles (a third party's report): [SmartScope](https://smartscope.blog/en/blog/github-feed-tab-as-default-dashboard-layout-changes-2026/).
- ChatGPT's users disliked extra steps to their recent chats: [forum thread](https://community.openai.com/t/desktop-app-redesign-removed-chat-history-from-the-sidebar-please-bring-it-back/1386361).
- Programmers who saw a cue of their last activity resumed a task with twice the success rate of notes alone: [DeLine and Parnin, CHI 2010](https://www.microsoft.com/en-us/research/publication/evaluating-cues-for-resuming-interrupted-programming-tasks/).

## Decision
Approved by the owner on 2026-12-25 from the interactive mockup [home-redesign.html](../../../design/mockups/home-redesign.html), with the numbers as one line.
- **One sentence first**, with at most one button. Order: what waits for the owner, a used-up plan of the picked model, a job that ended while they were away, what runs, else "Nothing needs you". The rest of what goes on is listed under it, five lines at most.
- **The three numbers are one quiet line** that opens Usage and Jobs. Rejected: the cards, which cut off their labels.
- **Chats of build jobs are left out of the list** (workers and leads, by their worktree folder or the core's first words). They stay in the sidebar.
- **A click opens the chat, the chevron shows where it stopped**: the last message and answer, read only then. "New chat in" picks that project in the message box.
- **The right panel has one line per thing**, opening in place: plans, the team's helpers, the local model. The Live job box is gone, because the sentence says it.
- **"While you were away"** means the window had no focus when the job ended. App keeps the list, since Home isn't on screen then; opening Jobs clears it. A cancelled job isn't announced: it was the owner's choice.
- **A job where only Finish is left** is added by Home itself, because the core's list misses it (T-162). "Open Needs you" doesn't show that one until then.
- **A failing pull request names its project** ("A pull request in shop failed its checks"): without it the owner took it for the one just opened.
- Different from the mockup: a chat's branch shows only for chats in their own worktree, since for the others Central doesn't know it.

## Changes
Branch `feat/T-165-home-redesign`, PR [#154](https://github.com/Oralino/Central-Hub/pull/154).
- Commits: `c16175d` feat: a calmer Home that says first what matters now; `eea0be7` docs: Home mockup, design notes and ticket.
- `src/home/`: `HomeOverview.tsx` (sentence, numbers), `RecentChats.tsx`, `home.ts` (pure logic), `useAwayJobs.ts`, `pausedPlan.ts`, `HomeSidePanel.tsx`.
- `src/components/ThisComputerCard.tsx` (`compact`), `ChatView.tsx` and `src/App.tsx` (what Home needs; the message box now says "Ask anything, or say what to build").
- `tests/home/home.test.ts`.
- `StatCard` is no longer used by any screen; it stays in the catalogue.

## Verification
- Checks: lint, format, typecheck, build and all 185 frontend tests pass (12 of them new). No Rust changed.
- Dev app over the debug port, real data, at 2752 x 1130, 1600 x 900, 1280 x 800 and 900 x 700: the page and the message box share their edges; no job chats in the list; the chevron by keyboard; the project switch; show more and fewer; "New chat in"; the numbers and rows open their tabs.
- Two real jobs (Haiku, scratch repository): planning, "0 of 1 task done" and then waiting showed live. A cancelled job was not announced; one that finished without focus was, and opening it cleared the line.
- Used-up plan: real app with made-up answers for the quotas and the "Needs you" list. The sentence, the panel and "Pick a model" (opens the menu) work.
- Sample data: ten things waiting, usage and chats that can't be read, and every sentence in dark and light.
- Review: Codex found nothing in the first pass. Its follow-up found that a job which ended while away could be listed twice when its pull request failed or it ran again; both fixed, with a test.
- Not tested: a screen reader, loading a local model from the new short button, and the first start with no chats at all.
