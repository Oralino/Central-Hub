# Central Hub

Central Hub is a Windows desktop app where one orchestrator model plans software work and hands it to other agents (Claude Code, Antigravity, Ollama, Strata, the Anthropic API, FreeLLM), each in its own git worktree. The brand is called **Telemetry**: the app should feel like an instrument panel for a team of agents. Black, quiet, exact, with colour only where something is alive.

This book is the source of truth for the look of the app. Tokens live in `tokens.json`; components are plain CSS classes (prefix `ch-`) in `components.css`, each with a live preview and guidelines.

## Principles

1. **Data is the decoration.** No gradients, illustrations or glow for their own sake. Big light numbers, thin charts and hairline rules make the screen.
2. **Colour means something.** Greys carry the layout. Blue (`--accent`) means running. Green, amber and red are state. Each provider has one fixed colour. Nothing else is coloured.
3. **Keep the structure, sharpen the parts.** Sidebar, chat with the composer at the bottom, context panel on the right. The redesign changes how each part looks, not where it is.
4. **Show the work.** Agents' steps, branches, tokens and costs are visible and set in mono. The owner should never wonder what an agent is doing or what it costs.
5. **Ask before anything irreversible.** Merges, deletes and writes to other tools' configs always pass through a Dialog that names what will change.

## Logo

The mark is an **orbit**: a core with a ring around it, the orchestrator and the work it holds together, and one signal-blue satellite on the ring, the agent that is running right now. It is the only place the logo uses colour. The satellite cuts a clean gap in the ring (a mask, not a painted outline), so the mark sits on any background.

| Asset | Use |
|---|---|
| `logo/mark-on-dark.svg` | Sidebar header, about screen, on `--bg` or `--surface-sunk`. |
| `logo/mark-on-light.svg` | On white, in docs and the light theme. |
| `logo/app-icon.svg` | Windows taskbar, installer, Start menu. Black tile, 14/64 corner radius. |
| `logo/wordmark-on-dark.svg`, `wordmark-on-light.svg` | Mark plus "Central Hub" in Geist 600, for the README, installer and splash. |

- Minimum size 16px for the mark. Smaller than that, use the app icon instead.
- Clear space around the mark equals the satellite's diameter.
- Never recolour the satellite or the ring, move the satellite, add a glow, put the mark on a photo, or set "Central Hub" in another typeface.
- The wordmark's text is live Geist; outline it before using it outside the app.

## Colour

Two themes from the same rules. **Dark is the product**; light exists for docs, exports and owners who ask for it.

