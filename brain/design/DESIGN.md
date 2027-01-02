# Design

Owns: how Central looks: layout, colour, type, components and states. What each screen must do: [REQUIREMENTS.md](../product/REQUIREMENTS.md). Stack (React + Tailwind CSS): [ARCHITECTURE.md](../engineering/ARCHITECTURE.md).

Status: **v2 "Telemetry", proposed in T-021 (2026-12-11), pending owner approval.** v1 was approved on 2026-12-09 from mockups v3 (chat-first with project folders) and the missing-instructions panel (T-002). v2 keeps v1's structure and screen behaviour (Layout and Screens below) and replaces the look: direction, tokens, type, icons and components. Nothing in `src/` changes until the owner approves; the migration is follow-up work in T-021. Any UI change that departs from this file gets a mockup shown to the owner first.

Writing UI? Start with [UI-RULES.md](UI-RULES.md); components are in [COMPONENTS.md](COMPONENTS.md), the build plan in [IMPLEMENTATION.md](IMPLEMENTATION.md), reference screens in [mockups/](mockups/), and the index of design docs in [README.md](README.md).

Brand kit (in this folder): [brand/BRAND.md](brand/BRAND.md) is the full brand book (logo, colour, type, icons, charts, voice, accessibility, do and don't); [brand/tokens.json](brand/tokens.json) holds every token for both themes; [brand/components.css](brand/components.css) is the reference CSS for the base components (`ch-` classes); `brand/logo/`, `brand/icons/` and `brand/providers/` hold the SVGs.

## Direction
An instrument panel for a team of agents. The structure stays: sidebar, chat with the composer at the bottom, context panel on the right. What changes is how each part looks: pure black canvas, big light numbers, thin charts, hairline rules and uppercase section labels, in the spirit of an agent-usage dashboard. No gradients for decoration, glass, emoji or card grids.

Three rules carry the look:
1. **Colour means provider or state.** The one exception is the text of a reply: clickable text and code (T-220, "Syntax and links"). Greys carry the layout. Blue means running. Green, amber and red are state. Each provider has one fixed colour.
2. **Data is the decoration.** Stat cards, sparklines, token bars, heatmaps and agent timelines make the screens feel alive; ornaments don't.
3. **Typography says who's talking.** The orchestrator's replies are serif; everything else is sans, and anything a machine wrote (tokens, costs, branches, paths, ids) is mono.

## Theme
Dark is the product and the default; light follows the same rules for owners who pick it, docs and exports. The theme switch keeps v1's mechanism (`dark` class on `<html>` from `src/theme.ts`) but the default becomes dark, with "Follow Windows" and "Light" in Settings. Set `color-scheme: dark` (or `light`) on the root so WebView2 draws matching scrollbars and form controls.

**Warm dark** (T-028, mockup approved by the owner 2026-12-11) is a fourth choice for owners who find pure black too dark: warm charcoal surfaces (`bg` #262624, sidebar #1f1e1d, cards #30302e), cream text (#faf9f5) and a clay `accent` (#d97757). It is the `dark` class plus `warm`; the `.dark.warm` block overrides every colour and shadow token, so components need no changes. Values live under `"warm"` in `brand/tokens.json`. Dark stays the default.

**Charcoal** (T-029, owner request 2026-12-11) copies the Claude desktop dark palette 1 for 1: main `#191919`, sidebar and panels `#1f1f1f`, composer, cards and dialogs `#303030`, raised fills and the user bubble white at 5%, hairlines white at 10% and 20%, text white at 93 / 70 / 57 / 45%, links `#6aabf1`, focus `#257de0`, clay `#d97757` only for the Claude provider mark. Read from claude.ai's own CSS variables and checked against pixels of the owner's Claude window. Same mechanism: `dark` plus `charcoal`.

## Colour tokens
Full list with usage notes: [brand/tokens.json](brand/tokens.json). Components use tokens, never raw hex. Every text ink passes 4.5:1 on `surface-card` in both themes.

### Neutrals
| Token | Dark | Light | Use |
|---|---|---|---|
| `bg` | `#000000` | `#FFFFFF` | the canvas, main column |
| `surface-sunk` | `#0A0A0A` | `#FAFAFA` | sidebar, context panel, inputs, dialog footers |
| `surface-card` | `#0E0E0E` | `#FFFFFF` | cards, composer |
| `surface-raised` | `#161616` | `#F4F4F5` | hover, pressed, selected |
| `surface-overlay` | `#161616` | `#FFFFFF` | menus, dialogs, tooltips, toasts |
| `line` | `#1C1C1C` | `#EAEAEA` | hairlines, rules, table rows |
| `line-strong` | `#2A2A2A` | `#D4D4D8` | control borders, overlays |
| `text` | `#EDEDED` | `#0A0A0A` | primary text and numbers |
| `text-secondary` | `#B5B5B5` | `#3F3F46` | body, table cells |
| `text-tertiary` | `#A1A1A1` | `#52525B` | labels, nav at rest |
| `text-muted` | `#808080` (4.9:1) | `#6B6B73` | hints, axes, timestamps, placeholders |
| `primary` / `on-primary` | `#EDEDED` / `#000000` | `#0A0A0A` / `#FFFFFF` | the one primary button per region, Send |

### State
| Token | Dark | Light | Means |
|---|---|---|---|
| `accent` | `#3B9EFF` | `#0B6BCB` | running, live, focus ring, output tokens |
| `success` | `#3FCF6E` | `#15803D` | done, merged, passed, good change |
| `warning` | `#F5A524` | `#A16207` | needs review, near a limit |
| `danger` | `#FF6B6B` | `#DC2626` | failed, stopped, destructive, bad change |

Each has a `-tint` token for badge and card backgrounds. State never relies on colour alone: dots come with a word, badges with an icon.

### Providers
One colour per provider, used for chart series, share bars and timeline dots, never for anything else. Logos keep their own colours. The dark set was validated for colour-blind separation on `#0E0E0E`; in light, Strata and FreeLLM come close for some readers, so a provider's colour always travels with its logo and name.
| Provider | Token | Dark | Light |
|---|---|---|---|
| Claude Code, Anthropic API | `provider-claude` | `#D9774E` | `#B4532A` |
| Ollama | `provider-ollama` | `#3BAFA0` | `#00897A` |
| Antigravity | `provider-antigravity` | `#9077EE` | `#6D4FD8` |
| FreeLLM | `provider-freellm` | `#7DA82C` | `#4D7C0F` |
| Strata | `provider-strata` | `#DB5D97` | `#BE185D` |
| OpenAI / Codex, and any provider not set up | `provider-codex` | `#A1A1A1` | `#52525B` |

### Charts
`chart-input` (neutral grey) for input tokens, `accent` for output tokens, `chart-grid` for dashed grid lines, `heat-0` to `heat-4` for the one-hue activity ramp.

### Syntax and links
Code artifacts (T-064) and the code blocks of a reply (T-220) colour code with six tokens, each at least 4.5:1 on `bg`, `surface-sunk` and `surface-card` in every theme: `syntax-keyword` (red), `syntax-string` (pale blue, navy in light), `syntax-number` (light blue; numbers, booleans, constants), `syntax-type` (orange), `syntax-function` (purple) and `syntax-comment` (grey, italic). They are GitHub's own colours, picked by the owner on 2027-01-01 (T-220, mockup `mockups/chat-color-github-compare.html`): GitHub dark in every dark theme, GitHub light in Light. Plain code and punctuation stay `text` / `text-secondary`. Added and removed lines in diffs use `success-tint` / `danger-tint`, never the syntax colours. Short code inside a sentence uses `syntax-number`; its grey fill sets it apart from a file name, which has an icon and no fill.

`link` is for text you can click in a reply: web links (underlined) and file names (with a file icon). It is blue in every theme, also in Warm dark where `accent` is clay.

### Migrating from v1 tokens
| v1 | v2 |
|---|---|
| `surface-page` | `bg` |
| `surface-side` | `surface-sunk` |
| `surface-sunk` | `surface-sunk` |
| `surface-raised` (composer, menus) | `surface-card` (composer), `surface-overlay` (menus, dialogs) |
| `text-primary` | `text` |
| `border` / `border-strong` | `line` / `line-strong` |
| `fill-hover` / `fill-selected` | `surface-raised` |
| `fill-primary` | `primary` |
| provider text-on-tint chips | official logo on a neutral `ch-mark` tile (see components.css); `provider-*` for charts |

## Typography
- **UI: Geist** (SIL OFL), bundled with the app as woff2. Fallback `Segoe UI Variable`, `Segoe UI`, system-ui.
- **Data: Geist Mono**, bundled. Fallback `Cascadia Mono`, `Consolas`. Tokens, costs, branches, paths, model ids, keys, timestamps, axis labels.
- **Orchestrator replies: Newsreader** (SIL OFL), bundled, 16px on 26px. Fallback Georgia. The serif appears only there.
- Weights 300 (big numbers), 400, 500 (labels, buttons), 600 (titles).
- Scale: `stat-xl` 34/40/300, `stat-md` 26/32/300, `title` 18/24/600, `heading` 15/22/600, `body-lg` 14/21, `body` 13/20, `caption` 12/16, `label` 11/14/500 uppercase with .04em tracking, `mono` 12, `mono-sm` 11. Nothing below 11px. Tabular figures wherever numbers line up.
- Sentence case everywhere, except the `label` style used by section headers and stat labels.

## Spacing, shape, motion
- 4px grid: `space-1` (4) to `space-10` (40). Card padding 14×16, screen gutters 24 to 28.
- Radius: `radius-xs` 3 (bars, meters), `radius-sm` 6 (badges, kbd, menu items), `radius-md` 8 (buttons, inputs), `radius-lg` 12 (cards), `radius-xl` 14 (composer, dialogs).
- Borders are 1px `line` or `line-strong`. No shadows on cards; only overlays get `shadow-overlay`. Group content with section headers and space, not cards inside cards.
- Motion: `duration-fast` 120ms for hover and press, `duration-base` 200ms for panels and menus, `duration-chart` 300ms for data. Loops only where something is running (the running dot's glow, striped running segments), off when Windows "animation effects" is off.
- Easing: `ease-exit` for something going away (gentle start), `ease-spring` for something coming back up with a small overshoot. Used by the changed-files bar and its lip (T-097).

## Logo and app icon
The mark is an **orbit**: a core inside a ring, the orchestrator and the work it holds together, with one signal-blue satellite on the ring for the agent that is running. It reads cleanly at 16px. Files in `brand/logo/`. It is proposed to replace the current T-017 app icon once the owner approves; until then the current icon stays. Rules in [brand/BRAND.md](brand/BRAND.md#logo).

## Layout
Window minimum 1000 x 640.
```
| sidebar 240px (drag 200–420) | main (flex) ......... | side panel (per tool, 320 to 1200px) | rail 64px |
```
- **Sidebar** (`surface-side`, right hairline): app name; New chat (outlined); nav items Needs you, Jobs (with running count badge), Roster, Extensions, Usage; a **From Claude** group of its own with Explore and Claude artifacts (T-178, owner 2026-12-26); a **From Google** group of its own with Gemini (Central's own chat over `gemini.google.com` in an isolated WebView2 profile, [mockup](mockups/gemini-chat-native.html), T-210, owner 2026-12-28); **Projects** heading with Collapse all and Refresh icon buttons, then the project tree (T-009, layout approved by the owner 2026-12-09):
  - Level 1, folders: every folder found in Claude Code and Antigravity history, merged across tools and newest activity first. Each row has a chevron, a folder icon (open/closed) and the last path segment, with the full path as a tooltip. The first 8 are shown, then "Show N more folders" (10 at a time, muted) and, once expanded, "Show fewer folders" (T-022).
  - Level 2, tools: one row per tool with chats in that folder, in the order Claude Code, Antigravity, Codex. Each row has a 7px provider-colour dot, the tool name, and a muted count on the right. Tools with no chats there are left out. A muted "Hub chats" row appears once the hub has its own chats.
  - Level 3, chats: the 3 newest titles, then "Show more" (10 at a time, muted) and, once expanded, "Show less" back to 3 (T-022).
  - Open and closed folders and tool rows are remembered (`localStorage`). With nothing saved, the newest folder starts open. The selected chat gets `fill-selected`. Toggle rows carry `aria-expanded`.

  The **Chats** heading (with a chevron that collapses the section, remembered) lists chats that have no folder, each with its provider dot. Read warnings show as small `warning` notes under the tree. The tree scrolls on its own; Settings pinned to the bottom (it opens the Settings pop-up, not a view). A chat whose job is running shows an `accent` dot. Projects remember open/closed state.
- **Sidebar width** (T-022, mockup approved 2026-12-11): a 6px `role="separator"` handle on the right edge; a 1px `accent` line on hover and while dragging (2px when keyboard-focused). 200 to 420px, double-click or Home resets to 240, arrow keys move 16px; remembered in `localStorage`.
- **Main**: header bar 44px with breadcrumb `project / chat title` (project part in `text-muted`) and a `…` menu for project settings.
- **Artifacts panel** (T-064, mockups approved 2026-12-12): in chat, artifacts open in the side panel's tools (T-151, below); in Jobs this panel slides over the job detail as a drawer (`shadow-overlay`). Default width half the window, 420px to window minus 560px, left-edge handle like the sidebar, remembered in `localStorage`. Header: a TabStrip of open artifacts (closable, arrow keys), then ghost icon buttons Copy, Download, Open in the Windows app, Full screen and Close all. Full screen covers the window; Escape leaves it. Each artifact's code loads only when it is first opened, and closing its tab frees it. Phase 1 kinds: code, changes (diff), files, terminal (a real shell in xterm.js: header with shell and folder, a red labeled Stop button only while a command runs, Clear screen, a "The agent ran" disclosure with Type, Run and Copy per command, and Send selection to chat), history (git). Phase 2 (T-066): browser preview (toolbar with back, forward, reload, address bar and device sizes; Console, Network and Elements tabs below the page) and live component (code next to the rendered component, Props JSON with preset Segmented, a "Sandbox: no network, no files" badge and a status bar with render time and errors). The previewed page and the component keep their own colours: only the chrome around them uses tokens. Phase 3a (T-068), picked by file extension: data tree (JSON/YAML: tree, Raw, Table; a 256px side column with Validation and Selected), SQLite (tables column, SQL editor, results table, "Read only" badge), spreadsheet (formula bar, grid with sticky letters and row numbers, sheet TabStrip and Sum/Avg/Count at the bottom, an optional bar chart card) and Mermaid diagram (source, diagram on a dotted `bg` canvas, zoom pill bottom right). Values or cells changed since the previous version use `success-tint`; selection uses `accent-tint`; Mermaid gets its colours from the theme tokens. Phase 3b (T-069): document (outline column, the page as a `surface-card` sheet in Newsreader with Geist headings, a 240px Suggestions column with Reject (danger) and Accept per change plus a comment box for the agent; Read/Edit Segmented for Markdown, Word is read-only), PDF (thumbnails, pages on white `artifact-paper`, Find with hits in `warning`, the current hit in `accent`, zoom menu, page pill) and slides (numbered thumbnails, the slide on the sunk stage, speaker notes below, Present full screen). Inserted words use `success-tint`/`success`, removed words `danger` with a strike. PDF pages and slides keep the file's own colours. Phase 4 (T-070): image (checker, dark or light backdrop; View, Before ↔ after slider and Side by side Segmented when a previous version exists; a 224px side column with Details, Sizes 16 to 48 and Background), design system (sections column; colour swatch cards with contrast checks marked with an icon and AA wording; type, spacing, radius, shadow and sample components drawn with the file's own values; changed tokens ringed in `success` with a "changed" badge) and design canvas (dotted `bg` canvas, Select/Pan/Comment tools, dashed flow lines, a minimap pill bottom right, comment pins in `surface-overlay` and a Comments column, changed screens ringed in `success`).
- **Team budget card** (T-144): under the reply while handoffs wait. The alert icon and what happened, the handoffs behind a disclosure, one primary button (Add 500k and continue), two others (the chat's model finishes, Start fresh with handoff) and Dismiss.

- **Side panel and rail** (T-151, mockup `mockups/side-panel-redesign.html` approved 2026-12-23): on chat screens, one panel between the chat and a 64px rail at the window's right edge. It replaced Activity and the tabbed side panel (T-077), which hid each other.
  - **Rail** (`surface-sunk`, left `line-strong` hairline): the panel switch level with the headers, then five tools, each an 18px icon over its 11px name: Overview, Changes, Files, Terminal, Browser. Every tool showing in either half is pressed. Pressing a shown tool removes it (closing the lower half, promoting the lower half when the upper is removed, or hiding the panel for the last tool); pressing a hidden tool replaces the top half. Dragging a rail button (more than 6px) onto the panel reveals two drop areas ("Show here" and "Show below") without counting as a press; Escape cancels. It speaks while the panel is closed: Overview's icon is a ring of the context used (`ShareRing`), Changes counts the files changed in this chat, and a live dot means a reply or background task is running (Overview) or the chat's agent opened a page the owner hasn't seen (Browser). The same is in each button's name and tooltip. Shortcuts: Ctrl+Shift+A, D, F and B, Ctrl+` for Terminal, Ctrl+\\ for the panel.
  - **Model button** (T-232, mockup `mockups/local-model-rail-window.png` approved 2027-01-02): a rail button below Browser, behind a 36px hairline, whose label is the local models' state: No model, Loading, Unloading, In use, Loaded, Needs you, Failed. Blue marks Loading and In use, green is Loaded, amber is Needs you and red is Failed, always with a dot or icon beside the colour. With several models it shows the most important state, in this order: Needs you, Failed, Loading, Unloading, In use, Loaded. A click opens a 330px pop-up, `role="dialog"`, titled "Models on this computer", with one row per model: provider logo, name, state, memory, context, who uses it or when it unloads, and Unload for a model nobody uses (no Unload for a model started in the Strata app); it closes on Escape, an outside click or the button, and closing it hides failed loads until they fail again. The button hides when neither Ollama nor Strata is installed.
  - **Panel**: shows one tool, or two stacked tools separated by a draggable horizontal `role="separator"` (20% to 80%, default 55%, 4% arrow-key steps, double-click or Home resets). Each half has its own header (56px top, 44px lower) with the tool's name as a menu button to switch that half (choosing the other half's tool swaps them), Copy, Download and Open in the Windows app for the open item (or Overview's section menu when showing Overview). The top header adds "Show a second tool below" (hidden while split) and Fill the window (Escape goes back; the rail stays); the lower header adds "Move to the top half" and "Close this half". Below each header sits a `TabStrip` when the tool has more than one thing: Changes always has Uncommitted and History, then opened commits; Files has All files, then opened files; Terminal and Browser have a `+` for one more, numbered from 2, and a running dot marks a terminal whose command still runs; Overview gets tabs for the task and agent logs opened from it. Closing a tab shows the one to its left; a terminal with a running command and a file with unsaved edits ask first. A terminal that is opened or picked gets the keyboard. Bodies stay mounted in one CSS grid without moving DOM nodes, so terminals, unsaved edits and web pages survive moving between halves.
  - **Status bar**: 32px on `surface-sunk` with a `line-strong` top hairline at the foot of the panel, shown when a chat is open and Overview is in neither half. Left to right: Working m:ss or Finished, "N in background" when tasks run, "Plan done/total" when there is a plan, "Context N%" (`warning` from 75%, `danger` from 90%, with the alert icon), and the chat's cost or tokens on the right (opens Overview). Pressing one of the others opens a popover above the bar with the same section Overview shows; Escape or a press outside closes it and returns focus to the button.
  - **Widths**: each tool keeps its own (Overview 360, Terminal 520, Files 620, Changes and Browser 640px to start); while split, the panel uses its own saved `"split"` width (defaulting to the wider of the two tools). Under 600px, Changes folds its file list, puts its buttons on a second line and shows file names without their folder. The left edge drags; double-click or Home resets it; dragged almost shut, the panel hides. The chat always keeps 380px.
  - **It never opens or changes by itself**, and it stays as it is when the chat changes; only the tab in front belongs to each chat. Central starts on Overview. A shell or a page starts only when the owner asks for one.
  - **Below 1200px** window width the panel starts hidden and slides over the chat (`shadow-overlay`, chat dimmed behind); its rail button, a click on the chat or Escape closes it.
  - **Overview** is a stack of `PanelBox`es, 10px apart: outlined with a `line` hairline, no fill, each folded by its title, which keeps a short summary ("2 in background", "4 files"). Hairlines split the blocks inside a box; no box sits in a box. The settings button in the panel's header hides and shows sections. For an open chat: **Context, Now, Team, Result, Setup** (see "Live chat context"). With no chat open: This computer (with a local model picked), Plans and Team for this chat.
  - **Home's team** (T-144, T-165), "Team for this chat": a menu of the teams and "No team" for the next new chat, then who leads (the model picked for it), then one line "4 can help" with their mascots that opens to the members. Members that can't work are only counted, with the reason in the Roster. With teams off for chats it says so and offers to turn them on.
  - **Team row** of an open chat: the team, its lead, a Meter of the team's tokens, one row per member that worked in it, and the build job started from it. It replaced the separate Subagents and Team rows. A subagent whose local model is loading says "Loading its model", and one that waits for the owner says "Needs you to load its model".
  - **Home's plans** (T-143, T-165): one line per signed-in plan, Claude Code first: its logo, name, a thin bar and the share used in the window closest to its limit (amber from 75% used, red from 90%, with the alert icon). It opens to one line per window ("5h", "week" or "month") and when each resets. The box's title says "All have room", "One is nearly used up" or "One is used up". Shown as used, like the composer's usage chip. A plan or window that isn't there is left out, and the section hides when no plan is signed in.
  - **Home's local model** (T-165): one line with the model, its state or "May not fit", and a short Load button; it opens to the memory bars.
  - **Jobs screen**: no side panel. Artifacts open as a drawer over the job detail (`shadow-overlay`, `ArtifactPanel`, a `TabStrip` header), as before.
  - Artifact bodies, full screen (Escape leaves it) and lazy loading are unchanged from T-064 and T-066: code, changes (diff), files, terminal, history (git); browser preview (toolbar with back, forward, reload, address bar and device sizes; Console, Network and Elements tabs below the page) and live component. The previewed page and the component keep their own colours: only the chrome around them uses tokens. The terminal is a real shell in xterm.js (T-076): header with shell and folder, a red labeled Stop button only while a command runs, Clear screen, a "The agent ran" disclosure with Type, Run and Copy per command, and Send selection to chat. Agent log (T-084): one build-job agent's live log, read only, opened from an agent line in the chat panel's Team row.

## Screens
Screen behaviour is unchanged from v1. Read the v1 token names in this section through the migration table above; visuals follow the v2 tokens and components. The mockups shared for T-021 show every screen in v2.

### Home (T-165, mockup approved by the owner 2026-12-25)
What a new chat shows above its message box, as wide as the box. Mockup: `mockups/home-redesign.html`.
- **A greeting line, then one sentence** (Answer) with at most one button. In this order: what waits for the owner ("A task is waiting for your OK", "3 things are waiting for you"), a used-up plan of the picked model ("Claude Code is paused until 7:51 PM"), a job that ended while the window had no focus, what runs ("A job is running, 3 of 8 tasks done", with its TaskStrip), else "Nothing needs you" and the last finished job. The other things going on are lines under it, five at most.
- **Three numbers in one quiet line**: tokens today, API spend in 7 days, tasks merged. Each opens its tab.
- **Pick up where you left off**: the six newest chats, then ten more at a time, for all projects or the folder picked in the box. Chats of build jobs are left out. A row opens the chat and says "Needs you" or "Working" in place of its age. Its chevron opens the last message and answer in place, with Open chat and New chat in that project. Under 576px the project moves below the title.

### Chat
- Your messages: right-aligned, max 80% width, `fill-selected`-weight grey bubble (`bg-black/5` / `bg-white/[.09]`), `rounded-xl`, `px-3 py-2`, sans 14px.
- Assistant messages: full width, no bubble, serif 14px, rendered as Markdown (COMPONENTS.md "Markdown", T-026): bold, lists, headings, inline code in mono, code boxes, tables, links.
- **Job card** inside the conversation when a build job is linked to the chat (T-020, mockup approved 2026-12-10): `border-strong` outline, `rounded-lg`, `max-w-[540px]`, title with activity icon in `accent` (or `success`/`danger`), "x of y tasks" on the right, a 5px progress bar, status line, and buttons **Open job** and **Cancel job** (while running). Triggered from a right-aligned **Start build job** secondary button in the 44px chat header whenever a project folder is known.
- **Composer**: `surface-raised`, `border-strong`, `rounded-xl`, at the bottom with 14px side margins. Placeholder "Reply to your assistant". Control row: **model picker**, **thinking picker**, attach, then Send (`fill-primary`, arrow-up icon) on the right.
- **Model picker** menu groups models by how they're paid for: "Claude Code (plan)", "Antigravity (quota)", "Local" (Ollama, Strata), "API (billed)". A provider that isn't set up shows "add key" or "not installed" in `text-muted` and opens its setup. The choice is per chat; a project can set the default.
- **Thinking picker**: Off, Low, Medium, High, Max (only the levels the chosen model supports are shown).

### Continued chat (T-010, mockup approved by the owner 2026-12-10)
An imported Claude Code or Antigravity chat, replied to from the hub. Mockup: the `t010_continued_chat_view_mockup` widget in the T-009 session.
- **Header**: breadcrumb, then the tool chip; while a reply runs, a 7px `accent` running dot (the 1.6s fade, off with reduced motion) and "Running m:ss" in `text-muted`, `role="status"`.
- **Conversation**: history first, then this session's live items. A reply shows in the order it came: its messages, and a [WorkLine](COMPONENTS.md#workline) for the steps and thoughts between them (T-207, replaces the text-only view of T-026). Refused steps still show, as muted mono lines reading "Refused: <tool> <detail>" in the same style. The reply streams in the serif voice. The list is `aria-live="polite"`.
- **Thinking** (T-062, mockup approved by the owner 2026-12-12; in the work line since T-207): the model's reasoning shows in the reply's [WorkLine](COMPONENTS.md#workline). While the agent thinks between steps, the line reads "Thinking…". The text opens under its step, and shows in full in the Everything view. Saved chats keep it ("Thought" when the time isn't known). Shown for Claude Code (which the hub runs with thinking summaries on), Anthropic API chats on models that always think, and local models that stream their reasoning (Ollama's `thinking`, OpenAI-compatible `reasoning_content` or `reasoning`). Never sent back to a model or into a handoff.
- **End lines** (13px): "Stopped. Everything <tool> started for this reply was closed." in `text-secondary`; "Failed: <reason>." in `danger` followed by "Send the message again to retry." in `text-secondary`.
- **Antigravity history** (T-024): decoded from Antigravity's own files, so it shows like Claude Code's. Only if a file can't be read does the note (`surface-sunk`, `rounded-lg`) say "Earlier messages of this chat stay in Antigravity; the hub can't read them." For a chat started in the Antigravity app, the composer is replaced by a `surface-raised`, `border-strong`, `rounded-xl` note: "This chat was started in the Antigravity app. To reply here, the hub continues a copy of it." with a secondary **Continue a copy in the hub** button. It opens a confirm dialog ("Continue a copy in the hub?", Cancel / **Copy and continue**) that says the app's chat stays as it is and replies go to the copy only (mockup approved 2026-12-11).
- **Composer**: placeholder "Reply in this <tool> chat". The control row has the **permission picker** in place of the model and thinking pickers (the chat keeps its own model), then "Runs in <cwd>" (11px muted, path in mono, truncated with a tooltip). Enter sends, Shift+Enter adds a line. While running, Send becomes a secondary **Stop** button (stop icon, `aria-label="Stop"`) with the output token count beside it ("1.2k tokens", tabular numbers).
- **Permission picker**: shield icon plus the current choice; its menu opens upward, headed "What the agent may do without asking", with radio items and a hint line each: Auto (edits and safe commands run, only risky ones ask; the default, with a "Recommended" badge, T-209), Accept edits (edits run, commands ask), Ask every time (asks before each edit and command, T-065), Plan only (reads and plans, changes nothing) and, below a line, Full access (nothing is checked). The choice is remembered per chat.

### New chat (T-011, mockup approved by the owner 2026-12-10)
Starting a fresh Claude Code or Antigravity chat from the hub (`New chat`, `chat === null`). Mockup: `t011_new_hub_chat_mockup`.
- **Header**: "New chat", joined by the 7px `accent` running dot and "Running m:ss" timer once the first message is sent.
- **Empty state**: centered prompt "What are we building?" in serif 18px, with "Pick a model and a folder, then ask." in `text-muted`.
- **Composer**: placeholder "Reply to your assistant". Control row has four upward-opening pickers:
  - **Model picker**: grouped by how it's paid for — `Claude Code (plan)` (Fable 5.2, Opus 5.5, Sonnet 5.5, Haiku 5.5; or "Claude Code isn't installed."), `Antigravity (quota)` (families from `agy models`, with "via Antigravity" hint on Claude models), and `Local / API` (T-033, mockup `local_api_chat_mockup` approved 2026-12-11): one block per source (Ollama, Strata, FreeLLMAPI, Anthropic API, OpenAI API), its name as a muted 12px line, its models with a "local", "free" or "per token" hint; a source with nothing to list says why in that line ("Strata: Strata isn't running.", "OpenAI API: No key saved. Add one in Settings > Providers.").
  - **Folding** (T-033, mockup `collapsible_model_groups_mockup` approved 2026-12-11): each group heading has a 12px chevron and folds or unfolds on click, Enter or Space, without closing the menu. A folded heading shows the current pick if it's inside, else "N models", at the right. Folds are remembered (`hub.modelGroups`).
  - **Engine picker** (T-033): tool icon, shown only for a Local / API model. Menu headed "How this chat runs": **Claude Code tools** ("Reads, edits and runs commands in the folder"; disabled with the reason for OpenAI API) and **Plain chat** ("Text only, saved in the hub. Any model."). Plain chat hides the permission picker.
  - **Thinking picker**: shown when the chosen model family offers levels (Low, Medium, High, Extra high, Max).
  - **Permission picker**: same modes as continued chats. A new chat always starts on Auto (T-209).
  - **Folder picker**: right-aligned upward menu listing the top 8 sidebar project folders (name + mono path hint) plus "Choose folder…" opening the system folder dialog; defaults to the last viewed project's folder when changing projects.
- While waiting for the tool's `init` line, live replies stream in the conversation area under a temporary key; once the chat id arrives, the view transitions seamlessly into a continued chat.

### Jobs
Redesigned in T-161 (mockup `mockups/jobs-redesign.html`, approved 2026-12-24). One column, at most 1600px wide. Two pages: the list of jobs, and one job over the full width with a back arrow. The tab opens on the list and remembers the open job while Central runs.
- **List, the answer first**: "One job is waiting for you" (amber alert, with its name as a button), "2 jobs are running" or "Nothing is running". Then **Now** (jobs that wait for the owner first) and **Earlier** (five, then "Show more"). One row per job: state icon, title, folder, a TaskStrip with a word ("3 of 8", "Needs you", "1 failed"), and its time or age. Search and a filter appear with more than eight jobs. New job is in the header.
- **Job header**: back arrow, title, a Segmented (Tasks, Activity, Review, with the amber "waiting for you" marker), and Cancel job or Start again. Cancel job asks first.
- **Tasks view, the answer first**: "2 agents working, 3 of 8 tasks done", "Backend builder needs you", "Finished, but one task failed", "You cancelled this job". While the review and QA gate asks for something, its GatePrompt is the answer, with the steps and the buttons; a blocked task comes before a reviewer that is merely running. Cancelled is grey, because it was the owner's choice; red is only for failures.
- **Facts line**: folder, time, tokens, cost against its limit (amber with an icon from 80%, red from 100%). Details opens the goal in full, branch, folder, team, tokens, billing, memory and History.
- **The board**: Next, Working, Checking and Done, separated by hairlines instead of boxes. Needs you (first, amber), Failed and Cancelled only show while they hold a card. Tries that were replaced by a later one don't show and don't count as failures. A working job keeps its four columns so cards can be seen moving; an ended one drops the empty ones and Done takes the free width. A card has the title (two lines), what its agent does right now (blue), the provider's logo, the agent and the time. Long columns show three cards (eight once the job has ended), then "Show more". Below 672px the columns stack.
- **An opened task** sits under the board: why it waits with its actions, its result, its agent's output, Take over or Hand back, Stop agent (asks first), Changes, Files, and one muted line with model, tokens, cost, memory and who chose the agent. Take over puts the owner's shell in place of the output. A job opens with the task that needs the owner already open.
- **Activity view**: the Timeline of the agents that worked, then the output of everyone, or of the agent picked in the timeline. Output follows new lines only while the reader is at its end.
- **Review view** (same mockup; the owner asked to keep some of the older look): the answer with its buttons first, the same as in Tasks while review or QA asks for something, then finish, create the pull request, GitHub's checks and Merge (never the primary button, asks first).
  - **Strip**: five cells in one frame (Review, QA, Pull request, CI, Merge), each with an icon, a word and a short detail, and a line under the current step. On narrow pages one line per step.
  - **Who and Details**: who reviews and who writes; Details has the Review and QA switches of this job, models, limits, the reason the owner accepted the work, and the branch.
  - **One section at a time** behind a Segmented, opening on the one the step is about; the owner's choice holds until the job moves on. **Changes**: the diff at full width, growing into the window, with buttons above it for whose changes they are: each task that waits for review, or "Merged so far". It opens on the work under review. **Comments**: framed cards with author, model, severity and status badges, must-fix first; fixed or dismissed ones folded; then the rounds. **Checks**: CI on GitHub and QA on this PC, a failed check open with its log, one line when all passed. "Hand to an agent" on a failed GitHub check shows the exact text, then puts it in the message box of a new chat in the job's folder; the owner sends it. **Pull request**: account, title and description before, the pull request's card after.
  - **Messages to the agent** (Send instructions, Send back): the window shows the whole text the agent gets, with the branch its work is on.
- **Screen readers**: opening a job moves the focus to its title. A change of the answer is announced once ("QA is running, 1 of 6 checks done"); agents' output is never announced, only read on demand. Parts of a row that only space separates have a hidden comma between them.
- **Keyboard**: arrows move between the cards and between the rows; Esc closes the opened task, except inside a shell or a dialog.

### Roster
- The one place for the owner's teams, in chats and build jobs (T-144). Redesigned in T-160 (mockup `mockups/roster-redesign.html`, approved 2026-12-24). Switches save by themselves; a member's form saves on Save. Editing the built-in team makes the owner's own copy, and it takes its place.
- **Header**: at least 56px tall, hairline below. Title, a Segmented with two views (Team, Chat limits), Add member. One column, at most 1600px wide.
- **Team view, the answer first**: a check icon and "All 5 members can help in chats" or "4 of 5 members can help in chats". An amber alert icon when members can't work or are out of quota, with their names as buttons that open their row. A plain line when the team is off in chats or has no members.
- **Below it**: the teams side by side in a Segmented (a dropdown for more than five), "Default for new chats" or Make default, team actions (new, rename, duplicate, delete, refresh), and the switch "Use in chats".
- **Members**: one ExpandRow each. The provider's logo, name (with "x2" for copies), what it does ("Writer, edits files"), the exact model in mono with its effort, and its quota or cost ("41% quota left", "On this PC", "$ per use"). An amber alert icon with "Can't work" or "Out of quota" instead when something is wrong. Then a switch for chats, disabled while chats don't use the team or the member can't work. Billed members start switched off. The exact model always stays in sight; on narrow pages it sits under the name.
- **The open row is the form**: Name, Job, Provider, Model (or another model by name), Effort, Copies, and the harness under "Build job options". Save changes and Discard light up with the first change. Duplicate and Remove are at the end. Save, Add, Duplicate and Remove offer Undo. Leaving a form with unsaved changes asks first. Add member opens the same form as a new row.
- **Load settings** (Strata members): under the fields, one sentence says how the model loads ("Loads by itself when a chat needs it, with 128K context, leaving room for your work."), then the memory it needs and what is free, or that it is loaded now. "Load settings" unfolds one line per setting: a name, a few words and a switch or select. They belong to the model, so its members share them, and Save changes covers them too.
- **Load pop-up**, when the owner starts a Strata model or a subagent waits for one: the same lines in a Dialog, starting with who needs the model. A waiting subagent's model can't be changed there; "Don't load" turns it down.
- **Build jobs only**: the build job lead, one row of the same kind, without a chat switch.
- **Chat limits view**, for all teams: a sentence with the limits, then one row each for working at once, token budget, what happens when it runs out, and automatic merging.

### Usage
Redesigned in T-157 (mockup `mockups/usage-redesign.html`, approved 2026-12-24). Two views, switched by a Segmented beside the title: **Overview** and **Memory**. On the right, when the limits were read and Refresh. Always one column, at most 1600px wide; it fits one 1280 x 800 window, and in a taller one the bar chart grows from 184px to at most 440px into the spare height. Nothing is added on big windows: a two-column and a fuller layout were tried and dropped as too busy (owner, 2026-12-24).
- **Plan limits**: first the answer in one 20px sentence with a check or alert icon: "All plans have room", "X is close to its limit" (from 75%) or "X is paused until 7:51 PM", and below it the share used and whether it lasts until the reset. Then one ExpandRow per plan or model pool, Claude Code first: logo, name, and for the 5-hour and the weekly (or monthly) window a PaceBar, the share **used** (as on Home; amber from 75%, red from 90%) and the reset. The mark on a bar is the share of the window's time that has passed. An opened row says the pace in words, with Show its tokens and, for Claude Code, Check now. Providers without a reading share one muted line.
- **Tokens**: the period picker sits in this section's header, since only this section follows it. Two figures: tokens (in and out) and the cost billed to API keys; plan use and billed cost are never added into one number. Then one chart and one list side by side (stacked on a narrow page). The chart is HighlightBars (by hour for Today, by day, by week for an All range over 60 days) or, under "Time of day", the Heatmap. The list is ShareRows by Provider, Model or Chat with how each was paid, five first. Pointing at a row previews its part of the chart, clicking keeps it, and a button above the chart clears it. A chat counts its subagents and every model it used; deleted chats and tokens outside a chat share one row.
- Times are the PC's local time: "Today" starts at local midnight (the UI sends it to the core), and the core returns 15-minute buckets that the UI groups into local hours and days.

### Settings (pop-up, T-027, mockup approved by the owner 2026-12-11)
Like Claude's settings: a card over the dimmed app (`bg/70` backdrop), not a page. 920 x 680px at most (shrinks with the window), `surface-overlay`, `border-strong`, `rounded-2xl`, `shadow-overlay`, `role="dialog"` with a focus trap.
- Left (200px, `surface-sunk`, right hairline): "Settings" title, then NavItems for Appearance, Build-job workers, Job limits, Providers; "settings.json, Windows Credential Manager" in muted mono at the bottom.
- Right: one section at a time, scrolling on its own, with its SectionHeader; a ghost X (Close settings) top right.
- **Appearance, custom themes** (T-030, mockup approved by the owner 2026-12-11): below the Theme switch (which gains a "Custom" choice) a "Custom themes" block lists the saved themes (thumbnail of the background or the base colours, name, base, Use or "In use", Edit, Delete) and a "New custom theme" button. Edit opens an inline editor: Name, Base colours (Dark, Warm dark, Charcoal, Light), Background (Choose, Replace, Remove, preview), "Show background in" (Chat area, Sidebar, Side panel), Dim 0 to 90% and Blur 0 to 20 px, and, once a background is set, Position (T-031): Sideways and Up/down −50 to 50% of the window and Zoom 50 to 200%, with Reset position, so a part of the picture hidden behind a solid area can be moved into view or the whole picture fitted. The background is one full-window layer behind the app; each chosen area becomes see-through with a wash of its own colour at the Dim strength.
- Opens from the sidebar's Settings row and Ctrl+, (on Appearance), and from Jobs' limit links (on Job limits). Closes with Esc, the X or a click on the backdrop. Changes save as they are made, so there is no Save button.

### Extensions (T-005)
Approved from mockup v2 (layout) and the preview-dialog and add/edit-form mockups (owner, 2026-12-09). Redesigned in T-159 (`mockups/extensions-redesign.html`, approved by the owner 2026-12-24): no context panel, no drawer, no grid.
- Header (at least 56px, hairline below): "Extensions", a type switch (All, MCP servers, Plugins, Skills, Agents, Connectors), when it was last scanned, or "3 of 31 match" while filtering, then Rescan, Backups and Add.
- Under the header: one column, at most 1600px wide, that scrolls.
- The answer first: a check icon and "29 of 31 extensions are on", with the names that are off as buttons that open their row (three names, then "and 4 more", which shows only what is off). When the scan could not read a file: an amber alert icon, "A file could not be read" and the reason.
- Search box ("/" focuses it, Esc clears it) and a switch by tool with the tools' logos. Search matches name, description, type, tool, plugin and "provides", and marks matches in grey.
- One section per type, with a SectionHeader that carries the count and how many are off. Sections fold and the choice is remembered. A section shows five rows, then "Show N more". Picking a type or searching shows every row.
- Items that come with a plugin are listed inside that plugin's details. Their own section leaves them out until "Show N that come with plugins" at its end, or a search.
- Row (`ExpandRow`): the tool's logo, the name, a one-line description, then a switch, or "On", "Off" or "Read-only" in muted text. The type and the tool name are not repeated. Up and Down move between rows, Esc closes the open one.
- Details open in place: About, From, Defined in (the path in mono), Provides, Inside (what a plugin brings), Agents can use it (a switch per tool, MCP servers only) and the read-only reason. Then Edit, Show in folder and Remove or Uninstall.
- **Preview dialog** (every write): title ("Turn off gateway"), one line on when the tool picks it up, "File to change" in mono, the masked diff in a mono box (`+` lines `success` on its tint, `-` lines `danger` on its tint), "Env and header values are hidden: ••••• means unchanged.", the command for plugin installs, notes, a "Backup first" box with the backup path, then Cancel and **Back up and save** (primary). After saving, a toast at the bottom: success dot, the message, "Backup kept.", and **Undo** when offered.
- **Backups dialog** (T-008, approved mockup): per config file, a tool chip and the path in mono, then rows: what changed (or "Backup"), the local time, "Undo available" in `success` while Undo still works, and a secondary Restore button that opens the preview dialog. The footer note says Restore brings back only the extension settings.
- **Skill and agent off switch** (T-008, approved mockup): the preview dialog labels the path "Folder to move" or "File to move", shows the old path as a `-` line and the new one as a `+` line, has no backup box, and notes that nothing is deleted.
- **Add/edit dialog**: "MCP server | Plugin" switch (add only); "Add to" tool chooser (Codex muted while not installed); Name and Type (Command or URL); Command plus "Arguments, one per line" (mono), or URL; Environment (and Headers for URL servers) as key/value rows where stored values show "••••• kept" and are never shown again; Cancel and **Preview change**. Plugin tab: tool and one plugin field, then Preview install.

### Project instructions (no file found)
In the context panel or as a dialog from project settings:
- Warning box: "No CLAUDE.md or AGENTS.md" with one line on why it matters.
- Option rows (`rounded-lg`, hairline, hover fill; selected row gets an `accent` border and tint): "Write one with your assistant"; then "Or import from": Claude, Codex, Antigravity, Another project. A source that isn't on the PC is muted with "Not found on this PC".
- Preview pane: Save as (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md`, or both CLAUDE.md and AGENTS.md, the default), the file in mono, a note when the source is a global file already loaded by that tool, then Edit with assistant and Save file (primary). Not now dismisses it.

### Memory (T-063, mockups approved by the owner 2026-12-12)
RAM of the hub app, its agents and local models, sampled every 5 s by the core (private working set, as Task Manager shows it).
- **Usage > Memory** (its own view since T-157): two figures (what Central, its agents and local models use; what is free), one bar of the whole RAM split into Central, Agents, Local models, Other programs and Free with a note under each (Central turns amber with an alert icon over its 200 MB budget), then one row per process tree: logo, what it is, a thin grey bar, MB and peak. Finished runs stay a minute, marked "ended". The last hour (StackedArea) is behind a folded section title. Off Windows a Callout says readings aren't available.
- **Chat**: while a reply runs, the working line ends with a cpu icon and the reply's RAM ("252 MB", mono, right-aligned). The "Worked for" line adds "peak 321 MB RAM". Only replies that run a process (Claude Code, Antigravity, Codex) show it.
- **Jobs** (T-161): an opened task whose agent runs says its RAM in the muted line at the bottom; a job's Details say what all its agents use now.

### Live chat context (T-072 to T-084, boxes since T-151)
An open chat's Overview, top to bottom:
- **Context**: the share used as the one big number (neutral ink, `warning` from 75%, `danger` from 90%, with a "High", "Nearly full" or "Full" badge), the tokens left, one stacked bar and the list of parts. Claude Code's own categories are grouped into System and tools, Connectors, Rules and skills, and Messages; before it reports them Central knows only Chat text and Everything else. The bar uses chart colours 4, 2, 3 and 6 in that order, so neighbours stay apart for colour-blind readers; pointing at a part dims the others. While the window is unknown it shows the tokens used. The title folds the list. **Compact chat** is a visible button and turns primary from 75%; chats that can't be compacted offer **Reset with handoff** instead. View handoff and Refresh are in the "..." menu.
- **Now**: "Working 0:42" or "Finished 1:12", the last three steps (All N steps opens the rest); background tasks with their age and Stop, only while something runs (T-073); the plan with a thin bar, only when there is one (T-083); This computer for a local model.
- **Team** (T-084, T-144): the team and its lead with Edit, the budget, and a build job started from the chat with its progress and agents. **One row per member** that got work (T-156, mockup `mockups/team-list-proposal.html`, approved 2026-12-23), working ones first, then the newest: status dot, logo, name and number of runs, then its latest state, failures, access and total tokens. It opens to its runs, newest first, each with its title; a member with one run opens that at once. What is running shows without opening the row. A run, or an agent of the job, opens its log as an Overview tab.
- **Result**: Review changes with the lines added and removed, then the changed files (a file opens its changes), then files the agent wrote that git doesn't list. Five are shown, then "Show N more". Counts only what changed since the chat was opened here.
- **Setup**: `LedgerRow` lines that open in place: This chat (cost, tokens, tokens per turn, memory, models, and what subagents used), Plan limits, Environment, Rules (T-133) and Connectors with Reconnect (T-074).

## Components
Reference CSS: [brand/components.css](brand/components.css). Each has a live preview and guidelines in the design system shared with the owner for T-021. In `src/` they become shared React components in `src/ui/` (follow-up), replacing the per-file class strings.
- **Button**: primary (one per region: Run job, Send, Merge), secondary (default), ghost (rows, toolbars), danger (Stop job, Delete worktree); 32px, 28px small; icon-only buttons are square with an `aria-label`. Busy state swaps the icon for a spinner and the label for "Merging…". Never a blue fill: blue means running.
- **Inputs**: Field (label above, hint or error below, mono variant for keys and paths), Segmented (time ranges, view modes), Chip (filters with counts), Switch, Checkbox, Choice card (radio with a sentence), Menu (grouped, with provider marks and shortcuts), Composer (project, model and worker pickers, spend against limit, Send).
- **Status**: Badge (neutral, or tinted state with an icon; delta pills green for good and red for bad whatever the direction), StatusDot (running, review, done, failed, idle, queued, always with a word), ProviderMark (official logo on a neutral tile, 24px and 36px), Meter and step meter (turn amber past 80%).
- **Layout**: SectionHeader (uppercase label plus hairline rule), StatCard (label, big number, delta, sparkline), DataTable (34px rows, mono right-aligned numbers, thin provider share bars), JobCard (state, title, workers, steps, branch, cost; review cards carry Merge and Diff), NavItem (sidebar rows, recent chats with live dots).
- **Feedback**: Dialog (the question names the thing, buttons repeat the verb), Toast (one sentence, at most one action), Tooltip, EmptyState (fact plus next step), Message (owner bubble, mono tool steps, serif reply).
- **Charts**: Sparkline, HighlightBars (grey bars, the picked part in its provider colour), PaceBar, Heatmap, Timeline (agent Gantt with a now line), QuotaRing. Every chart has hover tooltips and a legend when it has two or more series; one y-axis only.
- **Icons**: the hub's own set, 45 icons on a 24px grid, 1.6px stroke, round caps (`brand/icons/`), replacing Tabler. Providers use their official logos (`brand/providers/`, from Lobe Icons, MIT; trademarks of their owners) on a neutral tile, never recoloured; Strata, which publishes no logo, uses a hub monogram, and Central API uses Central's own mark. 16px in navigation, 14px in buttons, 12 to 13px in dense rows, coloured with `currentColor`.

## Accessibility
- AA contrast for every text pair in both themes; icons and control borders 3:1.
- Visible focus ring (`shadow-focus`, `accent`) on every interactive element; full keyboard use: Ctrl+N new chat, Ctrl+K switch chat, Enter send, Shift+Enter new line, Esc closes menus.
- Status is never colour-only: dots come with a word, badges with an icon, timeline segments with fill and outline.
- Live log and job status use `aria-live="polite"`.

## Copy
Sentence case, verb-first buttons ("Run job", "Merge into main", "Delete worktree"), no "please", no exclamation marks. Name the thing ("Job #142 merged into hub/job-142"). Errors say what happened and what to do. Costs and tokens always carry units ("$3.10", "412k tok"). The UI never says "I"; only the orchestrator speaks in first person, in chat.

## Open
- Font bundling: Geist, Geist Mono and Newsreader as woff2 add about 300 KB to the installer; check idle RAM stays under the 200 MB release limit after the migration.
- Window chrome: native Windows title bar for now (decided in T-001); a custom black title bar would match v2 better and can come later.
