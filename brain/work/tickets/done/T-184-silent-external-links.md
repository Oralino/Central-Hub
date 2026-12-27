# T-184: "Open in browser" buttons did nothing when Windows couldn't open the link

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
Ten buttons and links that open something outside Central (Explore, Claude artifacts, the Claude page, a file in its own app, a terminal link) showed nothing when that failed.

## Cause
They called the opener with `void` and no error handling, so the failure only reached the hidden console.

## Decision
One hook, `useOpenExternal`, runs the call and shows "Couldn't open it: ..." in a toast. A terminal link outside React logs it.

## Changes
Branch `fix/T-176-keep-unmerged-work`. `src/lib/useOpenExternal.ts`, `CodeArtifact`, `TreeArtifact`, `ClaudeArtifactsView`, `ClaudeWebView`, `ExploreView`, `terminal/sessions.ts`, and from the review `ui/Markdown.tsx` (links in replies) and the pull request links in `review/`. PR #164 (merged). Commits: 00c88d2 "fix: say so when an external link can't be opened (T-184)", 2750f0a "fix: report failed links in replies and pull requests too (T-184)".

## Verification
- Found by clicking through the whole app: 785 clicks in every view, Settings section, side panel tool, a chat, a job and the sidebar, with the owner's real data and every changing action blocked. No crash, page error or call without an answer.
- The changing actions were then run for real on a scratch repo (45 calls: rosters, settings, worktrees, branches, files, attachments, a job through review and finish, the browser). All answered, wrong input with a clear message.
- In the dev app, a refused link on Explore and one inside a reply now show the toast. Review by Codex (GPT-6-Luna): one finding, the pull request link, fixed.
- Not run: sending to other tools' configs, tool installs and updates, loading or unloading local models, API keys, creating a pull request.
