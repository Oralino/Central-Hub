# T-220: Color in chat replies

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-31 · **Closed:** -
- **GitHub Issue:** -

## Summary
A reply was almost one color: code blocks were plain, and a file you can click looked the same as any short code. The owner asked for color where it makes reading easier.

## Decision
Mockup approved by the owner on 2026-12-31: [chat-color-proposal-v2.html](../../../design/mockups/chat-color-proposal-v2.html).
- **Files** in a sentence take the link color and a file icon, with the line number in grey. The menu is unchanged.
- **Code blocks** are colored by language with the file viewer's parsers and syntax colors. Code with no language, an unknown one, or over 50,000 characters stays plain.
- **Diffs** tint added and removed lines and keep the + and - signs.
- **Short code** in a sentence is violet (`syntax-keyword`).
- **One set of colors:** Warm dark and Charcoal use Dark's link and syntax colors. Light keeps darker shades of the same hues, because Dark's reach only 1.8 to 2.8 contrast on white. Each theme keeps its own comment grey. A new `link` token keeps links blue in Warm dark, where `accent` is clay.
- **Code is never reformatted:** what is shown and copied is what the model wrote.
- **Rejected:** coloring words such as "failed" (wrong in "0 failed"), guessing a language, and a new highlighting package (the parsers were already here).
- **Find in chat** matched inside one text node only, and colored code is many. A code block and a file name are now searched as one text.
- **Phone:** it draws replies with the same components, so it gets the same colors.

## Changes
Branch `feat/T-220-chat-color`.
- `src/files/CodeText.tsx`, `codeLang.ts`, `highlight.ts` (new): the colored text of a code box.
- `src/files/MarkdownBlocks.tsx`, `src/files/PathChip.tsx`, `src/ui/Markdown.tsx`: use it, and the link color.
- `src/artifacts/codemirror.ts`: the color rules are shared; built-in names (`npm`, `git`, `print`) now get the function color in the file viewer too.
- `src/chats/findInChat.ts`: search across colored pieces.
- `brain/design/brand/tokens.json`, `tokens.css`, `src/styles.css`: `link`, and Dark's syntax colors in Warm dark.
- Tests: `tests/files/codeLang.test.ts`, `tests/chats/findAcross.test.ts`.

## Verification
Picture of the built result (menu open in Dark, then Charcoal, Warm dark, Light): [chat-color-built.png](../../../design/mockups/chat-color-built.png).
- **Checks:** typecheck, lint, format check, 290 tests and the production build pass. The parsers stay in lazy chunks.
- **Dev app, debug port, one scratch chat on Haiku (archived after):**
  - A streamed reply with TypeScript, diff, bash, Python, unlabelled and unknown code, a table, files and links. Colors followed the text, no console errors. After the review fixes, a new 1,900-character block streamed without losing its colors once.
  - Find matched text across colored pieces, in code, a diff and a file name with its line number.
  - File menu on a real and a missing file, Open, selecting a diff, and the code box's Copy (clipboard call replaced, text compared): exact text.
  - Dark, Charcoal, Warm dark and Light; a narrow chat next to an open file; reopening the saved chat.
  - All 19 languages the viewer knows give back the exact text. 45,600 characters take 41 ms.
- **Review (Gemini Hydrogen, review and QA searches):** 4 findings, all valid and fixed: a pending pass could color code over the limit, an older pass could replace a newer one, two equal streaming blocks could lose colors, and a letter that grows in lower case could break a search. The same reviewer confirmed the fixes and found nothing new. QA searches clean.
- **Not tested:** the phone, other tools' replies (same component), Settings' theme switch (the theme class was set directly).
