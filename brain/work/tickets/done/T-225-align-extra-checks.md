# T-225: Add overlap, squeeze, truncation and oval checks to the alignment checker

- **Type:** feature
- **Status:** done
- **Opened:** 2027-01-01, **Closed:** 2027-01-01
- **GitHub Issue:** -

## Summary
During the second pass of [T-224](T-224-align-every-screen.md), four extra checks in a scratch script (`probe.js`) caught real UI faults that `scripts/cdp/align.mjs` could not see: text printed over text (e.g. `"15m"` under `"now"`), descriptions squeezed to one or two words per line, names cut off with empty space beside them, and circular dots/swatches squashed into ovals. The scratch script still gave false alarms (mostly menus covering page text, narrow-by-design columns, capped widths, and class-name matching). This ticket adds all four checks cleanly to `scripts/cdp/align.mjs` with false-alarm guards, unit tests, and dev-app verification.

## Decision
- **Same-layer text overlap (`overlap`):** `collect()` assigns a separate layer id to floating overlays (`fixed`, `sticky`, `role="menu|listbox|tooltip|dialog|alertdialog"`, or `position: absolute` with non-auto `z-index`), clips text line rects to enclosing scroll/overflow containers, and skips `pre`/`textarea`/`select`/`.xterm`/`.cm-editor` and transparent text layers (such as `pdf.js` `.pdf-text`). `textOverlaps()` sorts entries vertically per layer and breaks early once `b.top >= a.bot - 5`.
- **Squeezed text (`squeeze`):** only flags text wrapped to 3+ lines (`< 14` chars/line, `< 140 px` wide) when a sibling on the same flex row took over half the row's width (stops at standalone painted cards/sidebars).
- **Truncated text with free room (`trunc`):** measures unused space beside `text-overflow: ellipsis` elements using clipped element rects (`rect ?? box`), skipping explicit `max-width` caps, grid columns, and centred rows. `check` above 24 px free, `off` from 40 px free and 6+ px cut.
- **Squashed circles (`oval`):** replaces the fragile `size-` class regex with computed border-radius and geometry on rounded leaf/icon boxes, excluding switches/progress bars/sliders/thin bars (`h < 7`), wide pills (`w/h >= 1.75`), and interactive `button`/`a` horizontal pills while catching horizontally squashed dots/swatches (`w < h - 1`) and vertically squashed flex-column circles.
- No phone version: this is a developer verification script, not an app screen.

## Changes
Branch `fix/T-224-align-every-screen` (pushed to `feat/T-222-alignment-checker`), PR [#191](https://github.com/Oralino/Central-Hub/pull/191), merged as `dc7b215`. Commit: `b669a46`. Changed: `scripts/cdp/align.mjs`, `scripts/cdp/README.md`, `tests/scripts/align.test.ts`, `brain/work/TASKS.md`, `brain/work/tickets/done/T-225-align-extra-checks.md`.

## Verification
- **Unit tests:** 4 new test groups in `tests/scripts/align.test.ts` (18 total in file, 310/310 across suite) covering positive cases and false-alarm guards for all four rules.
- **Real dev app (`npm run dev:debug`, 1280 × 800, 125%):**
  - Swept 10 real screens (Home, Home with Model menu open over page text, Needs you, Jobs, Roster, Extensions, Usage, Settings > Text, Providers, Tools): 0 false alarms from the 4 new rules.
  - Planted 4 real faults (`overlap`, `squeeze`, `trunc`, `oval`) plus 5 negative controls (`max-width` capped label, `10×5` progress bar, `role="switch"` `36×20`, `36×24` pill `<button>`, and an unpainted `position: absolute; z-index: 20` overlay wrapper): `cdp.mjs align "#t225-probe"` reported exactly the 4 planted faults (`4 off, 0 to check`) and 0 false alarms, then cleaned up cleanly.
- **Checks:** `npm run format:check`, `npm run lint`, `npm run typecheck`, `npm test` (310/310), and `npm run build` pass. No Rust files changed.
- **Review and QA:** Gemini Hydrogen (`codex-qa-2`) found 1 Bug (`truncated()` using `.box.r` instead of `.rect.r`), 1 Should fix (`startsLayer` requiring `painted` on `z-index` absolute wrappers), and 2 Considers (vertical sweep-line pruning in `textOverlaps()` and skipping pill `<button>`/`<a>` in `widerSquashed`). All four were fixed, re-tested in the dev app and unit tests, and confirmed clean on follow-up (`continue_from`). QA searches passed.
- **Not tested:** live 390 px phone run with the new rules, light theme, two separate floating overlays colliding with each other, and long multi-thousand-node chat scrollbacks.
