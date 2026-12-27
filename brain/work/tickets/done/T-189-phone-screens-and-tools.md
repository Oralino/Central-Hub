# T-189: Central's screens and tools on the phone

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-27, **Closed:** 2026-12-27
- **GitHub Issue:** -
- **PR:** #168, merged as `89eb0a6`

## Summary
Step 2 of the phone app ([T-187](T-187-phone-app.md)), on top of the connection from [T-188](T-188-phone-connection.md): the desktop's chats, jobs, usage, roster, extensions, memory and settings on the phone, and a chat's changes, files, terminal and browser. Written afterwards on 2026-12-27: the commits named this ticket before the file existed.

## Decision
- **The desktop's own screens, not copies.** `src/phone/DeskScreen.tsx` shows the same components inside the phone's frame, and `src/phone/phone.css` adapts size and layout. A change on the desktop reaches the phone without extra work. Rejected: separate phone versions of each screen.
- **Files only in folders Central works in**, never the whole home folder. **Terminals only the phone's own**, after a confirmation. **Pages** are confirmed once per phone and page (`src-tauri/src/phone/grants.rs`).
- **The browser is a picture.** The page runs on the PC and the phone gets an image and sends taps, because the page may be signed in there.
- **Chats keep the sidebar's three levels** (project, tool, chat), plus search.
- **The phone follows the PC's theme.** A custom theme uses its base colours, without the background picture.

## Changes
Branch `feat/T-187-phone-app`, PR #168. Commits: `e6a4860`, `ac2adad`, `f0e5bc6` (with T-190), `433b385`, `40fd35f`, `57b7aba`.
- `src/phone/` (`DeskScreen`, `ChatsScreen`, `ToolsScreen`, `BrowserScreen`, `ConfirmSheet`, `routes.ts`, `phone.css`), `src-tauri/src/phone/grants.rs`, `src-tauri/src/browser/phone.rs`, `src/artifacts/TreeArtifact.tsx`, `src/artifacts/DocumentArtifact.tsx`, `src/terminal/sessions.ts`.
- Fixed in the review on 2026-12-27: "This computer" was an empty screen; the phone was always dark whatever the PC's theme; the Settings close button was drawn over a tab's text.

## Verification
The test runs are in [T-187](T-187-phone-app.md#verification). On 2026-12-27 all 12 screens were checked in dark and in light, in headless Chrome at 390 x 844 over the Tailscale address: each has content, no sideways scrolling and no script errors. The light theme was forced on the test phone only, so the PC's setting stayed as it was.

Not tested: an iPhone.
