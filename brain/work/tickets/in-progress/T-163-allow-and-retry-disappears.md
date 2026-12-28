# T-163: Allow and retry disappears when the lead reports the task as stuck

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-24, **Closed:** -
- **GitHub Issue:** -

## Summary
Found with a real job in T-161. A writer was refused `git commit` in File edits mode, and the task was blocked on a permission, with Allow and retry. Seconds later the lead marked it as stuck. The reason still said "allow full access for this task", but only Retry task and Dismiss block were left. Related: [T-138](T-138-uncommitted-worker-files.md).

## Cause
The lead's own report replaces the kind of the block, and the actions follow the kind.

## Decision
Open. Likely: a task blocked on a permission keeps that kind when the lead reports it as stuck.

## Changes
-

## Verification
-
