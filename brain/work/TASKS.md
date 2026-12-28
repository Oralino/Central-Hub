# Tasks

Index of open and in-progress tickets. Closed ones: [DONE.md](DONE.md). Template: [tickets/_TEMPLATE.md](tickets/_TEMPLATE.md).

## In progress
- [T-137 Rules imported with @file don't reach Codex and Antigravity](tickets/in-progress/T-137-imports-in-codex-and-antigravity.md): they see only the `@docs/rules.md` line
- [T-138 A build job blocks when a worker doesn't commit its files](tickets/in-progress/T-138-uncommitted-worker-files.md): the lead sees an empty diff, the merge waits for a review, and the tasks end as stuck
- [T-158 Remove the middle dot from the rest of the app](tickets/in-progress/T-158-no-middle-dots.md): Usage, Home, Extensions, Roster, Jobs, Review, artifacts and Strata's forms are clean, about 130 uses remain
- [T-162 A job that only waits for Finish isn't in Needs you](tickets/in-progress/T-162-finish-not-in-needs-you.md): it counts as running after QA has passed
- [T-163 Allow and retry disappears when the lead reports the task as stuck](tickets/in-progress/T-163-allow-and-retry-disappears.md): the block loses its permission kind
- [T-166 A pull request stays "failed" when its folder is gone](tickets/in-progress/T-166-pull-request-without-its-folder.md): Central can only refresh it from inside the folder
- [T-191 The handoff text shows in the chat after a switch in Plan mode](tickets/in-progress/T-191-handoff-text-after-plan-switch.md): the hidden context is part of the owner's message
- [T-203 One unknown value resets all settings](tickets/in-progress/T-203-settings-survive-unknown-values.md): the same cause as T-202, in `settings.json`

## Open
- [T-206 Remove the release start point after 0.1.16](tickets/open/T-206-remove-last-release-sha.md): else the notes of later releases can start at the wrong commit
