# T-223: Small alignment faults in Extensions and the sidebar

- **Type:** bug
- **Status:** done
- **Opened:** 2027-01-01, **Closed:** 2027-01-01
- **GitHub Issue:** -

## Summary
Found with the alignment checker ([T-222](T-222-alignment-checker.md)) on 2027-01-01.

| Where | Fault | Now |
|---|---|---|
| "Add" window | "Open source code" started 11 px right of everything above it; "Show changes" ended 11 px before the right edge, or started 11 px in when it wrapped | on the edge |
| Every window with a title | The close button sat 4 px lower than the title | level |
| Extensions, Discover, an open row | The details started 10 px left of the name, their links 11 px right of the details | one edge |
| Sidebar | "Show more" started 4 px right of the chat names | same edge |
| Home, Usage, Jobs, Extensions | "Show more" started 3 px right of its list | same edge |
| Discover, 480 px wide | The community text was squeezed to one word per line and ran under its button; long words ran under "Add" | the button moves below, long words break |
| New chat | The model button's row starts 2.3 px left of the row above | nothing to fix, see Decision |

![Before and after](../img/T-223-before-after.png)

Narrow: [before and after](../img/T-223-narrow.png). The app's window can't be narrower than 1000 px, so the 480 px faults were only ever seen in the browser mock.

## Cause
Ghost buttons have padding that can't be seen, so their label looks indented under other content. Some places pulled them back by a rough amount, most not at all. The close button was lined up with the top of the title, not its middle.

## Decision
- Pull each button, or its row, back by exactly its padding and border. The rule is in COMPONENTS.md, Button. No new button option: the code base already does this with margins.
- The dialog header is changed in `Dialog`, so all its windows follow. A window without a subtitle gets a header that is 4 px less tall.
- Composer: the paperclip (17 px) and the folder (13 px) differ in size but share a centre line to 0.3 px. That is right as it is.
- Left alone: the sidebar's own padding steps (2 to 8 px between headings, icons and "New chat"), which are its layout.

Fixed on the way in the checker: text shortened with "…" inside a box was reported as sticking out of it.

Phone: it shares `Dialog`, so the close button moves there too. Its chat lists have their own buttons, not changed.

## Changes
Branch `fix/T-223-alignment-faults`, on top of T-222, PR [#191](https://github.com/Oralino/Central-Hub/pull/191), merged as `dc7b215`. Commit: `d869334`. Files: `DiscoverView`, `ReviewDialog`, `ExtensionsView`, `Dialog`, `ProjectsTree`, `RecentChats`, `TokensSection`, `JobList`, COMPONENTS.md, `scripts/cdp/align.mjs`.

## Verification
- Real app (1375 x 1122, 125%): `align` finds nothing in Usage, Jobs and Extensions (Installed). In the sidebar, "Show more" and the chat names both start at 64.8 px.
- Browser mock at 480 and 1280 px: nothing left in the "Add", Rename and Delete windows; in Discover at 480 px only the round letter at the top of several lines ("check", meant). At 1280 px and 100% scale a few rows differ by exactly 1 px: text boxes are rounded to whole pixels there, and the same rows are level at 125%.
- Screenshots of each were opened and compared with the ones from before.
- `npm run lint`, `format:check`, `npm test` (305) and `npm run build` pass. No Rust changed.
- Review and QA by Gemini Hydrogen, both pictures opened: no findings.
- Not tested: a window without a subtitle, the phone, light theme (no colour changed).
