# UI rules for agents and contributors

Read this before writing or changing any UI in Central. It is the short, enforceable version of the design system; the full reasoning is in [DESIGN.md](DESIGN.md) and [brand/BRAND.md](brand/BRAND.md). These rules apply to every agent (Claude Code, Antigravity, Codex, Ollama-backed workers) and to people.

## Before you start
1. Read [DESIGN.md](DESIGN.md) (layout, screens, tokens) and the entries you need in [COMPONENTS.md](COMPONENTS.md).
2. Open the mockup of the screen you are touching in [mockups/](mockups/). Match it.
3. Find the component in `src/ui/`. Use it. If it does not exist, see "Adding a component" below.

## Hard rules (MUST / NEVER)

### Tokens
- MUST use design tokens for every colour, radius, shadow and font: Tailwind utilities generated from [brand/tokens.css](brand/tokens.css) (`bg-surface-card`, `text-text-muted`, `border-line`, `rounded-lg`, `font-mono` ...) or `var(--token)`.
- NEVER write a raw hex, `rgb()`, Tailwind palette colour (`bg-zinc-900`, `text-blue-500`) or arbitrary value (`bg-[#111]`, `rounded-[10px]`) in a component.
- NEVER add a token in a component file. New tokens go in `brand/tokens.json`, then regenerate `brand/tokens.css`, then update DESIGN.md.

### Colour meaning
- Greys carry the layout. Colour only means **state** or **provider**. The one exception is the text of a reply (T-220): `link` marks what can be clicked (web links, file names), and the `syntax-*` colours mark code.
- `accent` (blue) means running, live, focus or output tokens. NEVER use it for a button fill, a link-coloured decoration or a brand flourish.
- `success`, `warning`, `danger` are state only, and MUST come with an icon, dot or word, never colour alone.
- Provider colours (`provider-*`) are for charts, share bars and timeline dots. Providers are otherwise shown with their official logo in a `ProviderMark`. NEVER recolour or tint a logo, and NEVER draw your own provider icon.

### Components
- MUST use `src/ui/` components (Button, Field, Menu, Dialog, Badge, StatusDot, ProviderMark, StatCard, DataTable, ...). NEVER hand-roll a `<button className="...">` with its own class string.
- One primary button per region. Destructive actions use the danger button and a Dialog that names what will be lost.
- Icons come from the hub set (`src/ui/icons`, sources in [brand/icons/](brand/icons/)): 1.6px stroke, 16px in navigation, 14px in buttons, 12 to 13px in dense rows. NEVER mix in another icon library or emoji.
- Charts follow [COMPONENTS.md#charts](COMPONENTS.md#charts): one y-axis, thin marks, a legend for two or more series, a hover tooltip, text in text tokens.

### Layout and type
- Keep the three columns: sidebar, main, context panel. Group with `SectionHeader` and space; NEVER nest cards inside cards; no shadows on cards.
- Geist for UI, Geist Mono for anything a machine wrote (tokens, costs, paths, branches, ids, timestamps), Newsreader only for the orchestrator's replies.
- Use the type styles in DESIGN.md. Nothing below 11px. Tabular figures for numbers that line up.
- Spacing on the 4px grid (`space-*` tokens or Tailwind's 1 = 4px scale).

### Copy
- Sentence case. Buttons are verb + object ("Run job", "Delete worktree"). No "please", no exclamation marks, no "Success!".
- Name the thing: "Job #142 merged into hub/job-142". Errors say what happened and what to do.
- Costs and tokens always carry units ("$3.10", "412k tok").
- NEVER use a middle dot (U+00B7) as a separator or decoration (owner, 2026-12-24). Use a comma ("5 done, 2 running"), brackets ("Antigravity (Gemini)"), a colon ("Ollama: qwen3:14b"), a sentence or a new line. This also covers text the Rust core sends to the UI, and mockups. ESLint enforces this across all of `src/` (T-158).

### Accessibility
- Text contrast 4.5:1 in both themes (the tokens already pass; do not lighten them).
- Every interactive element is keyboard reachable and shows the focus ring. Icon-only buttons have `aria-label`.
- Live job status and logs use `aria-live="polite"`. Respect `prefers-reduced-motion`.

### Safety rules that touch UI (from CLAUDE.md)
- Secrets are never rendered: show masked values (`sk-ant-••••3f9a`) and say they live in Windows Credential Manager.
- Writes to other tools' configs, merges and deletes only happen on an explicit owner action, after a preview Dialog.

## Adding a component
1. Check COMPONENTS.md and `src/ui/` again. Prefer a variant of an existing component over a new one.
2. Add the spec to COMPONENTS.md: purpose, variants, states, props, accessibility, and a reference image in `components/img/`.
3. Build it in `src/ui/` from tokens only, with all states (hover, focus, pressed, disabled or busy, error).
4. A new screen or a layout change needs a mockup shown to the owner before it is built (CLAUDE.md, Design).

## Before you open the PR
Run through [UI-REVIEW-CHECKLIST.md](UI-REVIEW-CHECKLIST.md) and paste it, ticked, into the PR description with a screenshot of each changed screen in the dark theme (and light, if you touched colours).
