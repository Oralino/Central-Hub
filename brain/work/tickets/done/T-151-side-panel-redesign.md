# T-151: One right-hand panel instead of two

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-23 · **Closed:** 2026-12-23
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

### Build steps
1. **Rail and single panel** (this branch): done. Overview still shows Activity's old content.
2. **New Overview** (this branch): done. The clear boxes, dividers and context card, on Home too.
3. **Two tools at once and the status bar** (this branch): done. Written by Gemini Neon from the lead's design, checked and tested by the lead.

Decided while building step 1:
- The header's Artifacts menu is gone (owner, 2026-12-23): all five entries are on the rail.
- A page the chat's agent opens doesn't open the panel. It is marked `unseen`, Browser gets a dot, and pressing Browser shows that page.
- Closing a tab shows the one to its left, so a commit opened from History goes back to History.
- Escape in a terminal goes to the program there, not to the panel.
- One terminal per chat at first; several came with the finishing round below.

Decided while building step 2:
- No "Compacted from ..." line in the context card: the chat already shows a card for it.
- Before Claude Code reports its breakdown, the parts are called Chat text and Everything else. "System and tools" was wrong there: it also held files read and command output.
- Changes and Outputs became one list in Result, so a file isn't listed twice. The two list dialogs are gone.
- This computer is a block of Now, and reads memory in a narrow window too.
- Home's Plans, Live job and team use the same boxes.

Decided for step 3:
- One CSS grid with one `ArtifactHost`; a body changes its grid row, never its place in the page. So terminals, unsaved edits and web pages survive moving between halves.
- The lower tool is kept for the session only. Two tools share one width of their own.
- Changes starts at 640px: its toolbar is cramped below that.

Decided in the finishing round (owner, 2026-12-23: finish the panel before T-140):
- Several terminals per chat, as in the mockup. The first is the one "Open in terminal pane" and Run on a code block use.
- Closing a file with unsaved edits asks first. Before, the edits were lost without a word.
- The rail's Changes count stays "changed since the chat was opened", while the Uncommitted tab lists everything not committed.

## Changes
Pull request: https://github.com/Oralino/Central-Hub/pull/145

Branch `feat/T-151-side-panel`, on top of T-152.
- Mockup: `brain/design/mockups/side-panel-redesign.html` and `.js`.
- Step 1: new `panelTools.ts`, `PanelRail.tsx` (`src/components/`) and `src/ui/Rail.tsx`; rewritten `usePanel.ts` and `SidePanel.tsx`; changed `App.tsx`, `ArtifactPanel.tsx`, `store.ts`, `browserEvents.ts`, `ChatArtifacts.tsx`, `ChatView.tsx`, `PanelResizer.tsx`, `TabStrip.tsx`, `styles.css`. Removed `ContextPanel`, `PanelSwitches`, `sideTabs` and `ChromeTabs`. DESIGN.md, COMPONENTS.md and ARCHITECTURE.md updated.

- Step 2: new `src/ui/PanelBox.tsx`, `ChatOverview.tsx`, `ChatResultSection.tsx`, `chatResult.ts`, `contextParts.ts`; rewritten `ChatContextCard.tsx`; steps, background tasks, plan, team, totals, `ThisComputerCard` and `HomeSidePanel` turned into blocks and boxes. Removed `ChatPanelRows`, `ChatChangesSection`, `ChatOutputsSection` and `chatPanelParts`.

- Step 3: new `PanelStatus.tsx`; layout rules in `panelTools.ts`, `useRailDrag` in `usePanel.ts`, `SplitResizer` in `PanelResizer.tsx`, the grid in `SidePanel.tsx` and `ArtifactPanel.tsx`, `ChatContextBody` split out of the context card.

- Finishing round: new `TerminalRunningDot.tsx`; `openTerminalTab` and `setUnsaved` in `store.ts`, `useUnsaved` and a wrapping `SubHeader` in `parts.tsx`, `focusTerminal` in `terminal/sessions.ts`; changed `useCloseArtifacts.tsx`, `DiffArtifact.tsx`, `App.tsx`, `SidePanel.tsx`, `usePanel.ts`, `ChatOverview.tsx`, `Rail.tsx`, and the column widths in `HomeOverview.tsx`.

## Verification
**Mockup:** driven in headless Edge, 85 checks passed; looked at in charcoal, dark and light.

