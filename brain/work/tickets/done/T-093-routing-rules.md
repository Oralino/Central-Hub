# T-093: Rule-based routing

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-13 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
The owner writes an ordered list of rules in Settings. When the orchestrator calls `assign_task` without an agent or role, the first enabled rule that matches decides who writes the task, and can also name the reviewer and the QA agent for it. A "Test routing" panel shows where a sample task would go. Each task shows how it got its agent.
Phase 4 of 5 of the roadmap prototype (T-090 to T-094, stacked local branches).

## Decision
- **Rules model:** `orchestrator/routing.rs`. `AppSettings.routing: RoutingConfig { rules, defaultAgent }` with serde defaults, so old `settings.json` files load (tested). A rule has `when` (kinds, roles, keywords, paths), a target `agent`, and optional `reviewer` and `qa` (each an agent id or a role). All non-empty lists must match (AND); inside one list any entry is enough (OR); a rule with all lists empty is a catch-all. Up to 50 rules, validated in `validate_settings` (name, unique id, lengths, bad globs).
- **Resolution order:** explicit `agentId`, explicit `role`, first matching enabled rule, `defaultAgent`, first idle writer. One pure function, `resolve_route`, is called by `assign_task` and by the preview command, so the two cannot disagree (tested).
- **First match wins for good:** a rule whose target is busy, unknown, or a reviewer or QA agent makes `assign_task` fail with an error that names the rule. There is no silent fall-through to the next rule. A blank `agentId` or `role` counts as missing.
- **Rules are read live:** the engine gets a `RoutingSource` closure (`set_routing_source`, installed in `lib.rs` like the usage hook) and reads the saved rules at each assign, before taking the job lock. A per-job snapshot was not needed: a rule edit applies to the next task of a running job.
- **Kind and files:** `assign_task` takes optional `kind` (feature, bugfix, docs, test, refactor, chore; an unknown string is ignored, not an error) and `files`. Path-like tokens in the description (anything with a slash or a known file extension, URLs skipped, `:line` dropped) count as touched files too.
- **Globs:** no new dependency (`globset` is not in the lockfile), so `glob_match` supports `*`, `**` (also zero folders) and `?`. `\` and `/` are the same, case is ignored (Windows). A pattern without `/` matches the file name at any depth (`*.md`); a pattern without wildcards also covers everything under that folder; a trailing `/` means the same. `[ ]` and `{ }` are rejected at save time.
- **Route on the task:** `Task.routed_by: Option<RouteInfo>` (serde default, old snapshots load, tested) with `source` (explicit, rule, default), rule id and name, a short `reason` ("matched keyword 'login'") and the rule's `reviewer` and `qa`. It is saved with the job.
- **Reviewer from rules:** `pick_reviewer_for` in `review.rs` swaps the job's `reviewer_role` for the rule's `reviewer` for that task, then runs the unchanged `pick_reviewer`. The "different provider, or same provider with another model" check still applies, so a rule can never bypass it; a failure names the rule. The same function feeds `request_review` and `review_blocker`.
- **QA from rules:** QA today is the repo's own checks run locally (T-092), not an agent, so a rule's `qa` is stored, validated by the preview, and shown, but nothing runs because of it yet. It is there for when QA becomes an agent.
- **Rules that only set reviewer or QA:** a rule with no `agent` leaves the writer to the default. A matching rule's reviewer and QA are also kept when the orchestrator named the agent (the task shows "agentId given by the orchestrator; rule 'X' sets the reviewer or QA").
- **Review fixes are not re-routed:** `deliver_to_worker` (T-091, T-092) passes no rules and no default agent, so fix messages still go to the first idle writer as before.
- **Preview command:** `routing_preview({ title, description, kind?, role?, files?, jobId?, workers? })` runs the saved rules on a live job's agents (`jobId`) or on a roster the UI sends (`workers`; the Settings card sends the roster picked in the card). Busy agents are ignored, and reported as a warning only for a job. A reviewer problem (same provider) is a warning, not an error.
- **UI:** `src/settings/RoutingRules.tsx` (mounted in the Build-job workers section): ordered rows with summary badges, writer, reviewer and QA with provider logos, on/off switch, move up and down, edit, delete (with a confirm), "Add rule" editor dialog, default fallback select, empty state, "Test routing". `src/jobs/RoutedBadge.tsx` shows "Rule: name", "Explicit (orchestrator)" or "Default" (icon and words, reason as tooltip) on the Jobs task board and on the Review tab's writer card.
- **Overlaps:** T-092 `review.rs` (only `pick_reviewer_for` and its two call sites), T-084 chat Team row (not touched; it can show `routedBy` later), Settings (one mount and one default value in `SettingsView.tsx`).
- **Out of scope:** security hardening, the panes work (T-094), changing T-092 gate semantics beyond the reviewer override, a QA agent.

## Changes
Branch `feat/T-093-routing-rules` (local, from `feat/T-092-review-qa-gates`).
Backend: `orchestrator/routing.rs`, `routing_tests.rs`, `engine.rs` (`assign_task_with`, `routing_config`), `tools.rs` (schema, `AssignTaskInput`), `review.rs` (`pick_reviewer_for`), `model.rs` (`Task.routed_by`), `store/model.rs` (`AppSettings.routing`), `lib.rs` (source and command).
Frontend: `src/settings/RoutingRules.tsx`, `src/settings/api.ts`, `src/settings/devMock.ts`, `src/jobs/RoutedBadge.tsx`, `src/jobs/TaskBoard.tsx`, `src/review/VerdictCard.tsx`, `src/jobs/devMock.ts`.

## Verification
- Rust: 39 new tests in `routing_tests.rs` (matching, globs, extraction, resolution order, busy and unknown targets, reviewer override, settings and snapshot compatibility, validation, and an engine test that an `assign_task` without an agent goes through a rule and records `routed_by`, also through the hub tool and with rules edited between two calls). `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` pass.
- Frontend: `npm run typecheck`, `npm run lint`, `npm run build` pass; Prettier applied. The browser dev mock has sample rules, a "Test routing" answer, and tasks routed by an explicit call, a rule and the default.
- Rendered in the browser dev mock and screenshotted: `brain/work/tickets/shots/T-093/` (task board with "Routed by", rules list, rule editor, "Test routing" answer; mock data only). A reviewer found the routed reason clipped on narrow task cards, so it now sits on its own line (two lines max).
- Not checked: a real orchestrator calling `assign_task` with `kind` and `files`, a real reviewer pick through a rule.
