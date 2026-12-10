# T-001: Scaffold Tauri 2 + React + Tailwind app

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-09 · **Closed:** 2026-12-09
- **GitHub Issue:** -

## Summary
Create the Tauri 2 project (Rust core, React + TypeScript + Tailwind via Vite), the module folders from ARCHITECTURE.md, a mock provider, and the run/build/test/lint commands in CLAUDE.md. Check idle RAM against the ~80 MB target.

## Decision
- Generated with `create-tauri-app` (react-ts template) in a scratch folder, then copied in, so nothing in the repo was overwritten. Demo code removed.
- Tailwind v4 with `@tailwindcss/vite`; DESIGN.md tokens as CSS variables mapped with `@theme`, so light and dark switch in one place. Theme follows Windows through `prefers-color-scheme` in the webview rather than a Rust round trip.
- Provider contract: `ProviderEvent` enum over a std `mpsc` channel plus a cancel closure; no async runtime added yet. Rejected: pulling in tokio now, before any real provider needs it.
- Lead decisions from DESIGN.md's open list: Georgia for the serif (no bundled font), Tabler icons, native title bar, NSIS installer only.
- CSP set to self plus Tauri IPC (the template shipped with none).

## Changes
Root: `package.json`, `package-lock.json`, `index.html`, `vite.config.ts`, `tsconfig*.json`, `.gitignore`, `.vscode/`. UI: `src/main.tsx`, `src/App.tsx`, `src/theme.ts`, `src/styles.css`, `src/components/{Sidebar,ChatView,ContextPanel}.tsx`. Core: `src-tauri/` (config, `lib.rs`, `providers/{mod,mock}.rs`, placeholder `orchestrator`, `harness`, `workspace`, `usage`, `store`). Docs: CLAUDE.md (commands), ARCHITECTURE.md, DESIGN.md, README.md. Branch `feat/T-001-scaffold`. Commits: `git log --grep=T-001`.

## Verification
- `npm run build`: typecheck and Vite build pass (JS 71 KB, CSS 3.5 KB gzipped).
- `cargo test`: 3 passed (streaming, cancel, serialisation). `cargo clippy --all-targets -- -D warnings`: clean. `cargo fmt --check`: clean.
- `npm run tauri build`: release exe and a 1.44 MB NSIS installer.
- Launched the release exe: window opens in dark mode matching the approved layout (screenshot checked).
- Idle RAM, empty shell: `central-hub.exe` 32 MB; with its WebView2 processes 350 MB working set in total. Working sets double-count shared memory; the private total was 81 MB. The owner chose to count the whole app and trim WebView2: see [T-006](T-006-trim-webview2-ram.md).
