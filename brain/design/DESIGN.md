# Design

Owns: how Central Hub looks: layout, colour, type, components and states. What each screen must do: [REQUIREMENTS.md](../product/REQUIREMENTS.md). Stack (React + Tailwind CSS): [ARCHITECTURE.md](../engineering/ARCHITECTURE.md).

Status: approved by the owner on 2026-12-09 from mockups v3 (chat-first with project folders) and the missing-instructions panel (T-002). Any UI change that departs from this file gets a mockup shown to the owner first.

## Direction
A quiet, compact developer tool you talk to. The chat with your assistant is home; jobs, roster and usage are places you visit. Flat surfaces, hairline borders, colour only where it means something. No gradients, glass, glow, emoji or card grids for decoration.

Two rules carry the look:
1. **Colour means provider or status, nothing else.** Each provider has one colour, used on its chips everywhere. Blue, green, red and amber are reserved for state (running, done, failed, warning).
2. **Typography says who's talking.** The assistant's replies are serif; everything else (UI, your messages, logs) is sans or mono.

## Theme
Follows the Windows light/dark setting by default, with a manual override in Settings. A `dark` class on `<html>` (Tailwind custom variant); `src/theme.ts` sets it from `prefers-color-scheme`, which WebView2 takes from Windows, and listens for changes.

## Colour tokens
Defined as CSS variables in `src/styles.css` and mapped to Tailwind v4 colours with `@theme` (`bg-side`, `bg-page`, `bg-sunk`, `bg-raised`, `text-fg`, `text-fg-2`, `text-fg-muted`, `border-line`, `border-line-strong`, `bg-hover`, `bg-selected`, `bg-primary`, `text-accent`, provider pairs such as `text-claude` on `bg-claude-bg`). Components use the tokens, never raw hex. Ratios are WCAG contrast on the surface named; all pass AA (4.5:1 for text).

### Neutrals
| Token | Light | Dark | Use |
|---|---|---|---|
| `surface-side` | `#F5F5F3` | `#141413` | sidebar, side panels |
| `surface-page` | `#FFFFFF` | `#1C1C1B` | main content |
| `surface-sunk` | `#F7F7F5` | `#181817` | task-board columns, log box, project panel |
| `surface-raised` | `#FFFFFF` | `#242423` | composer, menus, dialogs |
| `text-primary` | `#1F1F1E` (16.5) | `#ECECEA` (14.4) | body, headings |
| `text-secondary` | `#5C5B57` (6.8) | `#A9A8A3` (7.2) | supporting text, log lines |
| `text-muted` | `#6B6A65` (5.4; 5.0 on side) | `#8E8D88` (5.1; 5.5 on side) | labels, captions, timestamps, placeholders |
| `border` | `#E6E5E0` | `#2C2C2A` | default 1px hairline |
| `border-strong` | `#D3D1C7` | `#3A3A38` | composer, inputs, job card, window edge |
| `fill-hover` | `black/5` | `white/[.07]` | row and ghost-button hover |
| `fill-selected` | `black/10` | `white/[.12]` | selected nav item and chat |
| `fill-primary` / `on-primary` | `#1F1F1E` / `#FFFFFF` (16.5) | `#ECECEA` / `#1C1C1B` (14.4) | the one primary button per view, Send |

### Status
| Token | Light (on page) | Dark (on page) | Means |
|---|---|---|---|
| `accent` | `#1D4ED8` (6.7) | `#7AB0FF` (7.7) | running, links, focus ring, selection |
| `success` | `#15803D` (5.0) | `#5FD58A` (9.2) | done, connected, file found |
| `danger` | `#B42318` (6.6) | `#FF8A80` (7.5) | failed, cancel, over limit |
| `warning` text / bg | `#8A5300` on `#FFF4DB` (5.8) | `#F5C451` on `#352A12` (8.6) | needs attention (missing instructions, near limit) |
| idle dot | `text-muted` | `text-muted` | waiting, not started |

