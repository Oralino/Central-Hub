# Tasks

Index of open and in-progress tickets. Closed ones: [DONE.md](DONE.md). Template: [tickets/_TEMPLATE.md](tickets/_TEMPLATE.md).

## In progress
- [T-170 Open the project's HTML files in the built-in browser](tickets/in-progress/T-170-open-project-html.md): mockups open with styles and scripts, for the owner and the agent

## Open
- [T-171 A job review test fails now and then under load](tickets/open/T-171-flaky-review-prompt-test.md): status hooks can land out of order, which can turn CI red
- [T-166 A pull request stays "failed" when its folder is gone](tickets/open/T-166-pull-request-without-its-folder.md): Central can only refresh it from inside the folder
- [T-163 Allow and retry disappears when the lead reports the task as stuck](tickets/open/T-163-allow-and-retry-disappears.md): the block loses its permission kind
- [T-162 A job that only waits for Finish isn't in Needs you](tickets/open/T-162-finish-not-in-needs-you.md): it counts as running after QA has passed
- [T-158 Remove the middle dot from the rest of the app](tickets/open/T-158-no-middle-dots.md): Usage, Home, Extensions, Roster, Jobs, Review, artifacts and Strata's forms are clean, about 130 uses remain
- [T-146 A Codex member sometimes says it has no tools](tickets/open/T-146-codex-member-without-tools.md): at Low effort it gives up without reading anything
- [T-138 A build job blocks when a worker doesn't commit its files](tickets/open/T-138-uncommitted-worker-files.md): the lead sees an empty diff, the merge waits for a review, and the tasks end as stuck
- [T-137 Rules imported with @file don't reach Codex and Antigravity](tickets/open/T-137-imports-in-codex-and-antigravity.md): they see only the `@docs/rules.md` line
