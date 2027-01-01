# T-226: File cards in a chat don't open on the phone

- **Type:** bug
- **Status:** done
- **Opened:** 2027-01-01 · **Closed:** 2027-01-01
- **GitHub Issue:** -

## Summary
On the phone, tapping a file card in a chat (HTML, PNG, or any other file) did nothing. Everything else in a chat that opens a viewer was dead the same way: a file name in a reply, Review, a subagent or background task. In the HTML viewer, **Open in browser** led to an empty Browser screen.

## Cause
- **Nowhere to show it.** A card adds the file to the list of open files (`src/files/open.ts`). The desktop shows that list in its side panel. The phone shows it only on its separate tools screen (`ToolsScreen`), and nothing went there.
- **Filed under no chat.** Only `ToolsScreen` said which chat is in front, so a file opened from the chat screen belonged to "new chat" and didn't show even after going to the tools by hand.
- **The browser never got the address.** The phone's Browser screen lists the pages open on the PC and ignored the page a viewer asked for.

## Decision
- **Go to the tools screen with the file in front** (`src/phone/toolsChoice.ts`). Back returns to the chat. Rejected: a second viewer inside the chat screen, since the tools screen already has the viewers, tabs and closing.
- **`OpenInTools` is a component that draws nothing**, so a change in the open files doesn't redraw the chat. Leaving the chat resets the chat in front, so something opened elsewhere (Jobs) doesn't land in the last chat.
- **A page is passed on by its address**, because the phone's browser has no tabs. It goes through `browser_phone_open`, so the confirmation stays. A cancelled or refused page leaves its address in the box to try again.
- **A file's full path is sent, not the relative one** (`pageAddress`): the PC refuses a path outside the chat's folder, and `v1.2/page.html` alone would be read as a website.
- **A new chat is found by the tools screen before its first reply ends** (`started` moved up to `DeskScreen`).
- **The viewer's bar grows with its buttons**: the phone's larger Preview/Source switch stuck out of it by 4 px. On the desktop it stays 40 px.
- No new command, so no change in `policy.rs`.

Not covered: links from the **Jobs** screen on the phone (a task's changes, its files, History) still have nowhere to open, since a job has no tools screen.

Works together with T-227 (the desktop side of opening HTML files, in another branch), which sends HTML cards straight to the browser.

## Changes
Branch `fix/T-226-phone-file-cards`, [PR #193](https://github.com/Oralino/Central-Hub/pull/193), merged 2027-01-01 as `afc0044`. Commit `8672319` fix: open a chat's file cards on the phone (T-226). `src/phone/toolsChoice.ts` (new), `src/phone/DeskScreen.tsx`, `src/phone/ToolsScreen.tsx`, `src/phone/BrowserScreen.tsx`, `src/phone/toolsKeys.ts`, `src/files/viewers/common.tsx`, `tests/phoneTools.test.ts`.

## Verification
**In the dev app** (real core, real files and browser), with the phone page at 390 px and as the whole window, in scratch chats (archived afterwards):
- PNG, HTML, Markdown, CSV and JS cards open on the tools screen with that file in front; one with a real mouse click. Back returns to the chat and it stays there.
- Open in browser shows the real page; a second page, then the first again; leaving the Browser tool and coming back still shows it.
- A file outside the chat's folder is refused with a message, and its address stays in the box.
- A new chat made on the phone page: its card opened during its first reply, and the reply went on.
- Another chat's tools stay untouched, and something opened on a screen without a chat doesn't land in the last chat.
- Desktop: the HTML viewer's bar is still 40 px, with the switch inside it.

**With sample data:** 390 and 320 px, dark and light: ![Viewers](../img/T-226-phone-viewers.png)

**`align`:** 0 off on the picture viewer and the Browser screen. On the HTML viewer one "off", "Source" 1 px above "Preview": text rounding in the shared Segmented control, both buttons measure the same. The "checks" are the scrolling tab strip and the full-width header.

**Checks:** typecheck, lint, format, 311 unit tests (1 new) and the app's debug build pass. `cargo test`, clippy and fmt not run: no Rust changed, CI runs them.

**Review** (Central reviewer, Gemini Hydrogen): one real finding, fixed with a test and checked again: a page address with a web link in its query was taken for a website. It couldn't open the screenshot, so the look was checked only by the lead.

**Not tested:** a real phone over Tailscale, and the fingerprint step before a page opens (neither was changed). The installed Central held the phone port.