Status dots are 7px circles. Tints for status backgrounds are the status colour at 12% (light) / 16% (dark).

### Providers
Chip = provider text colour on its tint. One colour per provider; the Anthropic API shares Claude's colour and adds a `$` marker to show it's billed.
| Provider | Light text on tint | Dark text on tint |
|---|---|---|
| Claude Code, Anthropic API | `#B4410F` on `#FDEEE4` (5.0) | `#F6AD7B` on `#35231A` (7.9) |
| Antigravity | `#6234C8` on `#F1ECFD` (6.4) | `#C3B2FB` on `#29213F` (8.0) |
| Ollama | `#0E6B63` on `#E3F5F2` (5.6) | `#6FD8C8` on `#15302C` (8.3) |
| Strata | `#B0215F` on `#FCEAF2` (5.6) | `#F4A6C8` on `#3A1D2A` (8.0) |
| OpenAI / Codex, and any provider not set up | `#4A4845` on `#EFEEEB` (7.9) | `#D4D2CD` on `#2A2A28` (9.5) |

## Typography
- **UI:** `Segoe UI Variable`, `Segoe UI`, system-ui. Ships with Windows 11, so nothing to bundle.
- **Assistant replies:** serif, 14px, line-height 1.6. `Georgia` (ships with Windows; decided in T-001 to avoid bundling a font). Source Serif 4 can be bundled later if Georgia feels off.
- **Code, paths, logs:** `Cascadia Mono`, `Consolas`, monospace, 11-12px.
- Weights: 400 and 500 only.
- Scale (Tailwind): screen title `text-[15px] font-medium`; body `text-[13px]`; chat messages `text-[14px]`; labels and captions `text-[11px] text-muted`; metric numbers `text-[18px] font-medium`. Nothing below 11px.
- Sentence case everywhere. No ALL CAPS labels.

## Spacing, shape, motion
- 4px base grid. Common: `gap-2` (8px) inside rows, `p-3`/`p-3.5` (12-14px) panel padding, `gap-3` (12px) between chat messages.
- Radius: `rounded-md` (6px) for chips, task cards and menu items; `rounded-lg` (8px) for buttons, inputs, columns; `rounded-xl` (12px) for the composer, message bubbles and dialogs.
- Borders are 1px hairlines in `border` or `border-strong`. No shadows except menus and dialogs (`0 8px 24px rgb(0 0 0 / .12)`).
- Motion: 120ms ease-out for hover, menus and panel collapse; progress bars animate width at 300ms. Nothing pulses or loops except the running dot (a 1.6s opacity fade, off when Windows "animation effects" is off).

## Layout
Window minimum 1000 x 640.
```
| sidebar 240px | main (flex) ...................... | context panel 260px |
```
- **Sidebar** (`surface-side`, right hairline): app name; New chat (outlined); nav items Jobs (with running count badge), Roster, Extensions, Usage; **Projects** heading with a Refresh icon button, then the project tree (T-009, layout approved by the owner 2026-12-09):
  - Level 1, folders: every folder found in Claude Code and Antigravity history, merged across tools and newest activity first. Each row has a chevron, a folder icon (open/closed) and the last path segment, with the full path as a tooltip. The first 8 are shown, then "Show N more folders" (10 at a time, muted).
  - Level 2, tools: one row per tool with chats in that folder, in the order Claude Code, Antigravity, Codex. Each row has a 7px provider-colour dot, the tool name, and a muted count on the right. Tools with no chats there are left out. A muted "Hub chats" row appears once the hub has its own chats.
  - Level 3, chats: the 3 newest titles, then "Show more" (10 at a time, muted).
  - Open and closed folders and tool rows are remembered (`localStorage`). With nothing saved, the newest folder starts open. The selected chat gets `fill-selected`. Toggle rows carry `aria-expanded`.

  The **Chats** heading lists chats that have no folder, each with its provider dot. Read warnings show as small `warning` notes under the tree. The tree scrolls on its own; Settings pinned to the bottom. A chat whose job is running shows an `accent` dot. Projects remember open/closed state.
