# T-219: A linked web image in Markdown puts a link inside a link

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-31 · **Closed:** 2027-01-01
- **GitHub Issue:** -

## Summary
Opening a Markdown file with a badge (an image inside a link, as in this repo's `README.md`) logs React errors: "`<a>` cannot be a descendant of `<a>`". Found while testing T-218.

## Cause
`src/ui/Markdown.tsx` draws a web image as a named link, because the app's content policy blocks web pictures. Inside a Markdown link that makes two nested links, so which address a click opens is unclear.

A related fault in the chat: clicking a picture that is a link opened the link and also the large picture, because `ReadingLayer` listens for every picture click.

## Decision
- Inside a link, a web image shows only its name, as that link's text, with a thin border so badges in a row stay apart. Without the border they read as one long link. Outside a link nothing changes.
- It uses the existing `InLink` context, which already stops file chips from nesting a button in a link.
- A click on a picture inside a link only follows the link, and the pointer says so.
- Left alone: a linked local picture with no alt text still gives its link no name for screen readers.
- **Phone:** it uses the same Markdown component, so it gets the fix.

## Changes
Branch `fix/T-218-text-width` (with T-218), PR [#188](https://github.com/Oralino/Central-Hub/pull/188), merged as `be864a8`. Commit: `2313f9a`. Files: `src/ui/Markdown.tsx`, `src/components/ReadingLayer.tsx`.

## Verification
- **Dev app:** this repo's `README.md` in the side panel has no nested links, logs no nesting error, and each badge keeps its own address.
- **Dev app, chat:** a sample reply was drawn in an open chat (nothing sent) with badges, a badge without a name, a picture inside link text, a lone web picture, and a picture with and without a link. Clicking a badge and the linked picture opened one address each, the link's own (the calls were caught, not sent to the browser). The linked picture no longer opened the large view; the plain one still did.
- **Checks:** format, lint, typecheck and build, and 283 frontend tests pass. No Rust code changed, so the Rust checks were not run again.
- **Review:** the T-218 reviewer (Gemini Hydrogen) as a follow-up: no findings.
- **Not tested:** a phone, the light theme, and a linked picture from the chat's folder (an inline picture was used).
