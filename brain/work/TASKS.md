# Tasks

Index of open and in-progress tickets. Closed ones: [DONE.md](DONE.md). Template: [tickets/_TEMPLATE.md](tickets/_TEMPLATE.md).

## In progress
- [T-161 A calmer Jobs tab](tickets/in-progress/T-161-jobs-redesign.md): built, reviewed and tested with real jobs; waits for the owner's look

## Open
- [T-164 A refused request to Central's local servers can end in a connection reset](tickets/open/T-164-refused-request-reset.md): makes one Rust test fail about 1 time in 40
- [T-163 Allow and retry disappears when the lead reports the task as stuck](tickets/open/T-163-allow-and-retry-disappears.md): the block loses its permission kind
- [T-162 A job that only waits for Finish isn't in Needs you](tickets/open/T-162-finish-not-in-needs-you.md): it counts as running after QA has passed
- [T-158 Remove the middle dot from the rest of the app](tickets/open/T-158-no-middle-dots.md): Usage, Home, Extensions, Roster, Jobs, Review, artifacts and Strata's forms are clean, about 130 uses remain
- [T-146 A Codex member sometimes says it has no tools](tickets/open/T-146-codex-member-without-tools.md): at Low effort it gives up without reading anything
- [T-138 A build job blocks when a worker doesn't commit its files](tickets/open/T-138-uncommitted-worker-files.md): the lead sees an empty diff, the merge waits for a review, and the tasks end as stuck
- [T-137 Rules imported with @file don't reach Codex and Antigravity](tickets/open/T-137-imports-in-codex-and-antigravity.md): they see only the `@docs/rules.md` line