- **Main**: header bar 44px with breadcrumb `project / chat title` (project part in `text-muted`) and a `…` menu for project settings.
- **Context panel** (`surface-side`, left hairline): only on chat screens. Shows the project's folder path and instruction files found; the job team (agents with status dot, current task) and the latest log lines while a job runs. Collapsible; collapses automatically below 1200px window width.

## Screens

### Chat (home)
- Your messages: right-aligned, max 80% width, `fill-selected`-weight grey bubble (`bg-black/5` / `bg-white/[.09]`), `rounded-xl`, `px-3 py-2`, sans 14px.
- Assistant messages: full width, no bubble, serif 14px. Inline code in mono.
- **Job card** inside the conversation when a build job is linked to the chat (T-020, mockup approved 2026-12-10): `border-strong` outline, `rounded-lg`, `max-w-[540px]`, title with activity icon in `accent` (or `success`/`danger`), "x of y tasks" on the right, a 5px progress bar, status line, and buttons **Open job** and **Cancel job** (while running). Triggered from a right-aligned **Start build job** secondary button in the 44px chat header whenever a project folder is known.
- **Composer**: `surface-raised`, `border-strong`, `rounded-xl`, at the bottom with 14px side margins. Placeholder "Reply to your assistant". Control row: **model picker**, **thinking picker**, attach, then Send (`fill-primary`, arrow-up icon) on the right.
- **Model picker** menu groups models by how they're paid for: "Claude Code · plan", "Antigravity · quota", "Local" (Ollama, Strata), "API · billed". A provider that isn't set up shows "add key" or "not installed" in `text-muted` and opens its setup. The choice is per chat; a project can set the default.
- **Thinking picker**: Off, Low, Medium, High, Max (only the levels the chosen model supports are shown).

### Continued chat (T-010, mockup approved by the owner 2026-12-10)
An imported Claude Code or Antigravity chat, replied to from the hub. Mockup: the `t010_continued_chat_view_mockup` widget in the T-009 session.
- **Header**: breadcrumb, then the tool chip; while a reply runs, a 7px `accent` running dot (the 1.6s fade, off with reduced motion) and "Running m:ss" in `text-muted`, `role="status"`.
- **Conversation**: history first, then this session's live items. Tool steps are muted mono 11px lines (tool icon, tool name, then the short detail truncated, full text as tooltip). Refused steps read "Refused: <tool> <detail>" in the same style. The reply streams in the serif voice. The list is `aria-live="polite"`.
- **End lines** (13px): "Stopped. Everything <tool> started for this reply was closed." in `text-secondary`; "Failed: <reason>." in `danger` followed by "Send the message again to retry." in `text-secondary`.
- **Antigravity note** (`surface-sunk`, `rounded-lg`): "Earlier messages of this chat stay in Antigravity; the hub can't read them. New replies show here." For a chat started in the Antigravity app, which the CLI can't continue, the note drops the last sentence and the composer is replaced by a `surface-raised`, `border-strong`, `rounded-xl` note: "This chat was started in the Antigravity app, and the Antigravity CLI can only continue its own chats. Continue it in Antigravity."
- **Composer**: placeholder "Reply in this <tool> chat". The control row has the **permission picker** in place of the model and thinking pickers (the chat keeps its own model), then "Runs in <cwd>" (11px muted, path in mono, truncated with a tooltip). Enter sends, Shift+Enter adds a line. While running, Send becomes a secondary **Stop** button (stop icon, `aria-label="Stop"`) with the output token count beside it ("1.2k tokens", tabular numbers).
- **Permission picker**: shield icon plus the current choice; its menu opens upward, headed "What the agent may do without asking", with three radio items and a hint line each: Ask first (edits and commands are refused and listed), Accept edits (file edits yes, risky commands refused; the default), Plan only (reads and plans, changes nothing). The choice is remembered per chat.