**Surfaces** step up from pure black: `--bg` (#000) for the canvas, `--surface-sunk` for the sidebar and inputs, `--surface-card` for cards, `--surface-raised` for hover, pressed and selected, `--surface-overlay` for menus and dialogs. Borders are `--line` (hairlines and rules) and `--line-strong` (controls and overlays). Never add shadows to cards; only overlays have `--shadow-overlay`.

**Text** has four inks: `--text` for primary content and numbers, `--text-secondary` for body and table cells, `--text-tertiary` for labels, `--text-muted` for hints, axes and timestamps. All four pass 4.5:1 on `--surface-card` in both themes (muted is 4.9:1 in dark).

**Primary** is not a colour: `--primary` is near-white in dark and near-black in light, so primary buttons read as the strongest thing on screen without spending a hue.

**State** colours are reserved and always come with an icon, dot or word:

| Token | Dark | Light | Means |
|---|---|---|---|
| `--accent` | #3B9EFF | #0B6BCB | running, live, focus, output tokens |
| `--success` | #3FCF6E | #15803D | done, merged, passed, good change |
| `--warning` | #F5A524 | #A16207 | needs review, near a limit |
| `--danger` | #FF6B6B | #DC2626 | failed, stopped, destructive, bad change |

Each has a `-tint` for badge and card backgrounds.

**Providers** have fixed colours, assigned once and never reused for anything else:

| Provider | Token | Dark | Light |
|---|---|---|---|
| Claude Code, Anthropic API | `--provider-claude` | #D9774E | #B4532A |
| Ollama | `--provider-ollama` | #3BAFA0 | #00897A |
| Antigravity | `--provider-antigravity` | #9077EE | #6D4FD8 |
| FreeLLM | `--provider-freellm` | #7DA82C | #4D7C0F |
| Strata | `--provider-strata` | #DB5D97 | #BE185D |
| Codex | `--provider-codex` | #A1A1A1 | #52525B |

The dark set was checked for colour blindness on #0E0E0E (every adjacent pair stays apart under protanopia, deuteranopia and tritanopia). In light, Strata and FreeLLM come close for some readers, so a provider's colour always travels with its logo and name. Logos sit on neutral tiles; provider colours are for charts, share bars and timeline dots.

## Typography

- **Geist** for everything in the interface. Weights 300 (big numbers), 400, 500 (labels, buttons), 600 (titles). Fallback: Segoe UI Variable.
- **Geist Mono** for anything a machine wrote or reads: tokens, costs, branches, paths, model ids, keys, timestamps, axis labels. Fallback: Cascadia Mono.
- **Newsreader** only for the orchestrator's replies in chat (`assistant` style, 16/26). The serif is the hub's voice; it never appears in chrome.

| Style | Size / line / weight | Use |
|---|---|---|
| `stat-xl` | 34/40/300 | StatCard numbers |
| `stat-md` | 26/32/300 | Secondary numbers, panels |
| `title` | 18/24/600 | Screen titles |
| `heading` | 15/22/600 | Card and dialog titles |
| `body-lg` | 14/21/400 | Chat messages, composer |
| `body` | 13/20/400 | Default interface text |
| `caption` | 12/16/400 | Table headers, hints |
| `label` | 11/14/500, uppercase, .04em | SectionHeader, stat labels |
| `mono`, `mono-sm` | 12 and 11 | Data |

Numbers use tabular figures everywhere they line up.

## Layout and space

- 4px grid: `--space-1` (4) to `--space-10` (40). Card padding 14×16, screen gutters 24 to 28.
- Radius: `--radius-xs` 3 (bars, meters), `--radius-sm` 6 (badges, kbd), `--radius-md` 8 (buttons, inputs), `--radius-lg` 12 (cards), `--radius-xl` 14 (composer, dialogs).
- The window keeps v1's three columns: sidebar 240px and context panel 260px on `--surface-sunk`, main column on `--bg`. Chat content is at most 720px wide.
- Group with SectionHeaders and space, not boxes inside boxes.

## Iconography

42 interface icons in `icons/`, drawn for Central Hub on a 24px grid: 1.6px stroke, round caps and joins, no fills. Use them at 16px in navigation, 14px in buttons and 12 to 13px in dense rows, coloured with the text ink of their context (the SVG files ship in #8F8F8F; inline them with `stroke="currentColor"` in the app).

Providers are shown with their **official logos** (`providers/`): Claude Code, Claude, Anthropic, Antigravity, Ollama and OpenAI Codex, taken from Lobe Icons (MIT). They are trademarks of their owners and only identify the integration. Show them on a neutral tile (ProviderMark), never recoloured. Strata and FreeLLM publish no logo, so they use a hub monogram in their provider colour until they do.

## Charts

- Pick the form by the job: a headline number is a StatCard, a trend is a Sparkline, tokens over time are TokenBars, activity is a Heatmap, a job's agents are a Timeline, a quota is a QuotaRing or Meter.
- Input tokens are neutral grey (`--chart-input`), output tokens are `--accent`. Providers wear their own colours. Heatmaps use the one-hue grey ramp `--heat-0` to `--heat-4`.
- Thin marks, 4px rounded data ends, 2px gaps, dashed `--chart-grid` lines, mono axis labels in `--text-muted`. One y-axis only.
- Every chart has a hover tooltip and a legend when it has two or more series. Text in charts uses text inks, never the series colour.

## Voice and copy

The hub speaks like a calm senior engineer: short, specific, no exclamation marks.

- Sentence case everywhere. Buttons are a verb plus its object: "Run job", "Merge into main", "Delete worktree".
- Name the thing: "Job #142 merged into hub/job-142", not "Success!".
- Errors say what happened and what to do: "Strata worker stopped: rate limit (429). Retry in 2 min."
- Empty states state the fact and the next step: "No jobs yet. Describe what to build in a chat."
- Costs and tokens are always shown with units: "$3.10", "412k tok".
- The interface ships in English; Spanish follows the same rules.

## Accessibility

- Text meets 4.5:1 on its surface in both themes; icons and control borders 3:1.
- Every control is reachable by keyboard and shows the blue focus ring (`--shadow-focus`).
- State never relies on colour alone: dots come with words, badges with icons, timeline segments with fill and outline.
- Motion: `--duration-fast` (120ms) for hover and press, `--duration-base` (200ms) for panels, `--duration-chart` (300ms) for data. Respect "reduce motion" by turning off the running stripes and glow.
- Set `color-scheme: dark` on the root so WebView2 draws dark scrollbars and form controls.

## Do and don't

| Do | Don't |
|---|---|
| One primary button per region | Blue buttons (blue means running) |
| Big light numbers with a delta and a sparkline | Pie charts, 3D, dual axes |
| Hairline rules and uppercase section labels | Cards inside cards, drop shadows on cards |
| Official logo on a neutral tile + name | Recoloured or tinted logos, provider colour alone |
| Mono for data | Mono for prose |
| Serif only for the orchestrator's replies | Serif in buttons, labels or headings |
