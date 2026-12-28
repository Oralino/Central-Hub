# T-206: Remove the release start point after 0.1.16

- **Type:** change
- **Status:** open
- **Opened:** 2026-12-28 · **Closed:** -
- **GitHub Issue:** -

## Summary
[T-205](../in-progress/T-205-central-api-connects-a-router.md) set `last-release-sha` in `.github/release-please-config.json`, so the notes of 0.1.16 leave out the removed router (#173). Release Please never ignores that setting. Once 0.1.16 is published, delete the line, before the next release pull request is merged: later notes would otherwise reach back to #173 and repeat what 0.1.16 already listed.

## Decision
Delete the line, then check that the next release pull request lists only commits after `v0.1.16`.

## Changes
-

## Verification
-
