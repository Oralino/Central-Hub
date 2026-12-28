# Tasks

Index of open and in-progress tickets. Closed ones: [DONE.md](DONE.md). Template: [tickets/_TEMPLATE.md](tickets/_TEMPLATE.md).

## In progress
Nothing right now.
- [T-193 Central's own API router](tickets/in-progress/T-193-api-providers.md): many providers with your own keys, on/off switches, and an Auto model
- [T-194 Plain chats don't get the rule files](tickets/in-progress/T-194-plain-chats-without-rules.md): "say hello" used 6,000 tokens
- [T-195 Central API: one model that picks the best one](tickets/in-progress/T-195-central-api-scores.md): scores for quality, reliability and speed
- [T-196 One fixed Rust version](tickets/in-progress/T-196-fixed-rust-version.md): CI took the newest Rust and failed on a rule this PC did not have
- [T-197 Connecting NVIDIA NIM looked broken](tickets/in-progress/T-197-nvidia-check.md): one silent model decided about the key
- [T-198 Newly added providers said "limit reached"](tickets/in-progress/T-198-check-limits-and-payment.md): a few test messages rested the whole provider, and "pay first" read as a used-up quota
- [T-199 Remember what a check found](tickets/in-progress/T-199-remember-checks.md): a restart showed every provider as not checked
- [T-200 Tokens left: more providers, full month, request limits](tickets/in-progress/T-200-tokens-left-limits.md): Cloudflare and Cohere were not counted, and a requests limit was ignored
- [T-201 Central API Auto gets stuck on one unpaid or failing provider](tickets/in-progress/T-201-auto-routing-no-credit-and-diversity.md): Requesty's pricing was unread and one failing provider took all 8 Auto tries; a false start hung the chat
- [T-202 The roster vanished after opening an older Central](tickets/in-progress/T-202-roster-survives-unknown-members.md): one member it didn't know made it set the whole file aside

## Open
- [T-203 One unknown value resets all settings](tickets/open/T-203-settings-survive-unknown-values.md): the same cause as T-202, in `settings.json`
- [T-191 The handoff text shows in the chat after a switch in Plan mode](tickets/open/T-191-handoff-text-after-plan-switch.md): the hidden context is part of the owner's message
- [T-166 A pull request stays "failed" when its folder is gone](tickets/open/T-166-pull-request-without-its-folder.md): Central can only refresh it from inside the folder
- [T-163 Allow and retry disappears when the lead reports the task as stuck](tickets/open/T-163-allow-and-retry-disappears.md): the block loses its permission kind
- [T-162 A job that only waits for Finish isn't in Needs you](tickets/open/T-162-finish-not-in-needs-you.md): it counts as running after QA has passed
- [T-158 Remove the middle dot from the rest of the app](tickets/open/T-158-no-middle-dots.md): Usage, Home, Extensions, Roster, Jobs, Review, artifacts and Strata's forms are clean, about 130 uses remain
- [T-146 A Codex member sometimes says it has no tools](tickets/open/T-146-codex-member-without-tools.md): at Low effort it gives up without reading anything
- [T-138 A build job blocks when a worker doesn't commit its files](tickets/open/T-138-uncommitted-worker-files.md): the lead sees an empty diff, the merge waits for a review, and the tasks end as stuck
- [T-137 Rules imported with @file don't reach Codex and Antigravity](tickets/open/T-137-imports-in-codex-and-antigravity.md): they see only the `@docs/rules.md` line
