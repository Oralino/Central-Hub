# T-220: Color in chat replies

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-31 · **Closed:** 2027-01-01
- **GitHub Issue:** -

## Summary
A reply was almost one color: code blocks were plain, and a file you can click looked the same as any short code. The owner asked for color where it makes reading easier.

## Decision
Layout approved by the owner on 2026-12-31: [chat-color-proposal-v2.html](../../../design/mockups/chat-color-proposal-v2.html). Colors changed to GitHub's by the owner on 2027-01-01, after seeing both side by side: [chat-color-github-compare.html](../../../design/mockups/chat-color-github-compare.html), right side.
- **Files** in a sentence take the link color and a file icon, with the line number in grey. The menu is unchanged.
- **Code blocks** are colored by language with the file viewer's parsers and syntax colors. Code with no language, an unknown one, or over 50,000 characters stays plain.
- **Diffs** tint added and removed lines and keep the + and - signs.
- **Short code** in a sentence is light blue (`syntax-number`) on a grey fill.
- **One set of colors:** GitHub dark's link and code colors in Dark, Warm dark and Charcoal, GitHub light's in Light, in chat and in the file viewer. A new `link` token keeps links blue in Warm dark, where `accent` is clay. The first version used Central's own violet, green and amber; the lead noted that GitHub's red keywords share their hue with removed lines and errors, and the owner chose GitHub's look.
- **Code is never reformatted:** what is shown and copied is what the model wrote.
- **Rejected:** coloring words such as "failed" (wrong in "0 failed"), guessing a language, and a new highlighting package (the parsers were already here).
- **Find in chat** matched inside one text node only, and colored code is many. A code block and a file name are now searched as one text.
- **Phone:** it draws replies with the same components, so it gets the same colors.

## Changes
Branch `feat/T-220-chat-color`, PR [#190](https://github.com/Oralino/Central-Hub/pull/190), merged as `608be1e`.
- `64b5ca6` feat: color code, diffs and file names in chat replies (T-220)
- `ee30844` feat: use GitHub's colors for links and code (T-220)

- `src/files/CodeText.tsx`, `codeLang.ts`, `highlight.ts` (new): the colored text of a code box.
- `src/files/MarkdownBlocks.tsx`, `src/files/PathChip.tsx`, `src/ui/Markdown.tsx`: use it, and the link color.
- `src/artifacts/codemirror.ts`: the color rules are shared; built-in names (`npm`, `git`, `print`) now get the function color in the file viewer too.
- `src/artifacts/DataArtifact.tsx`, `SqliteArtifact.tsx`, `src/files/viewers/data.tsx`: `true`, `false` and `null` use the constant color, because the keyword color is now red and read as an error.
- `src/chats/findInChat.ts`: search across colored pieces.
- `brain/design/brand/tokens.json`, `tokens.css`, `src/styles.css`: `link`, and GitHub's syntax colors in every theme.
- Tests: `tests/files/codeLang.test.ts`, `tests/chats/findAcross.test.ts`.

## Verification
Picture of the built result in all four themes: [chat-color-built-github.png](../../../design/mockups/chat-color-built-github.png).
- **Checks:** typecheck, lint, format check, 290 tests and the production build pass. The parsers stay in lazy chunks.
- **Dev app, debug port, one scratch chat on Haiku (archived after):**
  - A streamed reply with TypeScript, diff, bash, Python, unlabelled and unknown code, a table, files and links. Colors followed the text, no console errors. After the review fixes, a new 1,900-character block streamed without losing its colors once.
  - Find matched text across colored pieces, in code, a diff and a file name with its line number.
  - File menu on a real and a missing file, Open, selecting a diff, and the code box's Copy (clipboard call replaced, text compared): exact text.
  - Dark, Charcoal, Warm dark and Light; a narrow chat next to an open file; reopening the saved chat.
  - All 19 languages the viewer knows give back the exact text. 45,600 characters take 41 ms.
- **Review (Gemini Hydrogen, review and QA searches):** 4 findings, all valid and fixed: a pending pass could color code over the limit, an older pass could replace a newer one, two equal streaming blocks could lose colors, and a letter that grows in lower case could break a search. The same reviewer confirmed the fixes and found nothing new. QA searches clean.
- **After the change to GitHub's colors:** all checks again; the real component drawn in the dev app in all four themes, every color read back and equal to the token values. They are GitHub's published colors, with two notes: function names in Light use the purple of GitHub's code editor (`#8250df`), not the one of its code pages (`#6639ba`), and the owner kept it; orange type names and light blue short code follow VS Code's default theme, not github.com; an existing chat looked at in Dark; `true` in the JSON viewer and `false` in a database cell are light blue (the older JSON artifact has the same one-word change and was not opened). The same reviewer found nothing in the color change; the `true`/`false` edit came after that and was checked by the lead only. Code colors have at least 4.5:1 contrast on the background, code boxes and cards of every theme. A link has 4.9 or more on the chat background and about 4.3 on a card in Charcoal and Warm dark, and short code inside a link 3.7 in Warm dark.
- **Not tested:** the phone, other tools' replies (same component), Settings' theme switch (the theme class was set directly).
