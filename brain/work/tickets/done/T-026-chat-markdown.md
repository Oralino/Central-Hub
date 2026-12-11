# T-026: Show only text in chats and render replies as Markdown

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
The chat view listed every tool step (`swarm`, `read_board`, `read_file`…) between messages, and replies showed raw Markdown: code fences as ```` ``` ````, `**Cause:**` unbolded.

## Decision
Mockup approved by the owner on 2026-12-11.
- Only the conversation's text is shown: tool steps are left out of history and live replies. "Refused: <tool>" lines stay, since the owner has to act on them.
- Replies render as Markdown with `react-markdown` + `remark-gfm` in a new `src/ui/Markdown.tsx`: bold, lists, headings, inline code, code boxes, tables, quotes, links.
- Rejected: `marked` with `dangerouslySetInnerHTML` (a reply could inject HTML into the app's webview); a hand-written parser (fragile). `react-markdown` never renders raw HTML, and links open in the system browser through the opener plugin rather than navigating the app.

## Changes
`src/ui/Markdown.tsx` (new), `src/ui/index.ts`, `src/components/ChatView.tsx`, `src/chats/devMock.ts` (Markdown sample), `package.json` / `package-lock.json`, `brain/design/COMPONENTS.md`, `brain/design/DESIGN.md`. Branch `feat/T-022-sidebar-quota-antigravity`.

## Verification
- Dev UI (mock): a reply with bold, inline code, a fenced block, a list, a link and a table renders correctly; the "Read" tool line is gone. No console errors.
- npm typecheck, lint, format:check pass.
