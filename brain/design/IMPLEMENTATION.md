# Implementing the v2 design (T-021)

How to move the app from DESIGN.md v1 to v2 "Telemetry" without breaking it, and how new UI is built afterwards. For what it should look like see [DESIGN.md](DESIGN.md), [COMPONENTS.md](COMPONENTS.md) and [mockups/](mockups/); for the rules every change must follow see [UI-RULES.md](UI-RULES.md).

## Where things stand
- Tokens: `src/styles.css`, v1 names (`--surface-side`, `--text-primary`, provider text/tint pairs), mapped to Tailwind with `@theme inline` (`bg-side`, `text-fg`, `border-line-strong` ...).
- Theme: `src/theme.ts` toggles `.dark` on `<html>`; Settings offers system, light and dark. Default is system.
- Components: none shared. About 88 `<button>`s across 18 files each carry their own class string; only `src/extensions/ui.tsx` exports `BTN_PRIMARY`, `BTN_SECONDARY` and `INPUT`.
- Icons: `@tabler/icons-react` in 17 files.
- Fonts: system fonts (Segoe UI, Georgia, Cascadia Mono). `color-scheme` is not set, so WebView2 draws white scrollbars on the dark theme.

## Target layout
```
src/
  styles.css            tokens (from brain/design/brand/tokens.css) + base styles
  theme.ts              default "dark"; still supports system / light
  ui/
    index.ts            re-exports everything below
    icons.tsx           <Icon name="jobs" size={16} />, generated from brain/design/brand/icons/*.svg
    ProviderMark.tsx    official logos from brain/design/brand/providers/
    Button.tsx  Segmented.tsx  Chip.tsx
    Field.tsx  Switch.tsx  Checkbox.tsx  ChoiceCard.tsx  Menu.tsx  Composer.tsx
    Badge.tsx  StatusDot.tsx  Meter.tsx
    SectionHeader.tsx  StatCard.tsx  DataTable.tsx  JobCard.tsx  NavItem.tsx
    Dialog.tsx  Toast.tsx  Tooltip.tsx  EmptyState.tsx  Message.tsx
    charts/ Sparkline.tsx  TokenBars.tsx  Heatmap.tsx  Timeline.tsx  QuotaRing.tsx
  assets/providers/*.svg   copied from brain/design/brand/providers/
```
Props for each component are specified in [COMPONENTS.md](COMPONENTS.md). Styles come from Tailwind utilities on tokens; [brand/components.css](brand/components.css) is the visual reference for every state, not a file to import.

## Plan: one PR per step
Each step is small enough to review, keeps CI green and leaves the app usable. Every step runs the [UI review checklist](UI-REVIEW-CHECKLIST.md).

1. **Foundations** (no visual change to layouts)
   - Replace the token blocks in `src/styles.css` with [brand/tokens.css](brand/tokens.css). Its last block keeps the v1 utility names (`bg-side`, `text-fg`, `bg-claude-bg` ...) as aliases, so every screen reskins at once without touching components.
   - Fonts, bundled (the app is offline-first; no CDN): `npm i @fontsource-variable/geist @fontsource-variable/geist-mono @fontsource/newsreader` (all SIL OFL 1.1), import them in `src/main.tsx`, and set `--font-sans`, `--font-mono`, `--font-voice` as in tokens.css.
   - `theme.ts`: default preference becomes `"dark"`; keep system and light. `color-scheme` is set by tokens.css (fixes the white scrollbar).
   - Check idle RAM with `scripts/measure-ram.ps1` after `npm run tauri build` (limit 200 MB).
2. **Icons and provider logos**
   - Generate `src/ui/icons.tsx` from `brand/icons/*.svg` (a map of path data, rendered with `stroke="currentColor"`, `strokeWidth={1.6}`), plus `ProviderMark`.
   - Replace `@tabler/icons-react` imports file by file; remove the dependency when none are left.
3. **Base components**: Button, Field, Switch, Checkbox, Menu, Dialog, Badge, StatusDot, Tooltip, Toast, SectionHeader, EmptyState in `src/ui/`. Replace `BTN_PRIMARY`, `BTN_SECONDARY` and `INPUT` in `src/extensions/ui.tsx` with them.
4. **Shell**: Sidebar (NavItem, new logo, recent chats with StatusDot), Composer, context panel.
5. **Screens**, one PR each, matching the mockups: Home (a new start screen in the mockups with StatCards, recent chats and quota rings; DESIGN.md v1 makes the chat the home, so this one needs the owner's explicit OK), Chat (Message, JobCard inline), Jobs (Timeline, board), Roster, Usage (TokenBars, Heatmap), Extensions, Settings.
6. **Cleanup**: delete the v1 alias block in `styles.css`, any leftover v1 class strings, and the `@tabler/icons-react` dependency. Close T-021.

## Tailwind utility names (v2)
| Need | Utility |
|---|---|
| Canvas, sidebar, card, hover/selected, overlay | `bg-bg`, `bg-surface-sunk`, `bg-surface-card`, `bg-surface-raised`, `bg-surface-overlay` |
| Text inks | `text-text`, `text-text-secondary`, `text-text-tertiary`, `text-text-muted` |
| Borders | `border-line`, `border-line-strong` |
| Primary button | `bg-primary text-on-primary` |
| State | `text-accent bg-accent-tint`, `text-success bg-success-tint`, `text-warning bg-warning-tint`, `text-danger bg-danger-tint` |
| Provider (charts only) | `bg-provider-claude`, `stroke-provider-ollama` ... |
| Radius | `rounded-xs` 3, `rounded-sm` 6, `rounded-md` 8, `rounded-lg` 12, `rounded-xl` 14 |
| Shadow (overlays only) | `shadow-overlay`, focus: `shadow-focus` |
| Fonts | `font-sans`, `font-mono`, `font-voice` |

## Keeping tokens in sync
`brain/design/brand/tokens.json` is the source. `tokens.css` is generated from it (light on `:root`, dark on `.dark`, Tailwind `@theme` mapping, v1 aliases). Change a value in tokens.json, regenerate tokens.css, copy it into `src/styles.css`, and update the tables in DESIGN.md in the same PR.

## Verifying a UI change
- `npm run typecheck` and `npm run build`.
- `npm run dev` runs the frontend with the dev mocks (`*/devMock.ts`) in a browser; check every changed screen in dark and light, at 1000×640 (window minimum) and at 1440×900.
- Keyboard pass: Tab through the screen, Esc closes overlays, focus ring visible.
- Screenshots in the PR, plus the ticked checklist.
