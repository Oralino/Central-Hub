# Design

Owns: how Central looks: layout, colour, type, components and states. What each screen must do: [REQUIREMENTS.md](../product/REQUIREMENTS.md). Stack (React + Tailwind CSS): [ARCHITECTURE.md](../engineering/ARCHITECTURE.md).

Status: **v2 "Telemetry", proposed in T-021 (2026-12-11), pending owner approval.** v1 was approved on 2026-12-09 from mockups v3 (chat-first with project folders) and the missing-instructions panel (T-002). v2 keeps v1's structure and screen behaviour (Layout and Screens below) and replaces the look: direction, tokens, type, icons and components. Nothing in `src/` changes until the owner approves; the migration is follow-up work in T-021. Any UI change that departs from this file gets a mockup shown to the owner first.

Writing UI? Start with [UI-RULES.md](UI-RULES.md); components are in [COMPONENTS.md](COMPONENTS.md), the build plan in [IMPLEMENTATION.md](IMPLEMENTATION.md), reference screens in [mockups/](mockups/), and the index of design docs in [README.md](README.md).

Brand kit (in this folder): [brand/BRAND.md](brand/BRAND.md) is the full brand book (logo, colour, type, icons, charts, voice, accessibility, do and don't); [brand/tokens.json](brand/tokens.json) holds every token for both themes; [brand/components.css](brand/components.css) is the reference CSS for the base components (`ch-` classes); `brand/logo/`, `brand/icons/` and `brand/providers/` hold the SVGs.

## Direction
An instrument panel for a team of agents. The structure stays: sidebar, chat with the composer at the bottom, context panel on the right. What changes is how each part looks: pure black canvas, big light numbers, thin charts, hairline rules and uppercase section labels, in the spirit of an agent-usage dashboard. No gradients for decoration, glass, emoji or card grids.

Three rules carry the look:
1. **Colour means provider or state, nothing else.** Greys carry the layout. Blue means running. Green, amber and red are state. Each provider has one fixed colour.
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

### Syntax
Code artifacts (T-064) colour code with six tokens, each at least 4.5:1 on `bg`, `surface-sunk` and `surface-card` in every theme: `syntax-keyword` (violet), `syntax-string` (green), `syntax-number` (amber; numbers, booleans, constants), `syntax-type` (teal), `syntax-function` (blue) and `syntax-comment` (grey, italic). Plain code and punctuation stay `text` / `text-secondary`. Added and removed lines in diffs use `success-tint` / `danger-tint`, never the syntax colours.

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
| sidebar 240px (drag 200–420) | main (flex) ......... | Activity or side panel (340 / 520px) |
```
- **Sidebar** (`surface-side`, right hairline): app name; New chat (outlined); nav items Jobs (with running count badge), Roster, Extensions, Usage; **Projects** heading with Collapse all and Refresh icon buttons, then the project tree (T-009, layout approved by the owner 2026-12-09):
  - Level 1, folders: every folder found in Claude Code and Antigravity history, merged across tools and newest activity first. Each row has a chevron, a folder icon (open/closed) and the last path segment, with the full path as a tooltip. The first 8 are shown, then "Show N more folders" (10 at a time, muted) and, once expanded, "Show fewer folders" (T-022).
  - Level 2, tools: one row per tool with chats in that folder, in the order Claude Code, Antigravity, Codex. Each row has a 7px provider-colour dot, the tool name, and a muted count on the right. Tools with no chats there are left out. A muted "Hub chats" row appears once the hub has its own chats.
  - Level 3, chats: the 3 newest titles, then "Show more" (10 at a time, muted) and, once expanded, "Show less" back to 3 (T-022).
  - Open and closed folders and tool rows are remembered (`localStorage`). With nothing saved, the newest folder starts open. The selected chat gets `fill-selected`. Toggle rows carry `aria-expanded`.

  The **Chats** heading (with a chevron that collapses the section, remembered) lists chats that have no folder, each with its provider dot. Read warnings show as small `warning` notes under the tree. The tree scrolls on its own; Settings pinned to the bottom (it opens the Settings pop-up, not a view). A chat whose job is running shows an `accent` dot. Projects remember open/closed state.
- **Sidebar width** (T-022, mockup approved 2026-12-11): a 6px `role="separator"` handle on the right edge; a 1px `accent` line on hover and while dragging (2px when keyboard-focused). 200 to 420px, double-click or Home resets to 240, arrow keys move 16px; remembered in `localStorage`.
- **Main**: header bar 44px with breadcrumb `project / chat title` (project part in `text-muted`) and a `…` menu for project settings.
- **Context panel** (`surface-side`, left hairline): only on chat screens. Shows the project's folder path and instruction files found; the job team (agents with status dot, current task) and the latest log lines while a job runs. Collapsible; collapses automatically below 1200px window width.
- **Artifacts panel** (T-064, mockups approved 2026-12-12): opens on the right when an artifact is opened and replaces the context panel in chat; in Jobs it slides over the job detail as a drawer (`shadow-overlay`). Default width half the window, 420px to window minus 560px, left-edge handle like the sidebar, remembered in `localStorage`. Header: a TabStrip of open artifacts (closable, arrow keys), then ghost icon buttons Copy, Download, Open in the Windows app, Full screen and Close all. Full screen covers the window; Escape leaves it. Each artifact's code loads only when it is first opened, and closing its tab frees it. Phase 1 kinds: code, changes (diff), files, terminal (a real shell in xterm.js: header with shell and folder, a red labeled Stop button only while a command runs, Clear screen, a "The agent ran" disclosure with Type, Run and Copy per command, and Send selection to chat), history (git). Phase 2 (T-066): browser preview (toolbar with back, forward, reload, address bar and device sizes; Console, Network and Elements tabs below the page) and live component (code next to the rendered component, Props JSON with preset Segmented, a "Sandbox · no network, no files" badge and a status bar with render time and errors). The previewed page and the component keep their own colours: only the chrome around them uses tokens. Phase 3a (T-068), picked by file extension: data tree (JSON/YAML: tree, Raw, Table; a 256px side column with Validation and Selected), SQLite (tables column, SQL editor, results table, "Read only" badge), spreadsheet (formula bar, grid with sticky letters and row numbers, sheet TabStrip and Sum/Avg/Count at the bottom, an optional bar chart card) and Mermaid diagram (source, diagram on a dotted `bg` canvas, zoom pill bottom right). Values or cells changed since the previous version use `success-tint`; selection uses `accent-tint`; Mermaid gets its colours from the theme tokens. Phase 3b (T-069): document (outline column, the page as a `surface-card` sheet in Newsreader with Geist headings, a 240px Suggestions column with Reject (danger) and Accept per change plus a comment box for the agent; Read/Edit Segmented for Markdown, Word is read-only), PDF (thumbnails, pages on white `artifact-paper`, Find with hits in `warning`, the current hit in `accent`, zoom menu, page pill) and slides (numbered thumbnails, the slide on the sunk stage, speaker notes below, Present full screen). Inserted words use `success-tint`/`success`, removed words `danger` with a strike. PDF pages and slides keep the file's own colours. Phase 4 (T-070): image (checker, dark or light backdrop; View, Before ↔ after slider and Side by side Segmented when a previous version exists; a 224px side column with Details, Sizes 16 to 48 and Background), design system (sections column; colour swatch cards with contrast checks marked with an icon and AA wording; type, spacing, radius, shadow and sample components drawn with the file's own values; changed tokens ringed in `success` with a "changed" badge) and design canvas (dotted `bg` canvas, Select/Pan/Comment tools, dashed flow lines, a minimap pill bottom right, comment pins in `surface-overlay` and a Comments column, changed screens ringed in `success`).
  - **Chat panel as one card and a list of lines** (T-080): the **Context** card is the one raised box, with the share used as the one big number (neutral ink, warning from 75%, danger from 90%; the tokens used while the window is unknown) and one thin neutral bar. Opened it adds the split of the window, its parts with shares and the free space, the cache note, the plan limits and, behind a divider, Reset with handoff and the more menu. Every other row (Project, Team) is a `LedgerRow`: one line with a short value, split by hairlines; a line with content opens in place behind a thin rule, with no card. This computer stays a card because it carries live Load and Unload controls. No cards inside cards.
- **Chat panel rows** (T-083): below Context in an open chat's panel, five read-only `Disclosure` rows, each with its summary on the closed row: Environment (folder name; the folder, git branch and which of CLAUDE.md, AGENTS.md and GEMINI.md exist), Plan ("2 of 5"; the Claude Code task list with a progress `Meter`, markers for done, in progress and not started, and an outlined marker for a step left open once no reply runs), Outputs ("3 files"; the three newest files the agent wrote or edited, "Show all" in a dialog), Changes ("+42 -7"; opens a dialog of files against the last commit with a search box and All, Changed, New and Deleted filters, counting only what changed since the chat was opened here) and Steps ("14 calls"; the tool calls, newest at the bottom).
- **Context panel** (`surface-side`, left hairline): only on chat screens. Shows the project's folder path and instruction files found; the job team (agents with their mascot, status dot, current task; Home lists the default team with the same mascots) and the latest log lines while a job runs. Collapsible; collapses automatically below 1200px window width.
- **Artifacts panel** (T-064, mockups approved 2026-12-12): opens on the right when an artifact is opened and replaces the context panel in chat; in Jobs it slides over the job detail as a drawer (`shadow-overlay`). Default width half the window, 420px to window minus 560px, left-edge handle like the sidebar, remembered in `localStorage`. Header: a TabStrip of open artifacts (closable, arrow keys), then ghost icon buttons Copy, Download, Open in the Windows app, Full screen and Close all. Full screen covers the window; Escape leaves it. Each artifact's code loads only when it is first opened, and closing its tab frees it. Phase 1 kinds: code, changes (diff), files, terminal, history (git). Phase 2 (T-066): browser preview (toolbar with back, forward, reload, address bar and device sizes; Console, Network and Elements tabs below the page) and live component (code next to the rendered component, Props JSON with preset Segmented, a "Sandbox · no network, no files" badge and a status bar with render time and errors). The previewed page and the component keep their own colours: only the chrome around them uses tokens.
- **Chat panel Team row** (T-084, T-144): a LedgerRow with the chat's team, its lead with a Badge, a Meter of the team's budget (warning from 75%, danger and "used up" from 90%) and one button per subagent (status dot, member, time, then state, role, tokens and latest step) that opens its tab. With a job started from the chat it adds the job's title and branch, a Meter over its tasks, one ListRow per agent (status dot, model, then role and current task) and an "Open in Jobs" ghost button. An agent row opens its log as an artifact tab.
- **Team budget card** (T-144): under the reply while handoffs wait. The alert icon and what happened, the handoffs behind a disclosure, one primary button (Add 500k and continue), two others (the chat's model finishes, Start fresh with handoff) and Dismiss.
- **Artifacts panel** (T-064, mockups approved 2026-12-12): opens on the right when an artifact is opened and replaces the context panel in chat; in Jobs it slides over the job detail as a drawer (`shadow-overlay`). Default width half the window, 420px to window minus 560px, left-edge handle like the sidebar, remembered in `localStorage`. Header: a TabStrip of open artifacts (closable, arrow keys), then ghost icon buttons Copy, Download, Open in the Windows app, Full screen and Close all. Full screen covers the window; Escape leaves it. Each artifact's code loads only when it is first opened, and closing its tab frees it. Phase 1 kinds: code, changes (diff), files, terminal, history (git). Agent log (T-084): one build-job agent's live log, read only, opened from an agent line in the chat panel's Team row. Phase 2 (T-066): browser preview (toolbar with back, forward, reload, address bar and device sizes; Console, Network and Elements tabs below the page) and live component (code next to the rendered component, Props JSON with preset Segmented, a "Sandbox · no network, no files" badge and a status bar with render time and errors). The previewed page and the component keep their own colours: only the chrome around them uses tokens.

- **Right-hand panels** (T-077): two switches at the window's top right, Activity (list icon) and Side panel (panel icon); a selected switch is neutral grey (`surface-raised`), never accent. The window shows one docked column at a time, between the chat and the right edge.
  - **Activity** (only on chat screens; left hairline): what the chat is doing. For an open chat the "This computer" card, the Context card and the Project and Team rows; with no chat open Home's plans, live job and the new chat's team. Width 280 to 560px (default 340), drag handle on its left edge, open state and width remembered in `localStorage`. With the side panel open it steps aside: its switch moves to the end of the chat header and shows it as a floating card (330px, `shadow-overlay`) over the top right of the chat, placed beside the side panel; Escape or a click outside closes it.
  - **Home's sections** (Plans, Live job, the team) fold with the `SectionHeader` chevron (T-145); each choice is remembered. Folded, the header says what is inside ("Highest 51% used", "None running", the team's name).
  - **Home's team** (T-144), "Team for this chat": a menu of the teams and "No team" for the next new chat, then who leads (the model picked for it) and the members that can help now, each with its mascot. Members that can't work are only counted, with the reason in the Roster. With teams off for chats it says so and offers to turn them on.
  - **Team row** of an open chat: the team, its lead, a Meter of the team's tokens, every subagent the chat started, and the build job started from it. It replaced the separate Subagents and Team rows.
  - **Home's plans** (T-143): one block per signed-in plan, Claude Code first: its logo, name and "N% used" for the window closest to its limit (amber from 75% used, red from 90%, with the alert icon), one thin line per window ("5h", "week" or "month") that fills as the plan is used, and when each resets. Shown as used, like the composer's usage chip. A plan or window that isn't there is left out, and the section hides when no plan is signed in.
  - **Side panel**: one column, 380 to 960px (default 520), handle on its left edge, width remembered. Its top row is a Chrome-style tab strip (`ChromeTabs`): the selected tab is lighter with curved shoulders that flow into the row below, the others are flat with thin dividers; each tab has an icon, a title and a round close button; tabs share the room and shrink together when many are open, the selected one keeping a readable width. `+` lists what can be opened (Browser, Terminal, Changes, Files, History); with no tab the panel lists the same launchers with their shortcuts. The artifacts (T-064, T-066) open as its tabs, their bodies unchanged. Below the strip, a toolbar (Copy, Download, Open in the Windows app, Full screen, Close) for the front artifact; the browser draws its own. Every body stays mounted and only the front one is shown, so unsaved edits survive tab switches.
  - **Per chat**: the side panel's open state and front tab belong to each chat and live in memory only; it is always closed when the app starts. The panel stays mounted (hidden) while closed, so pages in its tabs keep running. A chat shows the artifacts of its own folder, plus the browsers it opened (T-078): `+` and Ctrl+Shift+B open another browser tab ("Browser 2", ...), and a browser shows only in the chat that opened it; other chats' browsers stay mounted, hidden.
  - **Below 1200px** window width neither panel docks: each slides over the chat (`shadow-overlay`, chat dimmed behind) and closes with its switch or a click on the dimmed chat.
  - **Jobs screen**: no side panel. Artifacts open as a drawer over the job detail (`shadow-overlay`, `ArtifactPanel`, a `TabStrip` header), as before.
  - Artifact bodies, full screen (Escape leaves it) and lazy loading are unchanged from T-064 and T-066: code, changes (diff), files, terminal, history (git); browser preview (toolbar with back, forward, reload, address bar and device sizes; Console, Network and Elements tabs below the page) and live component. The previewed page and the component keep their own colours: only the chrome around them uses tokens. The terminal is a real shell in xterm.js (T-076): header with shell and folder, a red labeled Stop button only while a command runs, Clear screen, a "The agent ran" disclosure with Type, Run and Copy per command, and Send selection to chat. Agent log (T-084): one build-job agent's live log, read only, opened from an agent line in the chat panel's Team row.

## Screens
Screen behaviour is unchanged from v1. Read the v1 token names in this section through the migration table above; visuals follow the v2 tokens and components. The mockups shared for T-021 show every screen in v2.

### Chat (home)
- Your messages: right-aligned, max 80% width, `fill-selected`-weight grey bubble (`bg-black/5` / `bg-white/[.09]`), `rounded-xl`, `px-3 py-2`, sans 14px.
- Assistant messages: full width, no bubble, serif 14px, rendered as Markdown (COMPONENTS.md "Markdown", T-026): bold, lists, headings, inline code in mono, code boxes, tables, links.
- **Job card** inside the conversation when a build job is linked to the chat (T-020, mockup approved 2026-12-10): `border-strong` outline, `rounded-lg`, `max-w-[540px]`, title with activity icon in `accent` (or `success`/`danger`), "x of y tasks" on the right, a 5px progress bar, status line, and buttons **Open job** and **Cancel job** (while running). Triggered from a right-aligned **Start build job** secondary button in the 44px chat header whenever a project folder is known.
- **Composer**: `surface-raised`, `border-strong`, `rounded-xl`, at the bottom with 14px side margins. Placeholder "Reply to your assistant". Control row: **model picker**, **thinking picker**, attach, then Send (`fill-primary`, arrow-up icon) on the right.
- **Model picker** menu groups models by how they're paid for: "Claude Code · plan", "Antigravity · quota", "Local" (Ollama, Strata), "API · billed". A provider that isn't set up shows "add key" or "not installed" in `text-muted` and opens its setup. The choice is per chat; a project can set the default.
- **Thinking picker**: Off, Low, Medium, High, Max (only the levels the chosen model supports are shown).

### Continued chat (T-010, mockup approved by the owner 2026-12-10)
An imported Claude Code or Antigravity chat, replied to from the hub. Mockup: the `t010_continued_chat_view_mockup` widget in the T-009 session.
- **Header**: breadcrumb, then the tool chip; while a reply runs, a 7px `accent` running dot (the 1.6s fade, off with reduced motion) and "Running m:ss" in `text-muted`, `role="status"`.
- **Conversation**: history first, then this session's live items. Only text is shown: tool steps are left out (T-026, owner decision 2026-12-11). Refused steps still show, as muted mono lines reading "Refused: <tool> <detail>" in the same style. The reply streams in the serif voice. The list is `aria-live="polite"`.
- **Thinking** (T-062, mockup approved by the owner 2026-12-12): the model's reasoning shows as a [Thought](COMPONENTS.md#thought) above the step or reply it led to. While it streams: a sparkle icon and "Thinking…" in `text-tertiary`, with the newest lines (about three) under it behind a `line-strong` rule, 13px `text-muted`. Once anything else arrives it closes to one "Thought for 8s" row with a chevron; a click opens the full text in place. Saved chats keep it ("Thought" when the time isn't known). Shown for Claude Code (which the hub runs with thinking summaries on), Anthropic API chats on models that always think, and local models that stream their reasoning (Ollama's `thinking`, OpenAI-compatible `reasoning_content` or `reasoning`). Never sent back to a model or into a handoff.
- **End lines** (13px): "Stopped. Everything <tool> started for this reply was closed." in `text-secondary`; "Failed: <reason>." in `danger` followed by "Send the message again to retry." in `text-secondary`.
- **Antigravity history** (T-024): decoded from Antigravity's own files, so it shows like Claude Code's. Only if a file can't be read does the note (`surface-sunk`, `rounded-lg`) say "Earlier messages of this chat stay in Antigravity; the hub can't read them." For a chat started in the Antigravity app, the composer is replaced by a `surface-raised`, `border-strong`, `rounded-xl` note: "This chat was started in the Antigravity app. To reply here, the hub continues a copy of it." with a secondary **Continue a copy in the hub** button. It opens a confirm dialog ("Continue a copy in the hub?", Cancel / **Copy and continue**) that says the app's chat stays as it is and replies go to the copy only (mockup approved 2026-12-11).
- **Composer**: placeholder "Reply in this <tool> chat". The control row has the **permission picker** in place of the model and thinking pickers (the chat keeps its own model), then "Runs in <cwd>" (11px muted, path in mono, truncated with a tooltip). Enter sends, Shift+Enter adds a line. While running, Send becomes a secondary **Stop** button (stop icon, `aria-label="Stop"`) with the output token count beside it ("1.2k tokens", tabular numbers).
- **Permission picker**: shield icon plus the current choice; its menu opens upward, headed "What the agent may do without asking", with radio items and a hint line each: Ask every time (asks before each edit and risky command through the approval dialog, T-065; greyed for Antigravity with "Antigravity cannot ask before acting"), Accept edits (file edits yes, risky commands refused; the default), Plan only (reads and plans, changes nothing). The choice is remembered per chat.

### New chat (T-011, mockup approved by the owner 2026-12-10)
Starting a fresh Claude Code or Antigravity chat from the hub (`New chat`, `chat === null`). Mockup: `t011_new_hub_chat_mockup`.
- **Header**: "New chat", joined by the 7px `accent` running dot and "Running m:ss" timer once the first message is sent.
- **Empty state**: centered prompt "What are we building?" in serif 18px, with "Pick a model and a folder, then ask." in `text-muted`.
- **Composer**: placeholder "Reply to your assistant". Control row has four upward-opening pickers:
  - **Model picker**: grouped by how it's paid for — `Claude Code · plan` (Fable 5.2, Opus 5.5, Sonnet 5.5, Haiku 5.5; or "Claude Code isn't installed."), `Antigravity · quota` (families from `agy models`, with "via Antigravity" hint on Claude models), and `Local · API` (T-033, mockup `local_api_chat_mockup` approved 2026-12-11): one block per source (Ollama, Strata, FreeLLMAPI, Anthropic API, OpenAI API), its name as a muted 12px line, its models with a "local", "free" or "per token" hint; a source with nothing to list says why in that line ("Strata: Strata isn't running.", "OpenAI API: No key saved. Add one in Settings > Providers.").
  - **Folding** (T-033, mockup `collapsible_model_groups_mockup` approved 2026-12-11): each group heading has a 12px chevron and folds or unfolds on click, Enter or Space, without closing the menu. A folded heading shows the current pick if it's inside, else "N models", at the right. Folds are remembered (`hub.modelGroups`).
  - **Engine picker** (T-033): tool icon, shown only for a Local · API model. Menu headed "How this chat runs": **Claude Code tools** ("Reads, edits and runs commands in the folder"; disabled with the reason for OpenAI API) and **Plain chat** ("Text only, saved in the hub. Any model."). Plain chat hides the permission picker.
  - **Thinking picker**: shown when the chosen model family offers levels (Low, Medium, High, Extra high, Max).
  - **Permission picker**: same three modes as continued chats (default Accept edits).
  - **Folder picker**: right-aligned upward menu listing the top 8 sidebar project folders (name + mono path hint) plus "Choose folder…" opening the system folder dialog; defaults to the last viewed project's folder when changing projects.
- While waiting for the tool's `init` line, live replies stream in the conversation area under a temporary key; once the chat id arrives, the view transitions seamlessly into a continued chat.

### Jobs
Header: job title, branch and roster in `text-muted`, status chip (Running with dot, Done, Failed, Cancelled) and Cancel job. Then four metric tiles (tasks, tokens, API cost, % of limit) on `surface-sunk`, a four-column task board (Queued, Running, Review, Done; cards show task and assigned agent in the agent's provider colour), and the agent list beside a mono log. Each agent row starts with its provider mascot (T-081, [MascotAvatar](COMPONENTS.md#mascotavatar)): a small round pixel creature whose mood (working, waiting, happy, asleep) follows the status dot beside it. Done cards use `text-secondary`.

### Roster
The one place for the owner's teams, in chats and build jobs (T-144, mockup `mockups/roster-in-chats-interactive.html`, approved 2026-12-22; it replaced Settings › Subagents). Every change saves by itself; editing the built-in team makes the owner's own copy.
- **Header**: team picker, a "Default team" badge or Make default, team actions (rename, duplicate, delete) and Add member as the one primary button.
- **Use the team in chats**: one switch in a card. Off, the member switches are disabled but keep their setting.
- **Members**: name with its kind as a Badge, ProviderMark and model, effort, what it can do (Edits files, Reads only), count, status, and a "Use in chats" switch. Status is a word with a dot or the alert icon (Ready, Out of quota, Model not found, Can't work here) and a line with where it works and its quota or cost. Billed members start switched off. The table follows the width of its page, not the window, since the sidebar can be wide: under 900px effort, access and count fold into a line under the name, under 640px the model too. The switch stays in sight.
- **Build jobs only**: the build job lead in its own card, never in the members table, since a chat is led by the model the owner talks to.
- **Limits in chats**, for all teams: working at once, token budget, what happens when it runs out, automatic merging.
- A member's form keeps the harness under "Build job options": chats don't use it.

### Usage
Period picker; tiles for tokens, API cost, and plan quota (per provider, as %); horizontal bars of tokens by provider in provider colours, with the amount and how it's paid (plan, quota, $ cost, local) on the right. Plan usage and billed cost are never added into one number.
- **Activity (T-042, mockup `06-usage`)**: below the tiles, two sections side by side (stacked under 1280px). Left, TokenBars: "Tokens by hour" for Today, "by day" for 7 and 30 days and for All up to 60 days, "by week" beyond; meta "N of M days with agents · X per active day". Right, "When they work": a Heatmap of input plus output tokens by weekday (Monday first) and local hour over the same period, with "Busiest: <day> <hour> · <tokens>" below. The Total tokens tile carries a Sparkline of the same bars.
- Times are the PC's local time: "Today" starts at local midnight (the UI sends it to the core), and the core returns 15-minute buckets that the UI groups into local hours and days.

### Settings (pop-up, T-027, mockup approved by the owner 2026-12-11)
Like Claude's settings: a card over the dimmed app (`bg/70` backdrop), not a page. 920 x 680px at most (shrinks with the window), `surface-overlay`, `border-strong`, `rounded-2xl`, `shadow-overlay`, `role="dialog"` with a focus trap.
- Left (200px, `surface-sunk`, right hairline): "Settings" title, then NavItems for Appearance, Build-job workers, Job limits, Providers; "settings.json · Windows Credential Manager" in muted mono at the bottom.
- Right: one section at a time, scrolling on its own, with its SectionHeader; a ghost X (Close settings) top right.
- **Appearance, custom themes** (T-030, mockup approved by the owner 2026-12-11): below the Theme switch (which gains a "Custom" choice) a "Custom themes" block lists the saved themes (thumbnail of the background or the base colours, name, base, Use or "In use", Edit, Delete) and a "New custom theme" button. Edit opens an inline editor: Name, Base colours (Dark, Warm dark, Charcoal, Light), Background (Choose, Replace, Remove, preview), "Show background in" (Chat area, Sidebar, Side panel), Dim 0 to 90% and Blur 0 to 20 px, and, once a background is set, Position (T-031): Sideways and Up/down −50 to 50% of the window and Zoom 50 to 200%, with Reset position, so a part of the picture hidden behind a solid area can be moved into view or the whole picture fitted. The background is one full-window layer behind the app; each chosen area becomes see-through with a wash of its own colour at the Dim strength.
- Opens from the sidebar's Settings row and Ctrl+, (on Appearance), and from Jobs' limit links (on Job limits). Closes with Esc, the X or a click on the backdrop. Changes save as they are made, so there is no Save button.

### Extensions (T-005)
Approved from mockup v2 (layout) and the preview-dialog and add/edit-form mockups (owner, 2026-12-09). No context panel on this screen.
- Header 44px: "Extensions", Backups and Rescan (ghost icon buttons) and Add (secondary). Below it, fixed: search input (`IconSearch`, placeholder "Search by name, tool or what it does"), type chips with live counts (All, MCP servers, Plugins and mods, Skills, Agents, Connectors), "From" chips (All tools, Claude Code, Antigravity, claude.ai, plus muted "Codex not installed"), a count line, and any read warnings in a `warning` note.
- **Only the list scrolls**; it fills the remaining height and resizes with the window. Search matches name, description, type, tool, parent plugin and "provides" lines and highlights matches with a `warning-bg` mark. Empty state: `No extensions match "<query>"`, a hint and Clear filters.
- Row: type icon (plug, puzzle, bolt, robot, cloud), name and one-line description, "in <plugin>" for plugin contents, source chip in the provider colour (claude.ai uses the `accent` tint), status dot with On/Off, `…` menu (Edit, Turn on/off, Show in folder, Remove in `danger`). Selected row `fill-selected`; arrow keys move the selection.
- Details panel (240px, `surface-side`, scrolls on its own): name, description, From chip, "Defined in" path in mono, "Provides", "Available to hub agents on" checkboxes for MCP servers (own tool checked and fixed, "native"), Turn on/off, Edit, Show in folder. Read-only rows show their reason in a `surface-sunk` note instead of controls.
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
- **Usage > Memory** (between Account quotas and Tokens by provider; not tied to the period picker): four StatCards: Hub app with a bar against the 200 MB budget and its peak, Agents (running count and peak), Local models (what is loaded), Free RAM (bar against the PC's total). Then a StackedArea of the last hour (hub app, then one band per provider), then one row per process tree: provider chip, what it is, a thin grey bar, MB and peak. Finished runs stay a minute, marked "ended". Off Windows a Callout says readings aren't available.
- **Chat**: while a reply runs, the working line ends with a cpu icon and the reply's RAM ("252 MB", mono, right-aligned). The "Worked for" line adds "peak 321 MB RAM". Only replies that run a process (Claude Code, Antigravity, Codex) show it.
- **Jobs**: each agent row shows its worker's RAM (mono, `text-tertiary`) beside the task, or its peak once it ends; the Agents header meta reads "Team 484 MB RAM".

### Live chat context (T-072 with T-073, T-074, T-080, T-083 and T-084)
An open chat's panel is the Context card (opened, it also says what the whole chat used, subagents included, T-135), then one list of `LedgerRow` lines, in this order: **Steps** (closed: "Working 0:42" with a live dot while a reply runs, else the number of tool calls; open: the current step or how long the last reply took, then every tool call with its age, newest at the bottom; opens by itself while a reply runs), **Background tasks** (T-073, opens by itself while one runs), **Plan** (T-083; the live task list, or the transcript's last unfinished one), **Changes** and **Outputs** (T-083), **This chat** (cost, tokens and agent-busy time as small stat tiles, tokens per turn as bars with the running turn in accent, input/output/cache and RAM rows, one row per model used), **Environment** (T-083), **Connectors** (T-074) and **Team** (T-084; agent lines open their live log). There is no separate Project line: Environment covers the folder. The details of each row (dialogs, filters, the agent log tab) are in the T-083 and T-084 tickets.

## Components
Reference CSS: [brand/components.css](brand/components.css). Each has a live preview and guidelines in the design system shared with the owner for T-021. In `src/` they become shared React components in `src/ui/` (follow-up), replacing the per-file class strings.
- **Button**: primary (one per region: Run job, Send, Merge), secondary (default), ghost (rows, toolbars), danger (Stop job, Delete worktree); 32px, 28px small; icon-only buttons are square with an `aria-label`. Busy state swaps the icon for a spinner and the label for "Merging…". Never a blue fill: blue means running.
- **Inputs**: Field (label above, hint or error below, mono variant for keys and paths), Segmented (time ranges, view modes), Chip (filters with counts), Switch, Checkbox, Choice card (radio with a sentence), Menu (grouped, with provider marks and shortcuts), Composer (project, model and worker pickers, spend against limit, Send).
- **Status**: Badge (neutral, or tinted state with an icon; delta pills green for good and red for bad whatever the direction), StatusDot (running, review, done, failed, idle, queued, always with a word), ProviderMark (official logo on a neutral tile, 24px and 36px), Meter and step meter (turn amber past 80%).
- **Layout**: SectionHeader (uppercase label plus hairline rule), StatCard (label, big number, delta, sparkline), DataTable (34px rows, mono right-aligned numbers, thin provider share bars), JobCard (state, title, workers, steps, branch, cost; review cards carry Merge and Diff), NavItem (sidebar rows, recent chats with live dots).
- **Feedback**: Dialog (the question names the thing, buttons repeat the verb), Toast (one sentence, at most one action), Tooltip, EmptyState (fact plus next step), Message (owner bubble, mono tool steps, serif reply).
- **Charts**: Sparkline, TokenBars (input above the baseline, output below), Heatmap, Timeline (agent Gantt with a now line), QuotaRing. Every chart has hover tooltips and a legend when it has two or more series; one y-axis only.
- **Icons**: the hub's own set, 45 icons on a 24px grid, 1.6px stroke, round caps (`brand/icons/`), replacing Tabler. Providers use their official logos (`brand/providers/`, from Lobe Icons, MIT; trademarks of their owners) on a neutral tile, never recoloured; Strata and FreeLLM, which publish no logo, use a hub monogram. 16px in navigation, 14px in buttons, 12 to 13px in dense rows, coloured with `currentColor`.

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
