# T-224: Line up every screen

- **Type:** change
- **Status:** done
- **Opened:** 2027-01-01, **Closed:** 2027-01-01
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

## Second pass (2027-01-01)
The owner asked to close the gaps of the first pass: errors, empty data, one approval at a time, typing, right-click, hover, the insides of the file viewers and the whole phone app. What it found and fixed:

| Where | Fault |
|---|---|
| File viewers' second toolbar | In a narrow panel the name was printed over the buttons (canvas) or cut off in the middle of a word (table, image); the tools now go on a second line |
| "Zoom out", "Zoom in" | Blank buttons in the canvas, PDF and chat image viewers: an icon-only button drops its text. New `minus` icon |
| Filter and number fields | Stretched to the full width in six places, because the shared field style won over their own width |
| JSON tree in a chat's file | The arrow floated above its line, and closed items inside an open one showed the open arrow |
| Tables in a chat's file | Headers started 2 px right of their column |
| Find bar in the code editor | Checkboxes off the line, close button cut in half; its words now use sentence case |
| Phone, a chat's Overview | The boxes touched each other and the screen's edge |
| Phone, Settings, Providers | The note ("Uses local CLI login") was 4.4 px off and squeezed the status onto two lines with an oval dot; notes and buttons now go under the text, the same in every row |
| Phone, Settings, Tools | "Locate" was 6 px low in some cards and under the text in others; now always under the text |
| "Check status", "Check for updates" | 7 px below their heading on the phone, 1.6 px on desktop |
| "Add rule", the budget card's close button | 6 px below their title on the phone |
| Phone, "When no rule matches" | The field and its hint used only half the width |
| Phone, a question | The radio button sat 2 px below its label |
| Phone, text fields beside a button or list | Fields were 34 px high and the rest 40 px, so "Choose folder", "Kind" and "Test" were off; fields are 40 px now too (one rule in `phone.css`), and the magnifiers are centred at any height |
| Phone, Settings, Text and Model switching | Descriptions squeezed to one or two words per line; colour dots stretched to ovals |
| Phone, Settings, Themes | The choices ran past their card; they scroll inside it |
| Phone, Jobs, Roster, Usage and chats | The toolbar was 16 px from the edge and the content 24 px; 16 px everywhere now |
| Jobs, Activity | On the phone "30m" was printed under "now" and the last time ran past the edge; on desktop a tick could still sit under "now" (for example "15m" at 75% under "now" at 75.2%). Ticks within 8% of "now" are now omitted on desktop too (13% on narrow screens), and "now" stays flush left below 6% |
| Chat, "Working 0:01" | The rotating 12×12 CSS square `Spinner` expanded its bounding box up to 16.95 px wide while spinning, wobbling 1 to 2.5 px left of the row's edge; replaced with a fixed `size × size` SVG whose inner ring spins |
| Phone, a job's checks and steps | Names cut off with room beside them; the steps broke over lines, now one per line |
| Phone, buttons without a border | "Open Review tab", "Worker settings", "Copy message", "Copy answer", "Dismiss" and names after "Waiting:" started 7 to 11 px in when they began a line |
| Phone, model menu | The search field was lower than the rest; "Runs as" broke over two lines |
| Phone, GitHub accounts | "Save account" was stretched over the full width |

Before and after: [phone settings](../img/T-224-phone-settings.png), [phone jobs](../img/T-224-phone-jobs.png), [phone roster, model menu and question](../img/T-224-phone-other.png), [file viewers and zoom buttons](../img/T-224-viewers.png), [valid PDF viewer and desktop fixes](../img/T-224-pdf-and-desktop.png).

## Decision
- Same approach as T-223: margins that take back a button's own padding. No new options or tokens.
- The dialog's close button sits in a box as tall as the title's line, so it is level at any button size. This replaces T-223's fixed margin.
- The sidebar list keeps room for its scroll bar, so counts stay under the header's icons.
- Left as they are, because they are meant: rows with 8 px of their own padding under a heading, tree indentation, a round letter at the top of several lines, buttons whose border is at the edge.
- The checker got a rule for right edges, and no longer reports text that is hidden or shortened on purpose.

