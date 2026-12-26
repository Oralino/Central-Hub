# T-172: The HTML preview was unreadable in the dark theme

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
In the dark theme, the file viewer's HTML preview showed black text on the dark panel when the page sets no colours of its own.

## Cause
The preview frame asks for a light page (`color-scheme: light`), so text is black, but a frame without a background is transparent and showed the panel behind it. A design canvas frame holding a full HTML page had the same gap.

## Decision
The frames get the existing `artifact-paper` class (white in every theme, as PDF pages have). A page with its own background covers it. Rejected: following the theme, because a page without colours is black on white in a browser too.

## Changes
Branch `feat/T-170-open-project-html`. `src/files/viewers/media.tsx`, `src/artifacts/CanvasArtifact.tsx`.

PR https://github.com/Oralino/Central-Hub/pull/160. Commits:
- `1c2c061` docs: record the notification and canvas tests (T-171, T-172)
- `4eb68e2` fix: show the HTML preview on white paper in the dark theme (T-172)

## Verification
- **Dev app, 2026-12-26:** in the dark theme a page without colours is black on white and a page with its own background keeps it; the light theme looks as before ([screenshot](T-172-img/preview-themes.png)).
- **Design canvas, dev app:** a full page without colours is black on white, one with its own background keeps it, an HTML fragment looks as before, in both themes ([screenshot](T-172-img/canvas-themes.png)).
- **Checks:** Prettier, ESLint, typecheck, build, clippy with warnings as errors and `cargo fmt --check` pass; `cargo test` passed twice in a row (1129 tests). Reviewed by GPT-6-Luna (Codex): no findings.
