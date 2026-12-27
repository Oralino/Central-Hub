# Tasks

Index of open and in-progress tickets. Closed ones: [DONE.md](DONE.md). Template: [tickets/_TEMPLATE.md](tickets/_TEMPLATE.md).

## In progress
- [T-184 "Open in browser" buttons did nothing when Windows couldn't open the link](tickets/in-progress/T-184-silent-external-links.md): they show why now
- [T-183 A crash in a background thread left things waiting forever](tickets/in-progress/T-183-recover-from-crashes.md): chats, jobs and checks recover now
- [T-182 Very long output lines disappeared](tickets/in-progress/T-182-long-output-lines.md): they are cut and marked now
- [T-181 Job logs glued words together](tickets/in-progress/T-181-glued-job-logs.md): spaces at the end of a streamed piece were lost
- [T-180 Waiting messages could get lost or stuck](tickets/in-progress/T-180-waiting-messages.md): one waiting message per chat
- [T-179 The crash guards did nothing in release builds](tickets/in-progress/T-179-crash-guards-in-release.md): a panic closed the app
- [T-178 Explore and Claude artifacts in a card of their own](tickets/in-progress/T-178-sidebar-claude-card.md): below the Central card, titled From Claude
- [T-177 Mock data in the release, copied helpers and huge functions](tickets/in-progress/T-177-code-cleanup.md): cleanup after the audit
- [T-176 Ending a build job deleted work that was never merged](tickets/in-progress/T-176-keep-unmerged-job-work.md): unmerged branches and uncommitted files are kept now

## Open
- [T-166 A pull request stays "failed" when its folder is gone](tickets/open/T-166-pull-request-without-its-folder.md): Central can only refresh it from inside the folder
- [T-163 Allow and retry disappears when the lead reports the task as stuck](tickets/open/T-163-allow-and-retry-disappears.md): the block loses its permission kind
- [T-162 A job that only waits for Finish isn't in Needs you](tickets/open/T-162-finish-not-in-needs-you.md): it counts as running after QA has passed
- [T-158 Remove the middle dot from the rest of the app](tickets/open/T-158-no-middle-dots.md): Usage, Home, Extensions, Roster, Jobs, Review, artifacts and Strata's forms are clean, about 130 uses remain
- [T-146 A Codex member sometimes says it has no tools](tickets/open/T-146-codex-member-without-tools.md): at Low effort it gives up without reading anything
- [T-138 A build job blocks when a worker doesn't commit its files](tickets/open/T-138-uncommitted-worker-files.md): the lead sees an empty diff, the merge waits for a review, and the tasks end as stuck
- [T-137 Rules imported with @file don't reach Codex and Antigravity](tickets/open/T-137-imports-in-codex-and-antigravity.md): they see only the `@docs/rules.md` line
