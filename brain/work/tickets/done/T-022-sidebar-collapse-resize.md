# T-022: Collapse chat lists and resize the sidebar

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
"Show more" in the sidebar's chat lists only ever grows the list, with no way back. The sidebar also has a fixed 240 px width. Goal: a way to collapse lists again, and a sidebar the owner can drag to any width, like Claude desktop.

## Decision
Mockup approved by the owner on 2026-12-11:
- Every chat list that was expanded shows "Show less" next to "Show more", which returns it to the first 3 chats. The folder list gets "Show fewer folders" the same way.
- Projects header: a "Collapse all" button closes every open folder and tool row. Chats header: a chevron collapses or opens the whole loose-chats section (remembered).
- A drag handle on the sidebar's right edge: 200 to 420 px, double-click resets to 240, arrow keys move it 16 px when focused (`role="separator"`). The width is remembered in localStorage.

## Changes
- `src/chats/ProjectsTree.tsx`: Show less / Show fewer folders, Collapse all, Chats section toggle (`hub.sidebar.chatsOpen`).
- `src/components/SidebarResizer.tsx` (new): `useSidebarWidth` and the separator handle; `Sidebar.tsx` renders it, `App.tsx` feeds the width to the grid as `--sidebar-w`.
- `brain/design/brand/icons/collapse.svg` and regenerated `src/ui/icons.tsx`.
- Branch `feat/T-022-sidebar-quota-antigravity`.

## Verification
- Dev UI (`npm run dev`, mock data): Show more then Show less on a tool row; Show 4 more folders then Show fewer folders; Collapse all closes every folder; Chats chevron hides and shows the section; dragging the edge gave 339 px and was remembered; double-click reset to 240; ArrowRight gave 256. No console errors.
- Code review: added `aria-valuetext` and a 2px focus line on the handle.
- npm typecheck, lint, format:check pass.
- Owner tested it in the running dev app on 2026-12-11. Screenshots: [T-022-031-shots](T-022-031-shots/).
