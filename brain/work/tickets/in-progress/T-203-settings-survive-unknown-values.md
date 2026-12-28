# T-203: One unknown value resets all settings

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-28 · **Closed:** -
- **GitHub Issue:** -

## Summary
A `settings.json` holding one value an older Central doesn't know (a new theme name, for example) is set aside as a whole, and every setting goes back to its default, the cost and token limits included. Found while fixing T-202. A `settings.json.1796982683525.bad` from 2026-12-11 is on the owner's PC; whether it had this cause is not checked.

## Cause
`store::io::load_json_or_recover` treats a value it can't read as a corrupt file. T-202 fixed this for `rosters.json` only.

## Decision
TBD

## Changes
-

## Verification
-
