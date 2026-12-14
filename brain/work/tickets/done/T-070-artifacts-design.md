# T-070: Design artifacts: images and SVG, design system, design canvas (phase 4)

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
Phase 4 of the artifacts panel. Agents that do UI work produce icons, logos, token files and screen mockups; the panel showed them as text or not at all. Mockups 15 (design system), 16 (design canvas) and 17 (image/SVG) were approved on 2026-12-12.

## Decision
- **Opening files:** `fileKind` maps `*.canvas.json` → canvas; `*tokens.json`, `*.tokens`, `tokens.css` → design system; png/jpg/gif/webp/bmp/ico/avif/svg → image. Name checks run before the extension, since canvases and tokens are JSON too.
- **Image:** checker, dark or light backdrop; Fit or fixed zoom (Ctrl + wheel); details (size, file size, main colours to copy, version); previews at 16, 24, 32 and 48 px. When the agent changes the file, a before/after slider (drag or arrow keys) and side by side compare it with the previous version (rasters kept as data URLs up to 3 MB). SVG renders through `<img>`, so scripts inside never run; its size comes from width/height or the viewBox; "Edit source" opens it in the code editor. Export SVG, PNG (512 px for SVG) or ICO (16 to 256 px PNG entries).
- **Design system:** reads W3C design tokens or Style Dictionary JSON (`$value`/`value`, `{alias}` references), lists of `{ name, value, usage }` with one value per theme (this repo's `brain/design/brand/tokens.json`), flat maps, and CSS custom properties per mode (`:root`, `.dark`, `[data-theme]`, prefers-color-scheme). Shows colour swatches (click to copy) with WCAG contrast checks, aliases, type samples, spacing and radius scales, shadows, sample components drawn with the file's tokens, other tokens and usage rules; a mode switch; tokens changed since the previous version are ringed. Export CSS variables, W3C JSON or a Tailwind v4 `@theme`. Editing stays in the code editor ("Edit source").
- **Design canvas:** a `*.canvas.json` file lists screens (`file` relative to the canvas and inside the project, or inline `html`; width, height, optional x/y) and `flows` between them. Screens draw in `sandbox=""` iframes (no scripts, forms or navigation) that inherit the app CSP (no network). Pan (drag, wheel, hand tool), zoom (Ctrl + wheel, buttons, Fit), minimap, flow lines, screens changed since the last load ringed, comment pins on a spot of a screen, sent to the chat together (clipboard when no chat is open). Double-click a screen to open its HTML. Export all screens as one web page or one screen's HTML; every value placed in the exported page (canvas name, screen names, sizes, screen HTML in `srcdoc`) is HTML-escaped, since the file is opened from disk. Rejected: PNG/PDF/.fig export of screens (needs a browser renderer in the core); the web page export prints to PDF.
- **Binary Save as:** `artifact_download_bytes` takes the raw IPC body (no JSON array) and the name in a header, so a PNG or ICO export doesn't pass through JSON.
- **RAM:** each body is its own lazy chunk; no new libraries.
- Three icons: image, palette, canvas. No new kit components; `.bg-checker` and `.bg-dots` in `styles.css`.

## Changes
Branch `feat/T-070-artifacts-design`, on top of `feat/T-069-artifacts-documents`.
- Core: `artifact_download_bytes` and `percent_decode` in `artifacts/mod.rs` (the text download shares its Save dialog); test in `artifacts/tests.rs`.
- UI: `ImageArtifact.tsx`, `TokensArtifact.tsx`, `tokens.ts`, `CanvasArtifact.tsx`, `exportCss.ts` (stylesheets of exported files, moved out of the components); dev samples in `devMockDocs.ts`.
- Docs: ARCHITECTURE.md, DESIGN.md, icons.

## Verification
- `cargo test --lib artifacts::`: 48 pass (new: export names are percent-decoded).
- Token parsing checked with a script on this repo's `tokens.css` (4 modes, 120 tokens, aliases typed by what they point at) and `tokens.json` (list shape), and on W3C JSON with an alias.
- Typecheck, lint, format check, frontend build.
- UI checked in the browser dev build: an SVG logo the agent recoloured (slider), a PNG on the dark backdrop, a token file with light and dark modes and two changed tokens, a 3-screen canvas with a changed screen and a comment.
- Not yet run on Windows with real files.
