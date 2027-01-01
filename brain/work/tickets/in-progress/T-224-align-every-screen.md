# T-224: Line up every screen

- **Type:** change
- **Status:** in progress
- **Opened:** 2027-01-01, **Closed:** -
- **GitHub Issue:** -

## Summary
The owner asked for every UI element to be checked and fixed, with a before and after, in one pull request with T-221 to T-223. "Before" below is the state after [T-223](T-223-alignment-faults.md).

Before and after: [sidebar](../img/T-224-sidebar.png), [screens](../img/T-224-screens.png), [settings](../img/T-224-settings.png), [phone](../img/T-224-phone.png).

## How it was checked
A script clicked through the browser mock at 125% scale, opened every button, menu and window it found, ran the checker ([T-222](T-222-alignment-checker.md)) on each new state and took a picture. Desktop: 783 clicks, 162 states, nothing left to try. Phone (390 px): 68 states in the longest run, about 40 states left in the queue. Plus 33 sample files in their viewers. About 79% of the class strings in `src/` were on screen at some point. The pictures were looked at, which found faults the checker can't see.

## What was fixed
| Where | Fault |
|---|---|
| Sidebar | Headings started 2 px left of the icons, "Show more folders" 5 px right of the arrows; tool logos and chats now start under the name one level up |
| Settings | "Add rule", "Locate", "Check status", "Check for updates", keys and labels sat 2 to 6 px off their heading; "Link" started 11 px in |
| Needs you, Roster, budget card, phone popup | Buttons or icons 1 to 6 px off the text beside them |
| Chat and side panel | "Show other", "Not now", "Open in Jobs", "Edit" and the context menu stopped 7 to 11 px short of the edge |
| Extensions, New job | "Fill in the details by hand" and "Add variable" started 11 px in; "Choose folder" was 2 px lower than the field beside it |
| Folder menu | The tick sat 5 px higher than its label |
| Model menu | The choices for idle time and context window wrapped unevenly; they have their own line now |
| Gemini, Explore | The menu's title started 4 px left of its list; authors were cut to "@…" |
| Phone | Worker settings squeezed to one word per line with sideways scrolling; job titles cut short with room to spare; close button 6 px too low; the "Fast mode" switch off its label; the Roster notice squeezed |

## Decision
- Same approach as T-223: margins that take back a button's own padding. No new options or tokens.
- The dialog's close button sits in a box as tall as the title's line, so it is level at any button size. This replaces T-223's fixed margin.
- The sidebar list keeps room for its scroll bar, so counts stay under the header's icons.
- Left as they are, because they are meant: rows with 8 px of their own padding under a heading, tree indentation, a round letter at the top of several lines, buttons whose border is at the edge.
- The checker got a rule for right edges, and no longer reports text that is hidden or shortened on purpose.

## Changes
Branch `fix/T-224-align-every-screen`, on top of T-223.

## Verification
- The same exploration again after the fixes: desktop 81 findings before, 52 after. The 4 "off" left on desktop: the composer's icons (T-223), a round letter beside text, the space after an open group in the model menu, and 1 px from letter shapes.
- Real app (1375 x 1122, 125%): nothing found in Roster, Extensions, Usage, Jobs, Needs you and Explore; New chat only the composer's icons. Gemini and Claude artifacts were checked there too; their web pages are not ours.
- A first version of the job list fix broke the folder name on phones. The checker missed it, the picture showed it.
- `npm run lint`, `format:check`, `npm test` (306) and `npm run build` pass. No Rust changed.
- Review and QA by Gemini Hydrogen, all four pictures opened: nothing in the app; two small gaps in the checker, both fixed.
- Not checked: about a fifth of the layout code, mostly rare states (errors, empty lists, parts of the file viewers, approval cards, pairing on the phone), light theme, other scales and a real phone.
