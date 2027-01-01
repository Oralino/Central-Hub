# T-222: A checker that finds misaligned UI

- **Type:** feature
- **Status:** done
- **Opened:** 2027-01-01, **Closed:** 2027-01-01
- **GitHub Issue:** -

## Summary
Only the owner noticed misaligned UI. Agents took screenshots that nobody had to open, and a reviewer shown one with an 11 px misalignment reported nothing wrong. `node scripts/cdp/cdp.mjs align` measures the screen and lists what is out of line. `CLAUDE.md` now requires looking and measuring for every UI change.

## Decision
- **Near misses only.** A few pixels off is nearly always a mistake, a large distance is nearly always meant. Below 1 px is rounding.
- **Two levels.** "Off" has to be fixed or explained, "check" may be meant. One list would either hide real faults or train everyone to ignore it.
- **Reading and judging are apart.** The page part only collects positions; the rules run in Node and have unit tests.
- **It says what it looked at,** so an empty result for the wrong part of the page doesn't read as a pass.
- Rejected: comparing screenshots with saved ones (every wanted change fails it, and it needs saved pictures of private data), and letting a model judge pictures alone (see Summary).
- No phone version: it is a tool for working on Central, not a feature of it.

Fixed on the way: on Windows, `cdp.mjs` crashed on exit every time (15 of 15 runs, also before this change), so its exit code was useless. It now ends by itself: 0 when it worked, 1 when a call or the `eval` code failed.

## Changes
Branch `feat/T-222-alignment-checker`, PR [#191](https://github.com/Oralino/Central-Hub/pull/191) (with [T-221](T-221-old-extension-cards.md) to [T-225](T-225-align-extra-checks.md)), merged as `dc7b215`. Commits: `d7c6fa6`, `c148d3b`. New: `scripts/cdp/align.mjs`, `tests/scripts/align.test.ts`. Changed: `scripts/cdp/cdp.mjs`, its README, `CLAUDE.md`, the UI review checklist.

## Verification
- Dev app, real window (1280 x 800), faults planted in Discover's list: a logo 2 px lower, a row 3 px down, a row 3 px to the right and text cut without dots were each found. A logo 0.6 px lower stayed quiet, and so did the list once they were undone.
- False alarms found on real screens and fixed: text shortened with "…", bars of a chart, icons compared with words, one fault reported four times, a round icon at the top of several lines (now "check"), and text in an area that scrolls sideways.
- Unchanged screens: a test chat with an extension card, its "Add" window, Discover, Usage, Jobs, Settings (Themes) and New chat gave 0 or 1 "off" and 0 to 2 "check" each; the whole window with the sidebar 2 and 6.
- Browser mock at 480 px: the "Add Supabase" window and Discover. What it found was checked in screenshots and is in [T-223](T-223-alignment-faults.md), not fixed here.
- Exit codes: 0 for `eval`, `shot` and `align`; 1 for a failing `eval`, and for `align` and `ax` without a match.
- 14 unit tests for the rules. `npm run lint`, `format:check`, `npm test` (304) and `npm run build` pass. Nothing in `src/` or `src-tauri/` changed since T-221's checks, so the Rust ones were not run again.
- Review and QA by Gemini Hydrogen, two findings. Text past the window edge was missed when something around it clips only its height: fixed, and checked live. That line height shifts the measured baseline: wrong, the measured height is 15.5 px at line heights of 16 and 48 px.
- Not tested: light theme (colours aren't read), other display scales, the phone's screens, a long chat.