### New chat (T-011, mockup approved by the owner 2026-12-10)
Starting a fresh Claude Code or Antigravity chat from the hub (`New chat`, `chat === null`). Mockup: `t011_new_hub_chat_mockup`.
- **Header**: "New chat", joined by the 7px `accent` running dot and "Running m:ss" timer once the first message is sent.
- **Empty state**: centered prompt "What are we building?" in serif 18px, with "Pick a model and a folder, then ask." in `text-muted`.
- **Composer**: placeholder "Reply to your assistant". Control row has four upward-opening pickers:
  - **Model picker**: grouped by how it's paid for — `Claude Code · plan` (Fable 5.2, Opus 5.5, Sonnet 5.5, Haiku 5.5; or "Claude Code isn't installed."), `Antigravity · quota` (families from `agy models`, with "via Antigravity" hint on Claude models), and muted `Local · API` ("Ollama, Strata and API keys come later.").
  - **Thinking picker**: shown when the chosen model family offers levels (Low, Medium, High, Extra high, Max).
  - **Permission picker**: same three modes as continued chats (default Accept edits).
  - **Folder picker**: right-aligned upward menu listing the top 8 sidebar project folders (name + mono path hint) plus "Choose folder…" opening the system folder dialog; defaults to the last viewed project's folder when changing projects.
- While waiting for the tool's `init` line, live replies stream in the conversation area under a temporary key; once the chat id arrives, the view transitions seamlessly into a continued chat.

### Jobs
Header: job title, branch and roster in `text-muted`, status chip (Running with dot, Done, Failed, Cancelled) and Cancel job. Then four metric tiles (tasks, tokens, API cost, % of limit) on `surface-sunk`, a four-column task board (Queued, Running, Review, Done; cards show task and assigned agent in the agent's provider colour), and the agent list beside a mono log. Done cards use `text-secondary`.

### Roster
Preset picker and Add agent at the top. A table, one row per agent: role, provider chip, model, effort, harness (Native, Claude Code, Hub tool loop, agy CLI), count, row menu. The Assistant row's model reads "Set in chat". Rows for providers not installed are muted.

### Usage
Period picker; tiles for tokens, API cost, and plan quota (per provider, as %); horizontal bars of tokens by provider in provider colours, with the amount and how it's paid (plan, quota, $ cost, local) on the right. Plan usage and billed cost are never added into one number.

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

## Components
- **Buttons**: secondary is the default (hairline `border-strong`, transparent, `fill-hover` on hover); one primary per view; ghost for icon buttons in toolbars. Icon-only buttons have an `aria-label`. Avoid disabled buttons: keep them enabled and explain on click.
- **Chips**: `text-[11px] px-1.5 py-0.5 rounded-md`, provider or status colours only.
- **Menus**: `surface-raised`, `border-strong`, `rounded-lg`, shadow above, 4px padding; group headings in `text-muted` 11px.
- **Inputs and selects**: 32px tall, `rounded-lg`, `border-strong`, focus ring 2px `accent`.
- **Icons**: Tabler Icons outline (`@tabler/icons-react`, MIT) at 16px (18px in the sidebar header).

## Accessibility
- AA contrast for every text pair (ratios above).
- Visible focus ring on every interactive element; full keyboard use: Ctrl+N new chat, Ctrl+K switch chat, Enter send, Shift+Enter new line, Esc closes menus.
- Status is never colour-only: dots come with a text label or tooltip.
- Live log and job status use `aria-live="polite"`.

## Copy
Sentence case, verb-first buttons ("Start job", "Save file", "Open job"), no "please", no exclamation marks. Errors say what happened and what to do. The UI never says "I"; only the assistant speaks in first person, in chat.

## Open
- App icon: still the default Tauri icon; needs a real one.
- Window chrome: native Windows title bar for now (decided in T-001); a custom title bar can come later.
