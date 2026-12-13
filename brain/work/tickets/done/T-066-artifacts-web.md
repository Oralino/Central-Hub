# T-066: Web artifacts: browser preview and live component (phase 2)

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
Phase 2 of the artifacts panel (T-064). When an agent builds a web app, the owner had to leave the hub to see it, and the console errors the agent needed never reached the chat. Goal: preview the running dev server inside the panel with its console, network and elements, and render a single React component with props without starting anything. Mockups 6 (browser preview) and 7 (live component) were approved on 2026-12-12.

## Decision
- **Browser preview through a local proxy.** Each preview gets a small proxy on `127.0.0.1` (random port) that forwards only to `localhost`, `127.0.0.1` or `[::1]` over http. It rewrites Host, Origin and Referer to the dev server, drops `Content-Security-Policy` and `X-Frame-Options` so the page can be framed, rewrites `Location`, and passes WebSocket upgrades through, so hot reload keeps working. HTML pages get a small script after `<head>` that reports console messages, errors, fetch/XHR requests and navigation to the panel, and runs the element picker. Other responses pass through untouched. Rejected: loading the dev server directly in the iframe, which gives no console or network and fails on servers that refuse framing; a second WebView, which costs RAM and can't sit inside the panel.
- **Which server:** the panel probes common dev ports (Vite, Next, Angular, Astro, Storybook and others) on this PC, skipping the hub's own. When an agent runs a dev command in a chat, the edit card offers "Preview" for the port that answers. The owner can also type any local address. Remote addresses and https are refused.
- **Dev tools:** Console (with "Ask the agent to fix N errors", sent to the chat), Network (method, status, time) and Elements (picked element's selector, size, box and font, with "Mention in chat"). Desktop, tablet (820×1180) and phone (390×844) sizes, scaled to fit.
- **Live component in a sandbox.** One component file plus its relative imports (60 files max) is compiled in the browser with Sucrase and rendered by React 19 inside an iframe from a separate local server whose page has `sandbox="allow-scripts"` (opaque origin) and the CSP `default-src 'none'`: the component can't use the network, read files or reach the hub. Props are edited as JSON; an exported `previews` object (name → props) gives presets, and the first one is used until the owner types their own. Lines changed since the previous version are tinted. Tailwind (browser build) loads only when the project's `package.json` uses it.
- **RAM:** both artifacts are lazy chunks. The sandbox runtime (React, ReactDOM, Sucrase; about 430 KB) is bundled into the live component chunk and Tailwind is its own chunk, so nothing loads until one is opened. The proxies and the sandbox server are threads that only start on first use.
- App CSP gains `frame-src 'self' http://127.0.0.1:*` for the two iframes.
- Seven icons: globe, monitor, tablet, phone, arrow-left, arrow-right, pointer. No new kit components.

## Changes
Branch `feat/T-066-artifacts-web`.
- Core: `src-tauri/src/artifacts/preview.rs`, `preview_inject.js`, `preview_tests.rs`; commands `artifact_preview_open`, `artifact_preview_ports`, `artifact_sandbox_url` in `lib.rs`; CSP in `tauri.conf.json`.
- UI: `src/artifacts/PreviewArtifact.tsx`, `ComponentArtifact.tsx`, `sandbox/runtime.ts`; panel, store, chat edit card, file tree and code artifact entry points; `vite.config.ts` builds the sandbox runtime as a virtual module; dependencies `sucrase`, `@tailwindcss/browser`, dev dependency `rolldown`.
- Docs: ARCHITECTURE.md (Artifacts), DESIGN.md (Artifacts panel), icons.

## Verification
- `cargo test --lib artifacts::preview_tests`: 8 tests (address rules, script position, chunked bodies, request and response rewriting, an end-to-end fake dev server, the page shown when nothing answers, the sandbox CSP, the port probe).
- Typecheck, lint, format check, frontend build (the runtime is only in the live component chunk, Tailwind in its own chunk).
- UI checked in the browser dev build with a sample page and component: console, network, element picker, device sizes, presets, errors.
- Not yet run on Windows with a real dev server.
