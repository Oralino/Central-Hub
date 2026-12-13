# T-077: Side panel: artifacts as tabs, Activity as its own panel, one panel per chat

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-13
- **GitHub Issue:** -
- **PR:** feat/T-077-side-panel (draft)

## Summary
Open artifacts replace the context panel, so reading what the agent is doing and reading a file are either-or, and the panel is the same for every chat. One tabbed side panel hosts the artifacts, Activity becomes its own panel, and the side panel belongs to each chat.

## Decision
- **Two switches** at the top right: Activity (list icon) and Side panel (panel icon). Docked, one column shows at a time; with the side panel open, Activity steps aside and shows as a floating card over the chat, beside the side panel, and its switch moves to the end of the chat header. Below 1200 px window width, either panel slides over the chat.
- **Side panel:** one column with a Chrome-style tab strip. The code, changes, files, history, terminal, component and browser artifacts open as tabs in it; the artifact bodies are unchanged. `+` lists what can be opened; with no tab the panel lists the same launchers.
- **Per chat:** each chat has its own open state and front tab, kept in memory; the panel is closed when the app starts. Activity's open state and both widths are saved (`localStorage`).
- **Jobs screen** keeps the artifacts drawer.
- The side panel stays mounted (hidden) while closed, so pages in its tabs keep running.

## Changes
- `src/artifacts/ArtifactPanel.tsx`: split into `ArtifactHost` (toolbar plus every body kept mounted, only the front one shown) and `ArtifactPanel`, the Jobs drawer, which uses it.
- `src/artifacts/store.ts`: a `focus` counter bumped when something asks for an artifact; `src/artifacts/kinds.ts`: the tab icon of each kind.
- `src/components/`: `usePanel` (state of both panels), `SidePanel`, `sideTabs` (launchers, front tab per chat), `PanelSwitches`, `PanelResizer`, `ContextPanel` (now the Activity panel: docked, floating, slide-over; same content as before).
- `src/ui/ChromeTabs.tsx` and the `.sp-tab` rules in `src/styles.css`: the tab strip, specified in COMPONENTS.md.
- `src/App.tsx`: the artifacts grid column and `useArtifactsWidth` are gone; wiring for the panels, the per-chat state, the artifacts a chat shows (its folder's, plus the browser) and Ctrl+Shift+B / Ctrl+` shortcuts. `src/components/ChatView.tsx`: `headerExtra` and `reserveRight`.
- Icons `list` and `panel` (SVGs in `brain/design/brand/icons/`, `npm run icons`).
- Docs: DESIGN.md Layout, COMPONENTS.md (ChromeTabs), ARCHITECTURE.md.
- Behaviour change: leaving the Chat screen unmounts the side panel's artifacts (the Jobs drawer hosts them there), so unsaved edits in a code tab are lost when switching screens; switching chats or closing the panel keeps them.

## Verification
- `npm ci`, `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build`, and in `src-tauri` `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`: all pass (no Rust changed).
- Browser dev build (`npm run dev`, mock data), dark theme, driven with Playwright: Activity docked, empty side panel, browser, files, changes, code and history tabs, a terminal tab, six tabs open (tabs shrink), Activity floating beside the open side panel, a second chat with its own closed panel, and a 1000 px window with each panel sliding over the chat. Screenshots in `brain/work/tickets/shots/T-077/`.
- Not checked in a real Tauri window: the browser tab shows its start page only (no page loaded), and pages running in a hidden panel were not observed.