## Changes
Branch `fix/T-224-align-every-screen`, on top of T-223, PR [#191](https://github.com/Oralino/Central-Hub/pull/191), merged as `dc7b215`. Commits: `c9af181`, `8e054fa`, `da84308`, `fdae57e`, `a750677`.

## Verification
- The same exploration again after the fixes: desktop 81 findings before, 52 after. The 4 "off" left on desktop: the composer's icons (T-223), a round letter beside text, the space after an open group in the model menu, and 1 px from letter shapes.
- Real app (1375 x 1122, 125%): nothing found in Roster, Extensions, Usage, Jobs, Needs you and Explore; New chat only the composer's icons. Gemini and Claude artifacts were checked there too; their web pages are not ours.
- A first version of the job list fix broke the folder name on phones. The checker missed it, the picture showed it.
- `npm run lint`, `format:check`, `npm test` (306) and `npm run build` pass. No Rust changed.
- Review and QA by Gemini Hydrogen, all four pictures opened: nothing in the app; two small gaps in the checker, both fixed.
- Second pass: `npm run lint`, `format:check`, `npm test` (306) and `npm run build` pass. The fixes were looked at in the browser mock only. Phone: 1,095 actions, 135 views, nothing left to try, one view not reached (an opened plan row in Usage). Not tested in the real app and not reviewed yet.
- Phone faults of the second pass: the same views opened again after the fix at 390 px, and on desktop at 1280 px. Phone: 6 "off" before, none after in those views; desktop: 2 "off" before, none after. Pictures looked at. All 17 phone views with a text field were opened after the field rule: nothing overflows. Budget card (`?mock=budget`): button and title level within 0.5 px. Browser mock only, dark theme only. Lint, format, build and tests (306) pass.
- The phone's 44 "check" findings were judged one by one; the real ones are in the table. Then all 135 phone views and 223 desktop views were measured again, also for text over text, squeezed or cut-off text and ovals: no clear fault left on the phone, none new on desktop. One view on each was not reached (an opened plan row in Usage).
- Valid PDF viewer: opened `contract.pdf` with a real 2-page PDF in the browser mock (`pdf.js` rendered pages and thumbnails) and ran Find (`3 on 2 p.`); toolbar wraps onto two lines cleanly with the new `minus` icon, 0 off in `align.mjs`, 0 findings in `probe.js`.
- Desktop Activity timeline (`src/jobs/JobTimeline.tsx`) and chat `"Working 0:01"` (`src/ui/Spinner.tsx`): verified across four active desktop jobs plus phone view (0 overlaps, `15m` omitted on `Cache`, well-spaced ticks kept on the other jobs, `30m` hidden on phone) and 8 animation frames of `WorkingIndicator` (spinner bounds locked at `x = 264`, `12×12 px`, 0 `"Working 0:01"` findings).
- Real dev app (`npm run dev:debug`, 1280 × 800, 125%, custom dark/charcoal theme): drove and inspected Settings (General, Themes, Text, Rules, Model switching, Providers, Tools), Needs you, Jobs, New job dialog, Job Activity timeline, Roster, Extensions, Usage, New chat, Model menu, and Files code editor + Find bar (`vite.config.ts`) with `cdp.mjs align` and screenshots. 0 unexpected "off" findings (only the known meant composer icons on New chat and 4 px open-group gap on Model menu).
- Checks: `npm run format:check`, `npm run lint`, `npm run typecheck`, `npm test` (306/306), and `npm run build` pass. No Rust files changed.
- Review and QA of the second pass (`8e054fa` to working tree) by Gemini Hydrogen (`codex-qa-2`), all five new screenshots opened: no bugs or blocking issues; QA searches passed (no secrets, no tracked `.env`, no debug leftovers, no broken imports, no private info or AI attribution). One minor `Consider` on Strata idle-timeout wrapping on 390 px phones was checked and left as is (fits cleanly and tripped no phone check).
- Not tested: light theme, a real physical phone, `nowPct < 6` on the timeline, an opened plan row in Usage, and narrow desktop split panels (< 380 px).
