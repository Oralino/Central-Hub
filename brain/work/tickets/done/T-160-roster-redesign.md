# T-160: A calmer Roster

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-24, **Closed:** 2026-12-24 (PR #152)
- **GitHub Issue:** -

## Summary
Redesign the Roster in the style of Usage (T-157) and Extensions (T-159). Today "Ready" and "Chats and build jobs" repeat on every row, members, settings and the build job lead sit in three kinds of box, and every edit opens a dialog.

## Research
- Cursor users complain when a subagent runs on a model they didn't pick, sometimes at the cost of their quota: [wrong model](https://forum.cursor.com/t/subagent-ignores-configured-composer-2-5-model-and-switches-to-sonnet-5-high/165657), [pricier models](https://forum.cursor.com/t/the-subagents-use-much-pricey-models-despite-theyre-not-active-or-selected/166166). So the exact model and its cost stay on every row.
- Users don't always know which model and effort suit a task: [Cursor forum](https://forum.cursor.com/t/multi-model-orchestration/167185).
- Named presets with changes per agent are the usual pattern, which teams already are: [Zenflow](https://docs.zencoder.ai/zenflow/orchestration/agent-presets), [oh-my-agent](https://first-fluke.github.io/oh-my-agent/docs/guide/per-agent-models/).

## Decision
Approved by the owner on 2026-12-24 from the interactive mockup [roster-redesign.html](../../../design/mockups/roster-redesign.html).
- **Answer first:** who can help in chats, or who can't work or is out of quota, with their names as links to their rows.
- **One row per member** with its exact model, effort and quota or cost. "Ready" and "Chats and build jobs" are no longer said on every row.
- **Rows open in place to edit**, instead of a dialog. A form saves on Save, so a half-made choice never reaches a running chat, and leaving unsaved changes asks first.
- **Undo** for save, add, duplicate and remove. It works on the team as it is by then. Remove used to be final.
- **Chat limits** are their own view, since they rarely change.
- **Teams side by side**, a dropdown for more than five. New: "New team" starts with the open team's build job lead and no members.
- Review findings kept as they are: Remove doesn't ask about unsaved edits (it is explicit and has Undo), Delete team has its own question, and copying the built-in team has no Undo (the original stays).

- **Strata's load settings** open inside the member's row instead of a pop-up on top of it (owner, 2026-12-24, from the same mockup). The locked Model and Version boxes repeated the row. One Save covers the member and its load settings; if only those changed, the team isn't saved. When a chat needs the model Central still asks in a pop-up, with the same lines. This also ends a bug: the pop-up's form sat inside the member's form, so its Save could save the member too.

## Changes
Branch `feat/T-160-roster-redesign`, PR #152, commits `cc12314` (code) and `0f43a00` (docs). No Rust change.
- `src/roster/`: `RosterView` reworked; `AgentModal` is now `MemberEditor`, `ChatTeamSettings` is now `ChatLimits`; new `MemberRow` and `Answer`; `team.ts` has `memberNote` and `teamHealth` instead of `memberState`. Middle dots removed, folder added to the ESLint rule (T-158).
- `src/strata/`: new `loadSettings.ts` (tested) and `LoadRows`, shared by the Roster and `StrataLoadDialog`, which lost its save-only mode; `StrataLoadChoice` became `src/roster/StrataLoads.tsx`.
- `DESIGN.md`.

## Verification
- Typecheck, lint, format check, build and 165 frontend tests pass. cargo was not run, as no Rust changed.
- **Dev app over the debug port, with the owner's real teams and every save intercepted, so nothing was written:** open, edit, save, Undo, remove, add (with a missing name and a billed model), the question about unsaved changes, Esc, chats off, team switch, New team, the lead's form, copying the built-in team, and the limits. A member that can't work and one out of quota were simulated.
- **Load settings, same way, with loading intercepted too:** edit, back to the saved value, a load-only save (the team isn't written), Undo, saving both, the owner's own pop-up, and a simulated waiting subagent with Don't load.
- Looked at 2752 x 1130, 1280 x 800 (dark and light) and 900 x 700.
- **Review** (Codex, read-only): three findings, see Decision. QA searches clean. The load settings got a follow-up review: four findings, two fixed (settings are always fitted to the model), two don't apply. Small fixes after each review were not reviewed again.
- **Not tested:** a real save to disk (that code path is unchanged), a failed save, renaming and deleting a team, a real model load from the new pop-up, more than one Strata model, more than five teams. No screenshots here: the test data was private.