**Step 1, in the dev app** (`cdp.mjs`, real data, no message sent and no command run):
- Every tool opens, a second press hides, and the shortcuts work. Uncommitted and History, a commit's changes, a file from Files, two browser pages, and closing tabs.
- Widths: dragging, a width per tool, dragging the panel shut and getting it back, double-click to reset. The drag used scripted pointer events.
- Fill the window and Escape, also from a terminal. The same terminal survives switching tools, and is there again after switching chats.
- An agent's page, by sending the event the core sends: the panel stays, the dot shows, and pressing Browser shows that page.
- A new chat with no folder, a chat whose folder is gone, a 1090px wide window (slides over, closes by click and Escape), and the Jobs drawer.
- Looked at in the owner's charcoal custom theme and in light.
- **Checks:** build, typecheck, lint, format and 133 unit tests (4 new) pass. No Rust changed since T-152.
- **Review:** done by the lead with the spec in CLAUDE.md. The owner wants every model on Low, no team member is set to Low, and other agents can't start in this chat. It found the Escape problem. Codex QA then reviewed steps 1 and 2 together (see step 2).
- **Not tested:** a real agent opening a page during a reply, task and agent logs as tabs in Overview, a screen reader, and unsaved edits in the code editor across tool switches.

**Step 2:**
- **Dev app, real data:** Home, an Antigravity chat and a large Claude Code chat; every box is there, folding is remembered, nothing overflows at 360px.
- **Browser mock (sample data):** a scripted reply with steps, a plan, five subagents, edits and background tasks, during and after; the context card with an unknown and a known window; hiding a section; a changed file opening in Changes.
- **Checks:** build, typecheck, lint, format and 137 unit tests (4 new) pass.
- **Not tested:** a chat on a local model (This computer), a build job in Team, Reset and Compact pressed for real, and light theme for the new boxes.
- **Review of steps 1 and 2:** Codex QA (Medium, set by the owner). One finding, fixed: the context card's percentage and its tokens left came from two different totals. It didn't finish the searches for secrets, personal details and broken imports; the lead ran the first two, and the build covers the third.

**Step 3:**
- **Dev app, real data:** a second tool from the menu, swapping and closing halves with the same terminal kept throughout, the rail's rules, dragging a tool to either half and cancelling with Escape, the divider by keyboard, filling the window, a 1090px wide window, and a live web page in the lower half with the Context pop-up shown above it. Drags used scripted pointer events.
- **Browser mock:** the status bar during a reply, its pop-ups, Escape and a press outside.
- **Checks:** build, typecheck, lint, format and 142 unit tests (5 new) pass.
- **Not tested:** the divider with a real mouse, light theme, and unsaved edits in the code editor while swapping.
- **Review:** Codex QA, continuing its earlier review. One finding, fixed and retested in the dev app: a drag's window listeners stayed behind if the app went away mid-drag. The lead ran the QA searches over the 43 changed files: no secrets, personal details, debug code, unused files or broken links.

**Finishing round, in the dev app:**
- Terminals: three at once, numbering after closing, the keyboard going to the opened or picked one, arrow keys staying on the tabs, the running dot, and the question before closing a busy one.
- Changes at 416px and filling the window: the list folds, opens and folds again after picking a file; nothing is cut off.
- Unsaved edits: kept while moving between halves; closing asks, for a code file and a Markdown file; a file without edits closes at once.
- With a real mouse: the divider, and dragging a tool to the top half, the lower half and outside the panel.
- Light theme, switched on the page only: Changes with Terminal below, the status bar, and Overview.
- A real Haiku chat in a scratch folder: its agent opened a page, the panel stayed, the dot showed and Browser showed the page (which also confirms T-152 in a chat). Compact and Reset with handoff pressed for real. Plan limits match the message box afterwards.
- **Checks:** build, typecheck, lint, format and 143 unit tests (1 new) pass. No Rust changed.
- A real chat on a local model (Ollama): context, memory, status bar, no Compact button, Load and Unload. Fixed: it said the model may not fit after it was loaded.
- A real build job started from a chat: Team shows its progress and agents, an agent's log opens as a tab, and it ends after Cancel.
- Unsaved edits in a spreadsheet and a diagram: closing asks, and the files on disk stay as they were.
- What a screen reader gets: all 59 controls of the rail and Overview have a name and their state. Not listened to with a screen reader.

- **Review:** Codex QA (Medium). One finding, fixed and confirmed by it: a waiting focus request could take the keyboard after the owner had moved on. Its QA searches found nothing.

## Closed
Merged in [PR 145](https://github.com/Oralino/Central-Hub/pull/145). Commits:
- `147e095` feat: one side panel with a rail of tools (T-151)
- `7d16587` feat: group the panel's Overview into boxes (T-151)
- `84b7174` fix: one total for the context card's figures (T-151)
- `8ce7fbe` feat: show two panel tools at once and a status bar (T-151)
- `6942251` fix: end a rail drag when the app goes away (T-151)
- `19676dd` feat: several terminals, unsaved-edit warning and a narrow Changes view (T-151)
- `88afcba` fix: don't say a loaded model may not fit (T-151)
