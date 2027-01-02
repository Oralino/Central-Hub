# Components

The catalogue of Central's base components (v2 "Telemetry", T-021). **Build UI from these; do not invent new ones.** If a screen needs something missing, add it here first (spec, image, props) in the same PR, following [UI-RULES.md](UI-RULES.md).

- Look and class names: [brand/components.css](brand/components.css) (`ch-` classes). In React they live in `src/ui/` with the props below.
- Props are the proposed API for `src/ui/`. `IconName` is a key of the hub icon set ([brand/icons/](brand/icons/)); `Provider` and `Status` are defined under ProviderMark and StatusDot.
- Every image is the reference rendering in the dark theme. The light theme uses the same components with the light token values.

## Index
- **Actions:** [Button](#button), [Segmented](#segmented), [Chip](#chip)
- **Inputs:** [Field](#field), [Toggle](#toggle), [Slider](#slider), [Menu](#menu), [MenuFlyout](#menuflyout), [Suggest](#suggest), [AttachChip](#attachchip), [Composer](#composer)
- **Layout:** [SectionHeader](#sectionheader), [StatCard](#statcard), [DataTable](#datatable), [JobCard](#jobcard), [NavItem](#navitem), [Disclosure](#disclosure), [Answer](#answer), [ExpandRow](#expandrow), [LedgerRow](#ledgerrow), [FileCard](#filecard), [TableFrame](#tableframe), [QrCode](#qrcode)
- **Status:** [Badge](#badge), [StatusDot](#statusdot), [ProviderMark](#providermark), [MascotAvatar](#mascotavatar), [Meter](#meter)
- **Feedback:** [Dialog](#dialog), [Toast](#toast), [Callout](#callout), [GatePrompt](#gateprompt), [Tooltip](#tooltip), [EmptyState](#emptystate), [Message](#message), [Markdown](#markdown), [Thought](#thought), [WorkLine](#workline), [FindBar](#findbar), [Palette](#palette), [QuestionCard](#questioncard), [SelectionBar](#selectionbar), [ImageViewer](#imageviewer)
- **Charts:** [Sparkline](#sparkline), [HighlightBars](#highlightbars), [PaceBar](#pacebar), [ShareRow](#sharerow), [Heatmap](#heatmap), [Timeline](#timeline), [QuotaRing](#quotaring), [UsageDial](#usagedial)

## Actions

### Button

![Button](components/img/Button.png)

Buttons start, confirm or stop work; there is one primary button per view region.

#### Variants
| Class | Use |
|---|---|
| `ch-btn ch-btn--primary` | The one action the view exists for: Run job, Send, Merge. `--primary` fill, `--on-primary` text. |
| `ch-btn` | Secondary actions: New chat, Retry, Export. |
| `ch-btn ch-btn--ghost` | Tertiary actions inside rows and toolbars; no border until hover. |
| `ch-btn ch-btn--danger` | Stops or destroys something: Stop job, Delete worktree. Always confirm in a Dialog when it cannot be undone. |
| `--sm` | 28px, for table rows, cards and dialog footers. |
| `--icon` | Square, icon only. Must carry `aria-label`. |

#### States
Hover lifts the fill one step (`--surface-raised` to `--line-strong`), press moves 1px down, focus shows the blue ring (`--shadow-focus`). Busy: set `aria-busy="true"`, swap the icon for `.ch-spin` and change the label to the present participle ("Merging…"). A busy button takes no clicks (`busy`, with `aria-disabled`), so nothing is sent twice, and it keeps the focus. Disabled: 40% opacity, and say why in a Tooltip.

#### Rules
- Label with a verb and its object: "Run job", not "OK". Sentence case.
- A keyboard shortcut goes inside the button as a `ch-kbd`.
- A ghost button's padding can't be seen, so under other content its label looks indented. Pull it back until the label starts at the same edge: `-ml-2.75` for `sm` (10px padding and 1px border), on the row when it holds several (T-223).
- Icons are 14px at default size, 13px at `--sm`, before the label.
- Never blue fill for buttons: blue (`--accent`) means "running" in this system.

#### Props
```ts
type ButtonProps = { variant?: "primary" | "secondary" | "ghost" | "danger"; size?: "md" | "sm"; icon?: IconName; iconOnly?: boolean; busy?: boolean; shortcut?: string; tooltip?: ReactNode; "aria-label"?: string } & ButtonHTMLAttributes<HTMLButtonElement>
```
A hint shows in a [Tooltip](#tooltip), never the native `title`: `tooltip`, else `title`, else an icon-only button's `aria-label`, so every icon-only button names itself on hover.

### Segmented

![Segmented](components/img/Segmented.png)

A segmented control switches between 2 to 6 views or ranges of the same data.

Use it for time ranges (24h, 7d, 30d, All) above charts and for view modes (Timeline, Board, List). The selected segment carries `aria-pressed="true"` and is lifted on `--surface-raised` with a `--line-strong` inner ring. Put filters in one row above the charts they control. More than six options: use a Menu.

#### Props
```ts
type SegmentedProps<T extends string> = { options: { value: T; label: string; provider?: Provider; marker?: { icon: IconName; label: string } }[]; value: T; onChange: (v: T) => void; size?: "md" | "sm"; fill?: boolean; "aria-label": string }
// fill stretches it to its container, the options sharing the width equally: the model menu's Claude and Local tabs (T-089).
```
An option's `provider` puts that provider's logo before the label, for filters by tool.
An option's `marker` is a 12px amber icon after the label with a screen-reader word (`label`), for a tab that holds something the owner must act on: the Review tab shows a pause icon while a review or QA prompt waits. Use it only for "waiting for you"; the icon is never the only signal because the word is read out.

### Chip

![Chip](components/img/Chip.png)

Filter chips narrow a list by status or provider; several can be on at once.

A chip shows a label, an optional StatusDot or icon in front and a count in `--text-muted`. Pressed chips (`aria-pressed="true"`) sit on `--surface-raised` with a `--line-strong` border. Use them above the Jobs board and the Roster table. For one-of-many choices use Segmented.

#### Props
```ts
type ChipProps = { label: string; pressed?: boolean; count?: number; status?: Status; icon?: IconName; onToggle?: () => void }
```

## Inputs

### Field

![Field](components/img/Field.png)

For commands, addresses, names and keys, spread `exactText` onto the input: it turns off a phone keyboard's capitals and corrections.

A labelled text input, with an optional hint or error below it.

- Label above the input in `--text-secondary`, 12px. Hint in `--text-muted`, 11px.
- Inputs sit on `--surface-sunk` with a `--line-strong` border; focus turns the border `--accent` and adds `--shadow-focus`.
- `ch-input--mono` for keys, paths, model ids, token counts and commands.
- Errors: set `aria-invalid="true"` and replace the hint with `ch-field__hint--error`. Say what to enter, not what went wrong: "Enter a whole number up to 5,000,000."
- Secrets are shown masked except the last four characters, and the hint names where they are stored.

#### Props
```ts
type FieldProps = { label: string; hint?: ReactNode; error?: string; mono?: boolean } & InputHTMLAttributes<HTMLInputElement>
// Any other control (select, textarea, a row of controls): the render prop gets the id and ARIA wiring.
type FormFieldProps = { label: string; hint?: ReactNode; error?: string; children: (control: { id: string; "aria-describedby"?: string; "aria-invalid"?: true }) => ReactNode }
```

### Toggle

![Toggle](components/img/Toggle.png)

Switches, checkboxes and choice cards set options; each is a different kind of decision.

| Control | Use |
|---|---|
| `ch-switch` (`role="switch"`) | A setting that applies at once: Auto-merge, Start with Windows. On = `--accent`. |
| `ch-check` (`role="checkbox"`) | Several independent options that apply on Save. Checked = `--primary` fill with a check icon. |
| `ch-choice` + `ch-radio` | One of 2 to 4 options that need a sentence each. Selected card: `--accent` border on `--accent-tint`. |

Put the label on the left and the switch on the right edge of its row, with a one-line hint under the label when the effect is not obvious.

#### Props
```ts
type SwitchProps = { checked: boolean; onChange: (v: boolean) => void; label: string; hint?: string }
type CheckboxProps = { checked: boolean; onChange: (v: boolean) => void; label: string }
type ChoiceCardProps = { selected: boolean; onSelect: () => void; title: string; description: string }
```

### Menu

![Menu](components/img/Menu.png)

A floating list for picking one item, such as a worker or a model, or for row actions.

Opens below its trigger on `--surface-overlay` with `--line-strong` border and `--shadow-overlay`. Items are 30px, with a ProviderMark or 14px icon first and a Kbd or Badge last. Group headings in `--text-muted`. Keyboard: arrows move, Enter picks, Esc closes, typing filters. The trigger keeps `aria-expanded` in sync.

#### Props
```ts
// Renders in a portal and flips to stay on screen. The trigger spreads the props it is given.
type MenuProps = { trigger: (props: MenuTriggerProps) => ReactNode; label: string; placement?: "bottom-start" | "bottom-end" | "top-start" | "top-end"; width?: number; onOpen?: () => void; reserveRight?: number; children: ReactNode }
// reserveRight keeps that many pixels free on the right of the menu, so a MenuFlyout fits beside it: the menu shifts left (T-089).
// Children: MenuItem (checked makes it a radio item), MenuGroup, MenuSeparator, MenuNote.
type MenuItemProps = { onSelect: () => void; icon?: IconName; provider?: Provider; checked?: boolean; hint?: ReactNode; description?: ReactNode; shortcut?: string; tone?: "default" | "danger"; disabled?: boolean; children: ReactNode }
// A setting that flips inside a menu, with a switch at the end of the row (the Own branch row of a new chat's branch menu). The row is the control (role menuitemcheckbox, aria-checked); the switch is only its picture. It does not close the menu.
type MenuSwitchProps = { checked: boolean; onChange: (next: boolean) => void; icon?: IconName; description?: ReactNode; disabled?: boolean; children: ReactNode }
// A heading over related items. With onToggle the heading is a menu item (in the arrow-key order) that folds
// the group without closing the menu; a folded group shows `summary` beside its label (T-033).
// With icon and description the heading looks like an item of the menu ("This branch" in the branch menu, T-228).
type MenuGroupProps = { label: string; note?: ReactNode; collapsed?: boolean; onToggle?: () => void; summary?: ReactNode; icon?: IconName; description?: ReactNode; children?: ReactNode }
// A picker's trigger: <MenuButton trigger={props} icon="folder">acme-shop</MenuButton>
// It shrinks and truncates its label when its row runs out of room (T-036). `size="md"` is the message box's size (T-089); `tooltip` shows a long value (a path) in a box that wraps.
```

### Suggest

![Suggest](components/img/Suggest.png)

The pop-up list above the composer for `/` commands and `@` files (T-089). Unlike Menu it never takes focus: the owner keeps typing, and the parent moves the active row with the arrow keys and picks it with Enter or Tab.

Opens upward from the top edge of its (relatively positioned) parent, on `--surface-overlay` with `--line-strong` border and `--shadow-overlay`, 420px wide, at most 300px tall and scrolling. Rows are 30px: an optional 14px icon, the label (mono for paths), and a muted hint at the end. The active row sits on `--line-strong` (`--surface-raised` equals the overlay in the dark theme). Group headings in `--text-muted`. Clicking a row does not blur the text box.

#### Props
```ts
type SuggestProps = { label: string; groups: { label: string; items: { id: string; label: string; hint?: ReactNode; icon?: IconName; mono?: boolean }[] }[]; activeId: string | null; onPick: (id: string) => void; onActive?: (id: string) => void; note?: ReactNode }
// role="listbox" with role="option" rows and aria-selected; the text box keeps focus.
```

### AttachChip

![AttachChip](components/img/AttachChip.png)

One attached file above the composer's text box (T-089): an icon tile (image or file), the name, its size, and a remove button.

36px high on `--surface-raised` with a `--line` border, radius `--radius-lg`; the name truncates, the size stays whole. An image that was made smaller shows "221 KB (shrunk from 6.0 MB)". While the file is being prepared the tile shows a Spinner; if it failed the border turns `--danger` and the reason replaces the size. The remove button is an icon-only ghost Button named "Remove <file>".

#### Props
```ts
type AttachChipProps = { name: string; kind: "image" | "file"; meta?: ReactNode; state?: "ready" | "busy" | "error"; error?: string; onRemove: () => void }
### Slider

One number in a range. A native range input: a 4px track filled to the value in `--text` over `--line-strong`, a 16px round thumb in `--text`, the focus ring on the thumb. Arrow keys, Home, End and Page keys move it. `onChange` fires while dragging (to show the change at once); `onCommit` fires once with the final value on release or key up (to save it). Used for the text size in Settings > Appearance > Text (T-089).

#### Props
```ts
type SliderProps = { value: number; min: number; max: number; step?: number; onChange: (v: number) => void; onCommit?: (v: number) => void; "aria-label": string }
```

### MenuFlyout

A second list beside an open Menu, opened from one of its rows: the model menu's provider rows (T-089). Same surface as the Menu (`--surface-overlay`, `--line-strong` border, `--shadow-overlay`). It is rendered inside the menu's element, so a click in it is a click in the menu, but placed against the window: 6px right of the menu, level with the row (clamped to the window). Give the Menu `reserveRight={width + 6}` while it is open so the menu shifts left to make room. A row that opens a flyout shows a right chevron; rows that are off open nothing. Open it on hover and on Right arrow.

#### Props
```ts
type MenuFlyoutProps = { anchor: HTMLElement | null; width: number; label: string; children: ReactNode }
```

### Composer

![Composer](components/img/Composer.png)

The message box at the bottom of a chat, with the project, orchestrator and worker pickers in its bar.

- Radius `--radius-xl`, `--surface-card`, `--line-strong` border. Input text 14px.
- Above the box: AttachChips for attached files. Typing `/` or `@` opens a Suggest list. The bar starts with the attach (paperclip) and mic buttons; the mic turns accent while dictating (accent means live).
- The bar holds, left to right: project folder, orchestrator model, worker count, then the job's spend against its limit in mono, attach, and Send (primary icon button).
- Enter sends, Shift+Enter adds a line. While a job runs, Send becomes a danger Stop button.
- Keep the composer pinned to the bottom of the chat column; its width matches the message column (max 720px).

#### Props
```ts
type ComposerProps = { value: string; onChange: (v: string) => void; onSend: () => void; onStop?: () => void; running?: boolean; placeholder: string; pickers?: ReactNode; spend?: { used: number; limit: number } }
```

## Status

### Badge

![Badge](components/img/Badge.png)

A small label for a state, a change or a short id.

- Neutral `ch-badge` for metadata (local, version, branch in mono).
- Tinted badges carry state, always with an icon or dot so colour is never the only signal: `--accent` running, `--success` merged or passed, `--warning` needs review, `--danger` failed.
- Delta pills (+12.4%, −3.1%) use success for good and danger for bad, not for up and down: a cost going up is bad. Use the true minus sign (−).

#### Props
```ts
type BadgeProps = { tone?: "neutral" | "accent" | "success" | "warning" | "danger"; icon?: IconName; dot?: Status; mono?: boolean; children: ReactNode }
type DeltaProps = { value: number; good: boolean; format?: (n: number) => string }
```

### StatusDot

![StatusDot](components/img/StatusDot.png)

A 6px dot that tells an agent's or job's state at a glance; always next to its word.

| State | Class | Token |
|---|---|---|
| Running | `ch-dot--running` | `--accent` with `--shadow-live` glow |
| Needs review | `ch-dot--review` | `--warning` |
| Done | `ch-dot--done` | `--success` |
| Failed | `ch-dot--failed` | `--danger` |
| Idle | `ch-dot--idle` | hollow, `--text-muted` ring |
| Queued | `ch-dot` | `--text-muted` |
| Blocked (T-090) | the `pause` icon, 12px | `--warning` |

Blocked means "needs the owner" (an approval waits, the orchestrator is stuck, a review cap was hit). It is the one state drawn as an icon rather than a dot, so it never reads as a plain warning dot, and it always comes with the word "Blocked" (Badge `tone="warning" dot="blocked"`, or `label`). It is never blue.

These state colours are reserved: never use them for a provider, a chart series or decoration.

#### Props
```ts
type Status = "running" | "review" | "done" | "failed" | "idle" | "queued" | "blocked"
type StatusDotProps = { status: Status; label?: string }  // label shown next to the dot unless the row already says it
```

### ProviderMark

![ProviderMark](components/img/ProviderMark.png)

The provider's official logo on a neutral tile, so the owner sees at a glance which agent or model does the work.

- Logos are the providers' own (Claude Code, Claude, Anthropic, Antigravity, Ollama, OpenAI Codex), from Lobe Icons (MIT). Files and sources: [brand/providers/](brand/providers/) and its README. They are trademarks of their owners and only identify the integration.
- Strata publishes no logo, so it uses a hub monogram in its provider colour until it does. Central API (`freellm`) uses Central's own mark (T-205).
- The tile is always neutral (`--surface-raised` with a `--line` ring): colour logos keep their own colours, monochrome logos take `--text` through `currentColor` so they work in both themes. Never recolour or tint a logo.
- Provider colours (`--provider-*`) stay for what has no logo room: chart series, share bars and timeline dots.
- 24px (`ch-mark`) in rows, menus and chips; 36px (`--lg`) in cards and the roster. Show the provider's name next to it the first time it appears in a view.

#### Props
```ts
type Provider = "claudeCode" | "claude" | "anthropicApi" | "antigravity" | "ollama" | "codex" | "strata" | "freellm"
type ProviderMarkProps = { provider: Provider; size?: "md" | "lg"; showName?: boolean }
```

### MascotAvatar

![MascotAvatar](components/img/MascotAvatar.png)

A small round, animated pixel creature that stands for an agent, so the owner sees who is working and in what state at a glance (T-081). It sits at the left of an agent row, where the `StatusDot` keeps saying the state in words; the mascot never replaces it.

- **Creatures:** Claude Code (a crab-like creature; the outfit says the model tier: Opus a wizard hat, Sonnet a beret, Haiku a straw hat), Gemini and Antigravity (a star), Ollama (a llama), Codex (a cloud), Strata (a stack), FreeLLM (a sprout). `creatureFor(provider, model)` picks one from the agent's provider and model; it returns `null` for anything else, and the avatar then shows the `ProviderMark` on a neutral circle. The `terminal` creature is a plain `>_` mark for a shell command (asset only, not picked by `creatureFor`).
- **Moods follow the `Status`:** `running` works (swings a hammer), `review` and `failed` wait (a question mark), `done` is happy, `idle` and `queued` sleep. A list that has no live state (a saved team) passes `idle`.
- **Look:** 36px (`size-9`) circle tinted with the provider colour (`--provider-*`) at low strength over `--surface-raised`, with a thin ring. The sprite is centred; the hat and hammer may leave the circle past the top. The mascot adds no blue: running is shown by the hammer and by the row's `StatusDot`.
- **Motion:** a twelve-frame CSS sprite animation (`steps(12)`, 1.2s, looping). With `prefers-reduced-motion` it shows one still frame. No runtime drawing and no dependency.
- **Exception to the provider-logo rule:** the creature is original artwork made for this project, not a provider logo, and it is never used where the logo itself is the point (headers, chips, menus, sidebars keep `ProviderMark`).
- `role="img"` with an `aria-label` that names the provider and the state, e.g. "Claude Code, Running".
- Assets: `src/assets/mascots/<creature>-<mood>.png` (a horizontal strip of twelve frames; 37 files, about 170 KB), built in `src/ui/Mascot.tsx`, animation CSS in `src/styles.css` (`.mascot-*`).
- Used in: the agent list of a job (Jobs) and the team list on Home.

#### Props
```ts
type Creature = "claude" | "claude-opus" | "claude-sonnet" | "claude-haiku" | "gemini" | "ollama" | "codex" | "strata" | "freellm" | "terminal"
type MascotAvatarProps = { creature: Creature | null; provider?: string /* logo fallback */; status: Status; label: string /* aria */ }
function creatureFor(provider: string, model?: string): Creature | null
```

### Meter

![Meter](components/img/Meter.png)

A thin bar for a quantity against a limit: budget, context window, quota, steps.

- 6px track on `--surface-raised`, fill in `--text` by default. Turns `--warning` past 80% and `--danger` at 100%, and the number turns with it.
- `progress` is for work getting done rather than a limit filling up (T-083, the chat's Plan): `--warning` while under way, `--success` when full, `--text` at zero. It never turns danger.
- Label left, the value as "used / limit" in mono right, above the bar.
- `ch-steps` shows discrete progress through a job's phases: done in `--success`, the current one in `--accent`.

#### Props
```ts
type MeterProps = { value: number; max: number; label?: string; format?: (v: number, max: number) => string; ariaLabel?: string; warnAt?: number; dangerAt?: number; progress?: boolean }  // defaults: warnAt 80%, dangerAt 100%; ariaLabel names a bar whose text sits elsewhere (T-039, T-046); progress colours work done, not a limit (T-083)
type StepMeterProps = { steps: ("done" | "current" | "todo")[] }
```

## Layout

### SectionHeader

![SectionHeader](components/img/SectionHeader.png)

An uppercase label with a hairline rule that opens each block of a screen.

11px, weight 500, `.04em` tracking, `--text-tertiary`, followed by a 1px `--line` rule to the edge and optional meta text in `--text-muted`. Use it instead of boxed panels: Central groups by rules and space, not by nested cards.

**Collapsible (T-106):** pass `onToggle` and the title becomes a button with a 12px `chev-d` (open) or `chev-r` (collapsed) before it, `aria-expanded` and `aria-controls` (`controls` = the id of the body it hides). Hover lifts the title to `--text`; focus shows the focus ring. The caller owns the state and hides the body; the Extensions tab keeps it per section in localStorage. Without `onToggle` the header is plain text as before.

#### Props
```ts
type SectionHeaderProps = { title: string; meta?: ReactNode; action?: ReactNode; collapsed?: boolean; onToggle?: () => void; controls?: string }
```

### StatCard

![StatCard](components/img/StatCard.png)

One headline number with its label, change and trend. No screen uses it since T-165 (Home's numbers are one line now).

- Label in the `label` style (uppercase, `--text-tertiary`) with a 14px icon on the right in `--text-muted`.
- The number in `stat-xl` (34px, weight 300, tabular figures). Units stay small: write "4.82M", "$31.20".
- Below: a delta Badge (green for good, red for bad, whatever the direction) with its comparison, and a Sparkline of the same metric.
- `--surface-card` on `--bg` with a `--line` border and `--radius-lg`. No shadows on cards.

#### Props
```ts
type StatCardProps = { label: string; icon?: IconName; value: string; delta?: DeltaProps; sub?: string; trend?: number[] }
```

### FileCard

`src/ui/FileCard.tsx` (T-089, mockup `mockups/chat-rendering-proposal.html` scene 1, shot `mockups/shots-chat-rendering/a.png`). One file a reply mentions: a 32px tile with the type in two to four mono letters, the name in `--text` 14px, one muted 12px line (folder, size, line number) and the action on the right ("Open" for code and text, "View" for the rest, "Find" for a missing file).

- Full-width up to 36rem, 1px `--line` border, `--surface-card`; hover lifts to `--surface-raised`. The whole card is the button.
- A file the hub refuses to open (a secret file, or one it can't read) is a dashed card with a `?` tile in `--warning` and the reason in plain words where the detail line goes. It has no action unless the file is only missing ("Find" opens the folder's file list).
- Cards are made by `src/files/ReplyFiles.tsx`: lines that hold only a path become cards in place; other paths in the text are listed after it.

```ts
type FileCardProps = { name: string; detail: ReactNode; tile: string; action?: string; missing?: boolean; onClick?: () => void; title?: string }
```

### TableFrame

`src/ui/TableFrame.tsx` (T-089, scene 3, `c.png`). The one look of a data table in a reply or in the file viewer: `TableFrame` with `Th` and `Td` cells.

- Cells wrap long text, long words and Windows paths inside the cell (`overflow-wrap: anywhere`), 96px minimum and 320px maximum column width; numbers right-aligned with tabular figures; the header row sticks while the rows scroll (frame stops at 24rem unless `tall`); a table wider than the chat scrolls sideways inside its own frame.
- Optional "Copy table" (tab-separated, pastes into a spreadsheet) and "Download CSV" buttons above the frame.
- `src/files/MarkdownBlocks.tsx` plugs it into `Markdown` and decides numeric columns (every filled body cell is a number).

```ts
type TableFrameProps = { children: ReactNode; onCopy?: () => void; onDownload?: () => void; className?: string; tall?: boolean }
```

### QrCode

`src/ui/QrCode.tsx` (T-188). Draws a scannable QR code as a single SVG `<path>` using error correction M and a 4-module quiet zone. Uses `.theme-light` (`bg-bg` and `text-text` via `currentColor`) so modules always render dark on a white tile in every theme, with a 1px `--line` border. Carries `role="img"` and an `aria-label`.

```ts
type QrCodeProps = { value: string; label: string; size?: number; className?: string }
```

### DataTable

![DataTable](components/img/DataTable.png)

Rows of agents, jobs or models with numbers you compare down a column.

- 34px rows split by 1px `--line` rules; no zebra stripes, no outer border. Header in 12px `--text-muted`, not uppercase.
- First column in `--text`, the rest `--text-secondary`. Numbers right-aligned in mono with tabular figures.
- A thin 4px bar in the provider's colour shows each row's share; the number beside it carries the value.
- Row hover lifts to `--surface-raised`; the whole row opens its detail.

#### Props
```ts
type Column<T> = { key: string; header: string; align?: "left" | "right"; mono?: boolean; render?: (row: T) => ReactNode }
type DataTableProps<T> = { columns: Column<T>[]; rows: T[]; rowKey: (row: T) => string; onRowClick?: (row: T) => void; empty?: ReactNode }
```

### JobCard

![JobCard](components/img/JobCard.png)

A job on the Jobs board: its state, title, workers, progress, branch and cost.

- Top line: a state Badge and the job number with elapsed time in mono.
- Title in 14px weight 600, one line, truncated.
- The workers as ProviderMarks, then a step Meter while it runs.
- Footer in mono: the job's branch and its tokens and spend.
- A job waiting for review gets a warning-tinted border and its Merge and Diff actions inline. Merge is primary because it is the decision the card is waiting for.

#### Props
```ts
type JobCardProps = { id: string; title: string; status: Status; elapsed: string; workers: Provider[]; steps?: StepMeterProps["steps"]; branch: string; tokens: string; cost: string; diff?: { added: number; removed: number; files: number }; onMerge?: () => void; onDiff?: () => void; onOpen?: () => void }
```

### NavItem

![NavItem](components/img/NavItem.png)

The sidebar's rows: the app sections, then recent chats with their live state.

- 30px rows, a 16px icon then the label, `--text-tertiary` at rest. Hover and the current page (`aria-current="page"`) lift to `--surface-raised` with `--text`.
- A count Badge on the right only when something needs the owner (running jobs, reviews).
- Recent chats show a StatusDot instead of an icon. Chat titles come from the owner's first message, never from system text.
- The sidebar sits on `--surface-sunk`, one step off the black canvas.

#### Props
```ts
type NavItemProps = { icon?: IconName; status?: Status; label: string; current?: boolean; badge?: number; href?: string; onClick?: () => void }
```

### Disclosure

![Disclosure](components/img/Disclosure.jpg)

A section that shows as one summary row and opens in place (T-053). Used in the terminal and the review panels; the side panel's Overview uses [PanelBox](#panelbox).

- The row is a full-width button (`aria-expanded`, `aria-controls`): a 16px icon (or a small `lead` mark), the title, a short summary value at the end, and a 12px `chev-r` that turns down when open. Hover lifts to `--surface-raised`. The open body sits on `--surface-sunk` under the row.
- `status` puts a StatusDot just before the chevron, such as the local model's load state in This computer (its word as tooltip and screen-reader text).
- `stacked` puts the summary on a second line under the title, for longer values such as a model name. The summary is truncated with an ellipsis.
- The open state is kept per `id` in localStorage, so the owner's choice survives a restart. Several rows can be open at once.
- `attention` opens the row by itself when it turns true (a model that may not fit, context at 75% or more). The owner can still close it. Summaries in a warning state use `text-warning` plus words ("may not fit"), never colour alone.
- Rows sit 8px apart. The body renders only while open, so keep data that feeds the summary in the parent.
- `onActivate` turns the row into a plain button that opens something else, such as a dialog (the chat's Changes row, T-083): no body, the chevron stays pointing right, `aria-haspopup="dialog"` instead of `aria-expanded`. The row shows a pointer cursor.

#### Props
```ts
type DisclosureProps = { id: string; title: string; icon?: IconName; lead?: ReactNode; summary?: ReactNode; status?: ReactNode; stacked?: boolean; attention?: boolean; defaultOpen?: boolean; onActivate?: () => void; children?: ReactNode }
```

### Answer
The headline sentence at the top of a view (T-160, T-161): a 20px icon in a state colour (`ok`, `warn`, `danger` or `muted`), a 20px sentence beside it and an optional muted line of details underneath. Used by Home and the Roster, Extensions, Usage and Jobs tabs. `running` (blue) is for work that is really going on.

#### Props
```ts
type AnswerProps = { icon: IconName; tone: "running" | "ok" | "warn" | "danger" | "muted"; title: ReactNode; announceAll?: boolean; className?: string; children?: ReactNode }
```
The title carries `aria-live="polite"`; pass `announceAll` to move it to the wrapper when changes in the details should be announced too. When `children` is omitted, the details row is not rendered. Inside an [Announcer](#announcer) the title is not live itself.

### Announcer
Says a view's Answer to screen readers through one hidden status line that stays in the page (T-161). A live title is lost when the view swaps the component around it, because a new element is not a change of an old one. Put it once around a view whose answer comes from several components, as Jobs does. An Answer inside reports its title by itself and clears it when it goes away; one Answer at a time.

#### Props
```ts
type AnnouncerProps = { children: ReactNode }
function useAnnounced(title: ReactNode): boolean // for Answer: false when there is no Announcer around it
```

### ExpandRow
A table-like row between hairlines that opens in place to its details (T-157). The caller lays out the cells and owns the open state. The Extensions tab uses it too (T-159). For a section on its own card use Disclosure.

#### Props
```ts
type ExpandRowProps = { open: boolean; onToggle: () => void; details: ReactNode; trailing?: ReactNode; itemId?: string; children: ReactNode /* cells */ }
```
`trailing` is a control that sits before the chevron, such as a switch. It goes beside the row's button because buttons cannot nest, and the rest of the line still opens the row. `itemId` becomes `data-row-id`, so a list can move focus between rows.

### PanelBox

One section of the side panel's Overview (T-151, no reference image in `components/img/` yet; mockup `mockups/side-panel-redesign.html`).

- `PanelBox`: a `line` outline with `rounded-lg` and no fill. Its title is a button (`h3`, `aria-expanded`) that folds it; `meta` is a few words at the end of the title line, shown folded or not, so a folded box still says what matters. `action` is one small button beside the title. The owner's choice is kept under `storageKey` ("1" is folded).
- `PanelBlock`: one part of a box, with an optional small title and something at its end (`trail`). Hairlines split the blocks. A block that has nothing to show renders nothing, so no stray line is left.
- Never put a box, card or shadow inside a box: use blocks, `ListRow` and `LedgerRow`.

#### Props
```ts
type PanelBoxProps = { title: string; meta?: ReactNode; action?: ReactNode; storageKey: string; children?: ReactNode }
type PanelBlockProps = { title?: ReactNode; trail?: ReactNode; children?: ReactNode }
```

### LedgerRow

![LedgerRow](components/img/LedgerRow.png)

One line in the Setup box of the side panel's Overview (T-080, T-151): icon, label, a short value, a hairline above and a chevron.

- With `children` it opens in place under itself behind a thin `line-strong` rule at the left, with no card. With `onClick` it is a plain line for what opens in a dialog. With neither it is just a line.
- A pressable line shows a pointer cursor and a `surface-raised` hover background that reaches 8px past the text on each side. The chevron turns down when open (`aria-expanded`, `aria-controls`).
- `autoOpen` opens it while there is something to watch, until the owner opens or closes it. `storageKey` (a localStorage key) remembers that choice.
- Keep the value short ("None", "2 of 5", "1 running"); it is `text-muted` with tabular figures. Put detail in the open body.
- Use a Disclosure instead when the row sits in a box of its own.

#### Props
```ts
type LedgerRowProps = { icon: IconName; label: string; value?: ReactNode; onClick?: () => void; autoOpen?: boolean; storageKey?: string; children?: ReactNode }
```

### TabStrip

![TabStrip](components/img/TabStrip.png)

The open items of a side panel tool (T-151) and of the Jobs drawer (T-064): one row of tabs that scrolls sideways when it overflows.

- Tabs fill the header's height, 96 to 220px wide, separated by hairlines: a 13px icon, the label (12px, `text-muted` at rest), an optional 11px mono `meta` (a version such as "v3") and a close `x` that shows on hover, keyboard focus and the active tab.
- The active tab lifts to `surface-card` with `text` and a 2px `accent` bottom border. A `marker` dot before the label flags unsaved edits or new agent changes.
- `role="tablist"` with roving focus: Left/Right/Home/End move and select, Delete closes the focused tab, middle-click closes. The active tab scrolls into view.
- `title` carries the full path for the tooltip; labels truncate.
- `closable: false` makes a tab that always stays, such as the side panel's "All files": no `x`, and Delete and middle-click do nothing.

#### Props
```ts
type TabItem = { id: string; label: string; icon?: IconName; meta?: string; title?: string; marker?: ReactNode; closable?: boolean }
type TabStripProps = { tabs: TabItem[]; activeId: string | null; onSelect: (id: string) => void; onClose?: (id: string) => void; "aria-label": string }
```

### Tabs

A row of text tabs for switching the kind of thing a page lists, with a count after each label (T-103, the Extensions screen).

- 13px medium label, `text-tertiary` at rest and `text` when chosen, with a 2px `text` underline that sits on the row's bottom hairline. The count is 11px mono `text-muted`.
- `role="tablist"` with roving focus: Left/Right/Home/End move and select. The row scrolls sideways when it overflows.
- The page marks the list it filters `role="tabpanel"` with `id={panelId}` and `aria-labelledby="{panelId}-{activeId}"`.
- Not for open documents: those are [TabStrip](#tabstrip) (closable, with markers).

#### Props
```ts
type TabsItem = { id: string; label: string; count?: number }
type TabsProps = { tabs: TabsItem[]; activeId: string; onSelect: (id: string) => void; panelId: string; "aria-label": string }
```

### Rail

The column of tool buttons at the window's right edge (T-151, no reference image in `components/img/` yet; mockup `mockups/side-panel-redesign.html`).

- `Rail`: a 64px `nav` (`RAIL_WIDTH`) on `surface-sunk` with a `line-strong` left hairline, above a panel that slides over.
- `RailButton`: 56 x 50px, an 18px icon over an 11px name. `text-muted` at rest, `text` on `surface-raised` on hover and while pressed (`aria-pressed`). A `count` badge (mono, "99+" at most) or a `live` dot sits top right. `detail` says in words what they mean and joins the button's name and tooltip, so neither is colour or number alone. Optional `name` replaces `label` in the accessible name and tooltip, `tone` ("accent", "success", "warning" or "danger") colours the icon and label, and `mark` puts a small dot or icon top right in place of the `live` dot.
- `ShareRing`: an 18px ring that fills with a share, `warning` from 75% and `danger` from 90%. Decorative: put the number in words beside it or in the button's `detail`.
- The Phone button sits apart at the bottom of the rail because it opens a popup, not a panel tool (T-192). The popup is 300px wide, has role `dialog`, and closes on Escape, an outside click or the button.
- The model button (T-232) sits under Browser and a 36px hairline, and its label is the local models' state: No model, Loading, Unloading, In use, Loaded, Needs you or Failed. Blue marks Loading and In use, green Loaded, amber Needs you and red Failed, always with a dot or icon beside the colour. With several models it shows the most important state, in this order: Needs you, Failed, Loading, Unloading, In use, Loaded. A click opens a 330px popup, role `dialog`, titled "Models on this computer": one row per model with its provider logo, name, state, memory, context, who uses it or when it unloads, and Unload for a model nobody uses; a model started in the Strata app has no Unload. The popup closes on Escape, an outside click or the button, and closing it hides failed loads until they fail again; the button hides when neither Ollama nor Strata is installed.

#### Props
```ts
type RailProps = { children: ReactNode; className?: string; "aria-label": string }
type RailButtonProps = { icon: IconName | ReactNode; label: string; shortcut?: string; pressed: boolean; count?: number; live?: boolean; detail?: string; onClick: () => void; onPointerDown?: (e: PointerEvent<HTMLButtonElement>) => void; name?: string; tone?: "accent" | "success" | "warning" | "danger"; mark?: ReactNode; "aria-haspopup"?: AriaAttributes["aria-haspopup"] }
type ShareRingProps = { pct: number; size?: number }
```

### ListRow

![ListRow](components/img/ListRow.png)

One selectable row in a dense list: a file in the tree, a changed file, a commit (T-064).

- 28px full-width button: a `lead` slot (status letter, chevron, icon), the label (12px, or Geist Mono with `mono`), muted secondary text in the children, and a `trail` slot pushed right (counts, badges).
- Hover lifts to `surface-raised`. `selected` keeps `surface-raised` and adds a 2px `accent` left border, so selection never relies on the fill alone.
- `indent` steps 12px per level for trees; tree folders pass `aria-expanded`.
- `detail` adds a muted 11px second line and lets the row grow to 40px (an agent in the chat panel's Team row, T-084). `pointer` shows the pointer cursor for rows that open something.
- Status letters (A, M, D, R, ?) use `success`, `warning`, `danger` and `text-muted` with the letter itself, never colour alone.

#### Props
```ts
type ListRowProps = { selected?: boolean; indent?: number; lead?: ReactNode; trail?: ReactNode; title?: string; mono?: boolean; detail?: ReactNode; pointer?: boolean; onClick?: () => void; onDoubleClick?: () => void; "aria-expanded"?: boolean; children: ReactNode }
```

## Feedback

### Dialog

![Dialog](components/img/Dialog.png)

A modal that asks the owner to confirm a step that cannot be undone, or to fill a short form.

- 440px, `--radius-xl`, `--surface-overlay`, `--shadow-overlay`. Footer on `--surface-sunk` with buttons on the right.
- The title is the question, naming the thing: "Delete worktree for job #139?". The body says exactly what will be lost.
- Buttons repeat the verb: "Delete worktree" and "Keep worktree", never "OK" and "Cancel". The safe one is on the left.
- Esc and the safe button close it; focus starts on the safe button for destructive dialogs.
- `bodyDescribes`: a screen reader says the body with the title. ConfirmDialog always does; use it when the body is what the owner has to know before answering, not for forms or long text.

#### Props
```ts
// A form or any modal content; the footer holds its buttons, safe action first.
type DialogProps = { open: boolean; onClose: () => void; title: string; description?: ReactNode; size?: "sm" | "md" | "lg"; footer?: ReactNode; onSubmit?: () => void; closeDisabled?: boolean; bodyDescribes?: boolean; children?: ReactNode }
// Confirming one step that cannot be undone.
type ConfirmDialogProps = { open: boolean; title: string; tone?: "default" | "danger"; children?: ReactNode; confirmLabel: string; cancelLabel: string; onConfirm: () => void; onCancel: () => void; busy?: boolean }
```

### FindBar

Small floating bar for finding text on a page (Ctrl+F in a chat, T-089). `--surface-overlay`, `--line-strong`, `--shadow-overlay`, `--radius-xl`, placed top right of its area by the parent. A field, the count in Geist Mono ("2 of 5", "No matches" in `--danger`), previous, next and close as ghost icon buttons. Enter is next, Shift+Enter previous, Esc closes. The match marks are not part of the component: the chat uses the browser's CSS Custom Highlight API (`::highlight(hub-find)` on `--warning-tint`, the current one `::highlight(hub-find-current)` on `--warning`), so the chat's markup is untouched.

```ts
type FindBarProps = { value: string; onChange: (v: string) => void; current: number; total: number; onStep: (dir: 1 | -1) => void; onClose: () => void; label?: string; className?: string }
```

### Palette

A search box over a grouped list, opened from the keyboard (Ctrl+K chat search, T-089). 560px, `--radius-xl`, `--surface-overlay`, on a dimmed scrim, 12vh from the top. Group labels in `--text-muted` 11px; a row is a title and one muted line (a path, a snippet with `<mark>` on `--warning-tint`, an age). Up and Down move the highlight (`--surface-raised`), Enter picks, Esc and a click outside close. A status line under the list says "Searching…", "No chats match." and similar. `role="dialog"` with a combobox input and a listbox.

```ts
type PaletteProps = { open: boolean; onClose: () => void; query: string; onQuery: (q: string) => void; placeholder: string; label: string; groups: { label: string; items: { id: string; title: string; detail?: ReactNode }[] }[]; onPick: (id: string) => void; status?: ReactNode }
```

### QuestionCard

The agent asked something with options (Claude Code's AskUserQuestion, T-089). A card (`--surface-card`, `--line-strong`, `--radius-xl`, 560px max) with the question in 13px semibold, a muted hint, then one row per option: a radio (or checkbox for several answers) in `--text` when chosen, the label and a muted description. A last "Other" row opens a text field. Primary "Answer" (disabled until each question has an answer) and ghost "Skip". Several questions stack inside one card. The composer placeholder reads "Waiting for your answer…" meanwhile. Not blue: the card is a decision, not a running state.

```ts
type QuestionCardProps = { questions: { question: string; header?: string; multiSelect?: boolean; options: { label: string; description?: string }[] }[]; onAnswer: (answers: Record<string, string>) => void; onSkip: () => void; busy?: boolean; error?: string | null }
```

### SelectionBar

A tiny floating bar over selected text with text actions (Quote and Copy under a chat reply, T-089). `--surface-overlay`, `--line-strong`, `--radius-lg`, 26px text buttons in `--text-secondary`. The caller gives the viewport position; the bar ignores mouse-down so the selection survives the click. `SelectionAction` is its button.

```ts
type SelectionBarProps = { top: number; left: number; children: ReactNode; label?: string }
```

### ImageViewer

A picture from a reply shown large (T-089): a Dialog (`size="lg"`) titled with the alt text, the image contained within 65vh, one Close button. Esc, the close button and a click outside close it.

```ts
type ImageViewerProps = { src: string | null; alt: string; onClose: () => void }
```

### Toast

![Toast](components/img/Toast.png)

A short notice in the bottom-right corner after something finishes or fails in the background.

Icon in the state colour, one sentence that names the thing, and at most one action (Undo, Retry, Open). Success toasts leave after 5 seconds; error toasts stay until dismissed. Never use a toast for something the owner must decide: use a Dialog or the job's review state.

#### Props
```ts
type ToastOptions = { tone: "success" | "danger" | "info"; message: ReactNode; action?: { label: string; onClick: () => void }; persistent?: boolean }
// <ToastProvider> wraps the app once (src/main.tsx); then const toast = useToast(); toast.show(options).
// show() returns the toast id; toast.dismiss(id) closes it early (an error a later retry resolved, T-101).
// A toast with an action stays 10 seconds, so Undo can be reached.
```

### Callout

An inline notice inside a screen or dialog: a failed load, a skipped file, a limit reached, a built-in rule.

`--danger-tint` or `--warning-tint` with the state colour for problems (announced with `role="alert"`); `--surface-card` with secondary text for success and info. A 14px icon first, one or two sentences. Use a Toast for something that happened in the background, and a Dialog for a decision.

#### Props
```ts
type CalloutProps = { tone: "danger" | "warning" | "success" | "info"; icon?: IconName | null; className?: string; children: ReactNode }
```

### GatePrompt

No reference image: the approved design is the "Waiting for you" mockup (`ch_review_prompt_mockup`, states 1 to 6), kept in the owner's workspace.

What the review and QA gate wants of the owner, as the answer at the top of a job (since T-161; it was an amber box before). It takes the place of the job's own answer. One component serves every prompt and running state; the words and buttons come from the caller (`src/review/GateBanner.tsx`).

#### Variants
The tones of [Answer](#answer): `warn` (pause or alert icon) while the job waits for the owner, `danger` for a failed QA or the round limit, `running` (blue) while a reviewer or QA really runs.

#### Parts
- An Answer: one sentence ("Ready for your review step", "QA failed: npm test"), and below it the task, what is asked and how long it has waited.
- `GateStepper`: Work, Review, QA, Finish in one row, each with an icon and a word. Step states: `done` (check, green), `current` (pause, amber, "waiting for you"), `running` (blue dot), `problem` (alert, amber), `failed` (alert, red), `skipped` (x, muted), `later` (hollow dot, muted). Every amber or red step carries its icon and its word.
- `detail` slot: a `Meter` for the rounds, the rounds list, the failing check with its log tail, or the read-only check list.
- Action row: one primary `Button`, the others secondary, "Open Review tab" ghost (left out inside the Review view, which also shows the steps itself). Buttons are verb + object ("Run review", "Skip review").
- Hint in `--text-muted` under the buttons.

#### States
Static: it has no hover or focus state of its own; its buttons have theirs. A busy action shows the Button's busy state. Disabled actions say why in the hint. The title is `aria-live="polite"`, so a prompt that changes is announced once.

#### Props
```ts
type GateStepState = "done" | "current" | "running" | "problem" | "failed" | "skipped" | "later"
type GateStepItem = { label: string; state: GateStepState; note?: string }
type GatePromptProps = { tone: AnswerTone; label: string; icon: IconName; title: string; steps?: GateStepItem[]; detail?: ReactNode; actions?: ReactNode; hint?: ReactNode; children?: ReactNode }
type GateStepperProps = { steps: GateStepItem[]; className?: string }
```

#### Accessibility
The region is named by `label`. The stepper is an ordered list named "Job steps"; the step the job is at carries `aria-current="step"`. Colour never stands alone: icon plus word on every step.

### Tooltip

![Tooltip](components/img/Tooltip.png)

A small floating label for a chart value or a disabled control's reason.

Shows after 400ms on hover or at once on keyboard focus; chart values use a short delay (60ms). Sits above its trigger and flips below when there's no room; rendered in a portal so scroll areas never clip it; Esc or a scroll closes it. The trigger gets `aria-describedby` while it's open. Chart tooltips list the time first in `--text-muted` (`TooltipTitle`), then each series with its swatch, name and value in mono (`TooltipRow`). Text in tooltips wears text tokens; only the swatch carries the series colour. Built in `src/ui/Tooltip.tsx` (T-042).

#### Props
```ts
type TooltipProps = { content: ReactNode /* empty: no tooltip */; children: ReactElement /* takes a ref and mouse/focus handlers */; delay?: number; side?: "top" | "bottom" }
type TooltipRowProps = { swatch: string /* bg-* token class */; label: string; value: string }
```

### EmptyState

![EmptyState](components/img/EmptyState.png)

What a list or board shows before it has anything, with the one step that fills it.

A dashed `--line-strong` box with a 22px icon, a title that states the fact ("No jobs yet"), one sentence on how items get here, and a secondary button for that step. No illustrations.

#### Props
```ts
type EmptyStateProps = { icon: IconName; title: string; description: string; action?: { label: string; icon?: IconName; onClick: () => void } }
```

### Message

![Message](components/img/Message.png)

The chat's turns: the owner's message, the orchestrator's steps and its reply.

- The owner's message: right-aligned bubble on `--surface-raised`, 14px Geist.
- The orchestrator's tool steps: compact 22px mono lines in `--text-muted`, the agent's name in `--text-tertiary`, a StatusDot while a step runs.
- The orchestrator's reply: no bubble, set in the `assistant` style (Newsreader 16/26). The serif is the hub's voice and appears only here. Its text is rendered with [Markdown](#markdown).
- In chats (ChatView), steps show as a [WorkLine](#workline) between the messages; "Refused: <tool>" lines show too.

#### Props
```ts
type UserMessageProps = { children: ReactNode }
type StepLineProps = { icon?: IconName; status?: Status; agent: string; detail: string; time?: string }
type AssistantMessageProps = { children: ReactNode }  // serif voice
```

### Thought

![Thought](components/img/Thought.png)

`src/ui/Thought.tsx` (T-062, mockup approved 2026-12-12). A model's reasoning, above the step or reply it led to. Used only in the subagent panel (`src/artifacts/SubagentArtifact.tsx`); a chat shows thoughts in its [WorkLine](#workline).

- Live: sparkle icon, "Thinking…" (12px `text-tertiary`), and the newest lines under it, pinned to the end (`max-h-16`), 13px `text-muted` after a `line-strong` left rule. It can't be closed while it streams.
- Done: one row, "Thought for 8s" (or "Thought" when the time isn't known) and a 12px `chev-r` that turns down when open. Closed by default; a click opens the whole text in place. The row is a button with `aria-expanded` and `aria-controls`; hover lifts the text to `text-secondary`.
- Muted and set off by the rule so it never reads as the reply; never the serif voice.

```ts
type ThoughtProps = { text: string; seconds?: number | null; live?: boolean }
```

### WorkLine

`src/ui/WorkLine.tsx` (T-207, mockup `mockups/chat-messages-quieter.html` approved 2026-12-28, which slims down `mockups/chat-messages-redesign.html`). What the agent did after one of its messages, as a small grey count right under it. UI font, never the serif voice. **A command shows only in the agent's own words, or shortened when it gave none.**

**Where it sits.** `ReplyView` in `src/components/chat/ChatTranscript.tsx` shows a reply in the order it came: a message, a WorkLine for the steps after it, the next message. Messages keep their place, size and colour. With `attached` (a message right before it) the line sits 4px under that message. Grouping is `src/chats/replyGroups.ts`. Under them come the answered questions and allowed requests, subagents and task lists, notes (refused, stopped, failed, cost limit) and the DoneRow.

The line is a 12px `text-muted` button with `aria-expanded` and `aria-controls`, and a `chev-r` that turns down when open. No icon, no background. Its click area is taller than the text. It has the same height running, done and closed.

- **Closed:** "5 steps", "5 steps, 1 failed" or "1 step, 1 denied" (`workCount` in `src/chats/steps.ts`). A failure stays grey here: the agent usually fixes it itself.
- **Running:** a spinner and the step in words, or "Thinking…" between steps.
- **Open:** one line per step, behind a `line-strong` left rule. The words are the agent's own summary of a command (Claude Code's `description`, Antigravity's `toolSummary`), else `stepLine`: "Read client.ts", "Ran npm test". A failed step ends with "Failed: exit code 1" in `danger`. A step with a `chev-r` opens to the agent's thinking right after it (`thoughtsOf`: steps that ran together share it, and a last step falls back to the thinking before it), and to the end of a failed one's output in a sunk box. The command itself is never shown (owner, 2026-12-28). A step with neither is plain text.
- **Thoughts** between the steps show in the Everything view: "Thought for 7s" and the text in italic. In Steps they open under their step. Work that was only thinking has no line in the other views.

**Three views.** The header of an open chat has `WorkViewSwitch` (`src/components/chat/ChatViewControls.tsx`), a small [Segmented](#segmented) labelled "How much of the agent's work to show". The choice holds for every chat and after a restart (`src/chats/workView.ts`, localStorage `hub.chat.workView`).

- **Messages:** finished lines are hidden. A running line still shows.
- **Steps** (default): the lines, closed.
- **Everything:** every line open, with the thoughts.

A line can be opened or closed by hand. Picking another view resets it. When the chat is narrow (under 672px), the header hides the tool's chip and the "Start build job" label so the title and the switch fit.

**DoneRow** (in `ChatTranscript.tsx`). Ends a finished reply that did some work, has a known time or was written after a model switch: a check and "Done in 2m 2s, 9 steps, peak 410 MB RAM, Sonnet 5.5" with only the parts that are known. The model's name shows here, not above the reply, where it would push the text down when it arrives. A stopped or failed reply has no DoneRow, its note says how it ended. "Show only the answer" (ghost, `chev-u`) hides the earlier messages and the work lines, and becomes "Show the work"; it shows only when something comes before the answer. "Copy answer" copies the answer and reads "Copied" for a moment. The answer is the last message of a reply that ended on text; without one, both buttons are left out.

**Jump to latest** (`JumpToLatest`, same file as the switch). A small button (`chev-d`, `shadow-overlay`) that floats over the end of the transcript, above the changed-files bar, while the owner is 120px or more from the end. It takes no room. Clicking it goes to the end and follows the reply again (`src/components/chat/useFollowEnd.ts`).

```ts
type WorkLineProps = { items: WorkItem[]; attached?: boolean }  // WorkItem: a step or a thought
type WorkView = "messages" | "steps" | "all"
type JumpToLatestProps = { bottom: number /* px the changed-files bar covers */; onClick: () => void }
```

#### Working row (T-056, T-207)
`WorkingIndicator` in `src/components/WorkingIndicator.tsx`, under the transcript and its pending cards while a reply runs. One line (`role="status"`): spinner, "Working" (or "Waiting for your answer" while a question or permission card in this chat waits), elapsed time in mono and, when known, the RAM of the reply's processes on the right. What the agent is doing shows in the reply's work line, not here. Once the reply ends, the DoneRow takes its place.

#### Changed-files bar (T-097, motion S3)
Docked on the top edge of the message box (`ChangedFilesDock` in `src/artifacts/ChatArtifacts.tsx`): "N files edited +A −D" toggle (opens the file list; the files the agent edited in this chat, kept per chat in localStorage `hub.agentEdits` until git no longer shows them as changed; Review shows the whole folder's diff), a previews button or menu, Review, and a hide button. Hidden by default (a lip on the right of the box's top edge: "N files +A −D", a pulsing accent dot after new edits); the choice is kept per chat in localStorage `hub.changedBar`. The transcript gets bottom padding equal to the shown bar's height, so the bar never covers it. It slides behind the opaque box inside clip windows (`.hub-dock-clip` in `styles.css`), moving only by `transform`, with the `ease-exit` and `ease-spring` tokens; no motion with reduced motion. Nothing shows for a chat where the agent edited nothing and started nothing.

### Markdown

_Code blocks (T-089):_ a header with the language, Copy, and Run for shell blocks inside a chat folder (hidden while the reply streams or when the code holds hidden characters). Run asks "Run in the terminal?" in a small popover next to the button; confirming sends the code to the folder's terminal tab in one write.

`src/ui/Markdown.tsx` (T-026, mockup approved 2026-12-11). Renders an agent's reply like Claude does, with `react-markdown` and `remark-gfm`.

- Inherits the font from its parent (the serif voice in a reply). Paragraphs 12px apart; **bold** in `font-semibold`; headings in sans 18/16/15/14px semibold.
- Inline code: mono 0.82em in `--syntax-number` on `--surface-raised`, `rounded-sm`. A file name in a chat folder is `--link` with a file icon, no fill, its line number in `--text-tertiary`, and opens a menu (`src/files/PathChip.tsx`). Code blocks: mono 12.5px on `--surface-sunk` with a `--line` border, `rounded-lg`, scroll sideways rather than wrap.
- Lists with muted markers, quotes with a `--line-strong` left rule, tables in sans 13px with hairline rows.
- Tables use TableFrame (T-089); a ```chart fence draws a Chart; both are in `src/files/MarkdownBlocks.tsx`.
- Code blocks are coloured by language, and diffs line by line, in `src/files/CodeText.tsx` (T-220, mockup `mockups/chat-color-github-compare.html`, right side). The colours load after the text, never change it, and stay off for an unknown language or over 50,000 characters. An element whose text is split by colours carries `data-find-unit`, so Find in chat reads it as one text.
- Links in `--link`, underlined; they open in the system browser (opener plugin) and never navigate the app. Raw HTML in the text is never rendered.

#### Props
```ts
type MarkdownProps = { text: string; className?: string }
```

### ThemeBackground
Not a `src/ui` primitive: `src/components/ThemeBackground.tsx`, rendered once in `App.tsx` behind the grid (T-030). The full-window media layer of the active custom theme: `<img>` for pictures and GIFs, `<video>` (muted, looped) for MP4 and WebM, `object-cover`, `aria-hidden`, `pointer-events-none`. Blur is a CSS filter with a slight scale so edges don't show. Position and zoom (T-031) are one `translate(x%, y%) scale(z)` transform on the media. It sets `data-bg-chat`, `data-bg-sidebar`, `data-bg-panel` and `--bg-dim` on `<html>`; `styles.css` then makes the roots marked `data-area="chat|sidebar|panel"` see-through with `color-mix` of their own colour at the dim strength. New screens put `data-area="chat"` on their main column root. A video pauses while the window is hidden and stays on its first frame under `prefers-reduced-motion`. The editor and list live in `src/settings/CustomThemes.tsx`, built from Button, Segmented, Checkbox, Badge and ConfirmDialog.

## Charts

### Chart

`src/ui/Chart.tsx` (T-089, scene 4, `d.png`). Bar, line and pie charts from a fenced ```chart block, drawn as SVG in six soft chart colours (`--chart-1` to `--chart-6`: teal, violet, sand, rose, moss, slate; a deeper set in light themes), used in order for series and pie slices. They keep clear of blue (running) and green, amber and red (status). Mockup: `brain/design/mockups/chart-colours-proposal.html`.

- Block format (`src/files/charts.ts`): JSON with `type` (`bar`, `line`, `pie`), optional `title`, `subtitle`, `unit`, and either `labels` plus `series: [{name, values}]` or `data: [{label, value}]`. Up to 60 points and 6 series (a pie takes one).
- Single-series bars show their value above each bar when it fits and no y-axis; otherwise one y-axis with 3 to 6 round ticks. Category labels are thinned and cut with an ellipsis so none overlap; the full label is in the tooltip. A pie lists its slices with value and percent beside it, so no label sits on the ring.
- "Copy image" puts a 2x PNG on the clipboard; "Show data" opens the numbers in a TableFrame.
- Invalid data (bad JSON, a non-number, mismatched lengths, a negative pie slice) draws no chart: a one-line note says why and the table it could read follows (or the block's text when it is not JSON).

```ts
type ChartProps = { spec: ChartSpec }
```

### Sparkline

![Sparkline](components/img/Sparkline.png)

A small trend line with no axes, for the shape of a metric next to its number.

Smooth curve (Catmull-Rom), 1.5px stroke, a gradient fill from 25% to 0, and a 2.5px dot on the latest value. Neutral `--text-tertiary` by default; the series colour when it stands for one provider or for output (`--accent`). Never on its own: always beside the number it summarizes. Hovering the card shows the value under the pointer.

#### Props
```ts
type SparklineProps = { values: number[]; width?: number; height?: number; color?: string /* a token var, default --text-tertiary */; label: string /* aria */ }
```

### HighlightBars
An amount over time as grey bars, with one part picked out (T-157; replaced TokenBars). Example: `mockups/usage-redesign.html`.

- Bars in `--chart-input`; the picked part grows from the baseline in its provider's colour, 2px below the grey rest. Without a pick everything is grey, so many providers never turn into a rainbow.
- One y-axis from 0 to a round number, solid `--chart-grid` lines, 11px mono labels in `--text-muted`. Up to 8 bars all have an x label; more show the first, middle and last.
- Each column is a full-height hover target and tab stop with a Tooltip (the caller fills it) and an `aria-label` with its values. The pick is named in text beside the chart, never by colour alone.

#### Props
```ts
type HighlightBar = { label: string /* axis */; title: string /* screen readers */; value: number; part: number /* of value */ }
type HighlightBarsProps = { bars: HighlightBar[]; partClass: string /* token class */; format: (v: number) => string; tooltip: (i: number) => ReactNode; height?: number; label: string /* aria */ }
```

### PaceBar
How much of a limit is used, with a mark at the share of its time that has passed (T-157). A bar past its mark is running ahead. 4px, `--text` ink, `--warning` from 75%, `--danger` from 90%; the caller prints the number beside it. `role="meter"`, and the mark is read out too. For a plain quantity against a limit use Meter.

#### Props
```ts
type PaceBarProps = { used: number /* 0-100 */; mark: number | null /* 0-100 */; label: string /* aria */ }
```

### ShareRow
One part of a whole as a pressable row: mark, name, a bar against the largest part, amount and a short note (T-157). Grey bar; its own colour while pressed (`aria-pressed`). Pointing at it can preview the pick in a chart beside the list. Long names are cut with a title.

#### Props
```ts
type ShareRowProps = { lead?: ReactNode; name: string; pct: number; value: string; note?: ReactNode; pressed: boolean; barClass: string /* token class */; onToggle: () => void; onPreview?: (on: boolean) => void }
```

### Heatmap

![Heatmap](components/img/Heatmap.png)

Agent activity by weekday and hour, in five steps of one grey ramp.

`--heat-0` to `--heat-4`, one hue from near-black to near-white (sequential, never a rainbow). 16px cells, 3px radius, 3px gaps. Each cell has a Tooltip with its day, hour and value. A "Less to More" legend sits below.

#### Props
```ts
type HeatmapProps = { values: number[][] /* 7 rows x 24 hours, raw */; rowLabels: string[]; rowNames: string[]; formatValue: (v: number) => string; label: string /* aria */ }
```
Steps come from the largest value (`heatStep`): 0 is no activity, then 1 to 4 by quarters. Cells are hover targets but not tab stops (168 would bury the page), so the screen states the busiest hour in text beside the chart. Built in `src/ui/Heatmap.tsx` (T-042).

### Timeline

![Timeline](components/img/Timeline.png)

A Gantt of what each worker did during a job, with a "now" line.

- One row per agent that worked, the lead first, with its logo and name; the others share one muted line. The name is a button that filters the output below. Segments by state: done and cancelled `--line-strong`, running `--accent`, review outlined, blocked and failed outlined in `--warning` and `--danger`. Each segment names its state in its label.
- A dashed `--text` "now" line. Hovering a segment shows its task, duration and tokens.
- Built for the Jobs screen as `src/jobs/JobTimeline.tsx`: a segment runs from the task's creation to the end of its agent's run (`src/jobs/timelineBars.ts`), and segments in a row never cover each other. The orchestrator's row shows one line for the whole job.

#### Props
```ts
type TimelineProps = { rows: { id: string; label: string; provider: Provider; segments: { start: number; end: number; state: "done" | "running" | "review" | "failed"; title: string }[] }[]; now: number; span: [number, number] }
```

### QuotaRing

![QuotaRing](components/img/QuotaRing.png)

A ring for a subscription quota or rate-limit window, with the percentage inside.

6px stroke on a `--surface-raised` track, round cap, starting at 12 o'clock. The ring shows what is left: `--text` by default, `--warning` at 20% left or less, `--danger` when none is. The label below names the plan and window ("Claude Code 5h"), the detail when it resets. Use a Meter instead when the limit is money.

#### Props
```ts
type QuotaRingProps = { percentLeft: number; label: string; detail?: string; size?: number }
```

### UsageDial

Two thin rings and no text, 20px: the outer ring is the 5-hour limit, the inner ring the weekly limit, each filled to the share used, over a `--line-strong` track. Neutral (`--text-secondary`) normally, `--warning` from 70% used, `--danger` from 90%. Colour is never the only signal: the button around it carries an `aria-label` with the words ("5-hour limit 78% used, weekly limit 94% used"), and pressing it opens a window with each limit, a Meter, the share used and when it resets. Sits right of the message box between the model button and Send (T-089).

#### Props
```ts
type UsageDialProps = { fiveHourUsedPct: number | null; weeklyUsedPct: number | null; warnAt?: number; dangerAt?: number; label: string }
```

### StackedArea

![StackedArea](components/img/StackedArea.png)

How a whole splits into parts over time: one band per part, stacked from the bottom. Used for RAM in Usage > Memory (T-063).

- The bottom band is the neutral one (`--text-tertiary`, the hub app); the others wear their provider colour at 85% opacity. Never more than one band per provider.
- Three `--chart-grid` lines at quarters, no y axis: the legend carries the numbers. Mono axis labels in `--text-tertiary` under the chart (oldest, newest).
- The legend sits above the chart: each part's swatch, name and latest value in mono. While the pointer is over the chart, a 1px `--text-muted` line marks the point and the legend shows that point's values, with its time on the left.
- `role="img"` with an `aria-label` saying what it shows. Built in `src/ui/StackedArea.tsx`.

#### Props
```ts
type AreaTone = "neutral" | "claude" | "ollama" | "antigravity" | "freellm" | "strata" | "codex"
type StackedAreaProps = { series: { key: string; label: string; tone: AreaTone; values: number[] }[] /* bottom first */; height?: number; format?: (v: number) => string; pointLabel?: (i: number) => string; axis?: string[]; label: string /* aria */ }
```
