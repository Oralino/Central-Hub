# T-077: Side panel: artifacts as tabs, Activity as its own panel, one panel per chat

- **Type:** change (design proposal first)
- **Status:** proposal, waiting for the owner's decision on the layout
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -

## Summary
Open artifacts replace the context panel, so reading what the agent is doing and reading a file are either-or, and the panel is the same for every chat. Proposal: one tabbed side panel that hosts the artifacts, a separate Activity panel, and a side panel that belongs to each chat.

## Decision (for the owner)
- **Two switches** at the top right: Activity and Side panel. Docked, they sit side by side; with the side panel open, Activity steps aside and shows as a floating card over the chat. Below 1200 px wide, either slides over the chat.
- **Side panel:** one column with a Chrome-style tab strip. Their code, diff, files, git, component and browser artifacts open as tabs in it; the artifact bodies are unchanged. `+` lists what can be opened.
- **Per chat:** each chat has its own tabs and open state, kept in memory, and the panel is closed when the app starts.
- **Jobs screen** keeps the artifacts drawer.
- Mockup: `brain/design/mockups/side-panel-proposal.html` (states: Activity docked, side panel empty, browser, terminal, + menu, Activity over the side panel, narrow window, Changes pop-up). Screenshots in `shots/T-077/`. The page shown inside the browser tab is only a stand-in.
- **Questions:** is losing "artifacts take the context panel's place" acceptable? Does the Activity panel stay beside T-072's rows or become them?

## Changes (after approval)
Two PRs. First: `ArtifactPanel` split into a reusable `ArtifactHost`, no change for users. Second: `SidePanel`, `sideTabs`, `usePanel`, `PanelSwitches`, `App.tsx` wiring, `store.focus`, `kinds.ts`.

## Verification
- Built and tried in the owner's private build since 2026-12-12; checked in the browser dev build (tabs, per chat, narrow window).
- Screenshots of the mockup states: `shots/T-077/`.
