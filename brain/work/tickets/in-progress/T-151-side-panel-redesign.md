# T-151: One right-hand panel instead of two

- **Type:** change
- **Status:** in progress (design approved by the owner 2026-12-23; build started)
- **Opened:** 2026-12-23 · **Closed:** -
- **GitHub Issue:** -

## Summary
Redesign the right-hand side of the window. Today there are two panels with a switch each (T-077):
- Opening the side panel makes Activity step aside, so the chat's context and progress disappear while you review.
- With six tabs open their names shrink to "Br…", "C…", "Te…" (`shots/T-077/06-several-tabs.png`).
- A tab's own controls sit under up to three header rows, and only one tool shows at a time.
- Activity lists about ten lines of equal weight, whatever matters at that moment.

## Research (2026-12-23)
Votes are GitHub thumbs-up on that day. They show what people ask for, not a survey of all users.

| What people want | Evidence |
|---|---|
| See more than one view at a time | VS Code #26777 (871), #11889 (157) |
| Each view keeps its own width | VS Code #158603 (422) |
| Pop a view out, or fill the window | VS Code #193267 (409), #42149 (325) |
| Status stays visible next to an open tool | Claude Code #111239 (31): Activity no longer stays pinned with a split open |
| Context use always visible in the panel | Claude Code #117467 (31), #117146 (18) |
| The panel stays as it was in a new chat | Cursor forum 160235, 157201 |
| Review change by change, accept or reject | Cursor forum 157226 |

Claude Code (November 2026) and Codex both show their tools as tabs in one side panel. Editors such as VS Code use a bar of tool icons.

## Decision
The owner chose the **rail** over top tabs (2026-12-23) after trying `brain/design/mockups/side-panel-redesign.html`. The design:
- One panel, five fixed tools: Overview, Changes, Files, Terminal, Browser. A labelled rail at the window's right edge shows, hides and counts them. History moves into Changes.
- A status bar (working, plan, context, cost) stays at the foot of the panel whenever Overview isn't showing.
- Any tool can be shown below another; each tool keeps its own width; any tool can fill the window.
- Overview is grouped as Context, Now, Team (its own section, owner 2026-12-23), Result and Setup, and each group can be folded or hidden.
- The panel never opens by itself, and it stays as it was when the chat changes.
- Each section is an outlined box with no fill (owner, 2026-12-23). This replaces the hairline list T-080 chose over a card per section, so DESIGN.md ("Chat panel as one card and a list of lines") changes with the build. Rows inside a box stay lines, so no box sits in a box. A hairline splits the blocks of a box: steps, background tasks and plan in Now; the team, its members and a build job in Team.
- Background tasks (T-055) sit in Now under the steps, only while something runs, each with its age and Stop. The status bar counts them too, so they stay visible while another tool is open.
- Everything today's Activity rows show must have a place. The build also has to carry over what the mockup leaves out of This chat (tokens per turn, memory, models) and Connectors (Reconnect).

**Context card.** Today's card writes the total twice, draws the parts in greys that are hard to tell apart, keeps Compact in the "…" menu, and holds plan limits and whole-chat totals too. The new card keeps to one subject: share used, tokens left, a stacked bar with the list of parts, Compact chat and Reset with handoff. Compact turns primary from 75%. Plan limits and whole-chat totals move to Setup. The seven parts Claude Code reports are grouped into four.
- The owner chose the **bar** (2026-12-23). Rejected: a grid of 100 squares (about 80px taller) and a trend of context after each reply (Central doesn't record it).
- The owner chose the **clear** fill (2026-12-23): no fill and a `line` hairline, the same box as the other sections. Rejected: a soft tint, and the old solid `surface-card`.

Part colours are chart tokens 4, 2, 3 and 6 in that order: neighbours pass the colour-blind and normal-vision checks on the charcoal and light cards. In the order 1 to 4, sand and rose sit next to each other and fail.

Open for the build: where the other artifact kinds (images, PDF, sheets, component, design system) open, proposed as files in Files; and the native browser page, which draws over the app's own menus (T-067), next to a split and the status bar popover.

## Changes
Mockup only: `brain/design/mockups/side-panel-redesign.html` and `.js`. Nothing in `src/`.

## Verification
The mockup was driven in headless Edge with real mouse and key events: 85 checks passed (every tool, the context card at seven levels, drag to resize and split, comments, reject and undo, a running reply, narrow window, reload). Screenshots were checked in charcoal and light. Not tested: a screen reader, or inside Central's own browser. The app itself is unchanged and was not tested.
