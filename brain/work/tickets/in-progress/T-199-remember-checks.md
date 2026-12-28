# T-199: Remember what a check found

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-28, **Closed:** -
- **GitHub Issue:** -

## Summary
After a restart every API provider showed "Not checked yet", although Central had checked it before.

## Decision
- What was last known of each key (working, refused or why it couldn't be checked, and when) is kept with the rests in `<app data>/api-health.json`. No extra requests: it is the last result, with its time, and a check from another day shows its date.
- A refused key stays refused after a restart too, until it is edited or checked.
- Rejected: checking every key every few minutes, as FreeLLMAPI does. Its docs tell of a provider whose checks cost about 288 paid messages a day per key, and of another that revoked an account over them.
- A newer time alone is saved at most every 10 minutes, as each answer moves it.

## Changes
`routing/health.rs`, `src/providers/display.ts`, `ProviderDetails.tsx`, `ApiProvidersView.tsx`. Branch `feat/T-193-routers`, PR #173.

## Phone
Nothing new to show: the page is desktop only (T-195).

## Verification
- Dev app with the owner's 11 providers: checked all, restarted, the same states, reasons and times.
- Tests `what_a_check_found_outlives_a_restart` and "dates a check from another day".
- cargo test (1290), clippy, fmt, typecheck, lint, format, build, npm test (247). Review (Gemini Hydrogen): no findings.
