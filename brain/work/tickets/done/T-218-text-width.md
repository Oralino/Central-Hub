# T-218: Text size changes the width instead of how much fits on a line

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-31 · **Closed:** 2027-01-01
- **GitHub Issue:** -

## Summary
Changing the text size in Settings, Appearance, Text made the chat column wider or narrower, so every line kept the same number of characters. The owner asked for an audit of all the text settings. Approved fixes: the chat's width, a message box that follows it, line spacing on the owner's own messages, documents in the side panel, the code font in open terminals, and a Settings preview that shows the chat width.

## Cause
- **Chat and side panel documents:** the text is scaled with CSS `zoom`, which also scales the `max-width` of what is inside. At 12, 15 and 20 px the 760px column measured 608, 760 and 1013px, with the same number of characters per line.
- **Message box:** a fixed 840px, whatever the chat width.
- **Line spacing:** only the replies had the class that reads it.
- **Terminals:** the code font was read once, when a terminal was made.
- **Preview:** it never used the chat width.

## Decision
- Widths inside a zoomed area are divided by the text scale in `styles.css`. Rejected: scaling font sizes instead of `zoom`, as every size in the chat is a fixed px value.
- "Full" is now a very large length instead of `100%`, as a percentage must not be divided by the scale.
- The message box is the chat width plus 80px, so Comfortable looks as before. On Home it stays as wide as Home.
- At Normal line spacing the owner's messages go from 1.45 to 1.65, the same as the replies.
- The Settings window is narrower than most chat widths, so the preview draws the width to scale and says how many characters fit. Rejected: shrinking the sample text, which would be too small to read.
- **Documents** in the side panel (the document tab, and the simpler viewer for files opened from a reply) also follow the chat font and line spacing (owner, after the first mockup). Their width stays 46rem, and the terminal keeps its own spacing and only the code font: it needs letters of one width, and extra spacing breaks drawn boxes. The hints in Settings now say what each setting covers.
- At Normal line spacing documents go from 1.7 (and 1.6 for the text of Word files in the viewer) to 1.65.
- Left alone: Gemini chats and the side panel's Overview don't follow the text settings (the owner has not decided), the phone app doesn't apply them, and at "15 px" replies are 16px and the owner's messages 14px.
- **Phone:** the chat there uses the same styles at the default settings. Its screen is narrower than every width, so only the owner's message spacing changes.

Mockup: `brain/design/mockups/text-settings-documents.html`.

## Changes
Branch `fix/T-218-text-width`, PR [#188](https://github.com/Oralino/Central-Hub/pull/188), merged as `be864a8`. Commits: `0c3cdac`, `5199fb9`. Files: `src/styles.css`, `src/settings/chatWidth.ts` (new), `textStyle.ts`, `TextSettings.tsx`, `src/components/ChatView.tsx`, `chat/ChatTranscript.tsx`, `chat/ChatWaits.tsx`, `src/artifacts/DocumentArtifact.tsx`, `src/files/viewers/data.tsx`, `src/terminal/sessions.ts`, `tests/settings/chatWidth.test.ts` (new).

## Verification
- **Dev app, chat** (debug port, an existing chat opened, nothing sent): at 12, 15 and 20 px the column stays 640, 760 and 960px for Narrow, Comfortable and Wide, and the same paragraph takes 3, 4 and 5 lines at Comfortable. The message box measures 720, 840 and 1040px with its side padding, and fills the area at Full. At 1280px with both side columns open nothing overflows. Home and its message box stay 792px at Wide.
- **Dev app, document:** `DESIGN.md` in the full-window side panel is 736px at 12, 15 and 20 px.
- **Dev app, terminal:** an open terminal changed from Geist Mono to Courier New and back at once, and its rows were fitted again. This was driven by setting the style variable Settings sets, not through the font menu.
- **Dev app, Settings:** each chat width was clicked and the text size moved with the arrow keys; the preview, the saved value and the chat followed. The owner's settings were compared with a copy afterwards and are unchanged.
- **Dev app, document font and spacing:** a Markdown file in the document tab, and a Markdown and a Word file in the viewer, were checked with the default font at Normal, Verdana at Tight and Geist at Roomy. Body, headings and spacing followed, code stayed in the code font, nothing overflowed. The document tab's Word styles were checked with Word-style HTML put into the page, not with a real Word file. These were driven through the style variables Settings sets.
- **Light theme:** the Settings preview only, in the browser mock.
- **Checks:** format, lint, typecheck and build, 283 frontend tests, `cargo fmt --check`, clippy and 1294 Rust tests pass.
- **Review:** one reviewer (Gemini Hydrogen). One finding, rejected: `document.fonts?.load().then()` skips the whole chain when `fonts` is missing. The QA searches found nothing. The same reviewer checked the document changes as a follow-up: no findings. The frontend checks were run again after them; the Rust ones were not, as no Rust code changed.
- **Not tested:** a phone, the failed queued message's new spacing, and Gemini chats, whose own messages now also follow line spacing.
