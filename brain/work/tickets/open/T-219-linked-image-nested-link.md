# T-219: A linked web image in Markdown puts a link inside a link

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-31 · **Closed:** -
- **GitHub Issue:** -

## Summary
Opening a Markdown file with a badge (an image inside a link, as in this repo's `README.md`) logs React errors: "`<a>` cannot be a descendant of `<a>`". Found while testing T-218.

## Cause
`src/ui/Markdown.tsx` draws a web image as a named link, because the app's content policy blocks web pictures. Inside a Markdown link that makes two nested links, so which address a click opens is unclear.

## Decision
TBD.
