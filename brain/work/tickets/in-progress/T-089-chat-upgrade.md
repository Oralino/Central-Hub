# T-089: Chat upgrade: composer, reading, files, controls, approvals in the chat

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-13 · **Closed:** -
- **GitHub Issue:** -

## Summary
The chat upgrade is sent in five parts, in this order, each its own pull request on this ticket: 1 settings and controls, 2 reading and approvals, 3 files, 4 composer, 5 charts. This is part 1 of 5 and holds part 1. What each part is: 
1. Settings and controls: Appearance (Themes with the Background under a custom theme, and Text: size, fonts, colour, brightness, spacing, width), the model menu with Claude and Local tabs, the usage chip, the folder menu, and Copy and Run on code blocks.
Each section below is the record of one piece of work: what was decided, what changed, what was checked against the real tools, and screenshots in `shots/T-089/`. Mockups (approved) are in `brain/design/mockups/`.

## Controls and settings (model menu, usage chip, text settings)
### Summary
Part of the chat upgrade. Three items, each with its own screenshots in `brain/work/tickets/shots/T-089/`:
1. Model menu: the model button moves to the right of the message box next to Send; Claude and Local tabs.
2. Usage next to the model button: first built as a small dial, replaced after use by a text chip ("5h 32% · wk 19%").
3. Appearance sub menus Themes and Text in Settings (the Background settings sit under a custom theme).

Mockups (approved): `brain/design/mockups/chat-features-proposal.html` scenes 9, 9b, 10 and `chat-rendering-proposal.html` scene 6.

### Decision
- Fast mode and Opus Plan are real Claude Code options: `--model opusplan` (a CLI alias) and the `fastMode` setting passed in the run's `--settings` JSON. Opus Plan uses Opus only while the permission mode is Plan.
- Effort already reaches the CLI as `--effort`.
- Ollama: `num_ctx` and `keep_alive` go into the body of the hub's own `/api/chat` (text only chats). For Claude Code through Ollama the context window cannot be set per request (Ollama's Anthropic endpoint takes no options), so the Context window row is hidden there; "Free memory when idle" is applied after a reply with `/api/generate` and `keep_alive`, only when no hub run uses the model.
- "More models" lists the Antigravity models the CLI reports; no older Claude ids are invented.
- Text settings are one `text` object in `settings.json` (old files load with defaults) applied as CSS variables on `<html>`.

### Changes

#### 1. Model menu
Shots: `shots/T-089/model-claude.png`, `model-claude-more.png`, `model-local-flyout.png`, `model-local-picked.png`, `model-open-chat-switch.png`.
#### 2. Usage chip
Shots: `usage-dial-window.png`, `usage-dial-warn-danger.png`, `usage-dial-closeup-warn-danger.png`.
#### 3. Appearance Text
Shots: `settings-themes.png`, `settings-background.png`, `settings-text.png`, `settings-text-font-menu.png`, `settings-text-changed.png`, `text-applied-chat.png`.

### What reaches the tools
- Claude Code, verified with the installed CLI (2.1.341): `--model opusplan` is accepted; with permission mode Plan the reply came from `claude-opus-5-5`, with the base model `claude-sonnet-5-5`. `--settings {"fastMode":true}` is accepted and reported as `fast_mode_state: off`, `fast_mode_disabled_reason: extra_usage_disabled` on this account, so Fast mode only works where extra usage is on. Effort was already `--effort`.
- Ollama text-only chats: `options.num_ctx` and `keep_alive` are in the `/api/chat` body (unit tested, not run against a live Ollama: none installed here had models).
- Ollama through Claude Code: no per-request context window exists (Ollama's Anthropic endpoint takes no options), so Context window is hidden there. `keep_alive` is set after each reply with `/api/generate`, only when no hub run, job or handoff writer uses the model.

### Verification
`npm run typecheck`, `lint`, `format:check`, `build`; in `src-tauri`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (504 passed). UI shots are from the dev mock (`npm run dev`, port 5204).


### Text colour and brightness (T-089, added after use)
Appearance > Text gets Text colour (Default, Warm, Cool, Green, Rose tints mixed into the theme's own text colour so they work in light and dark themes, plus any colour from a colour box) and Text brightness (60 to 120 percent: dimmer fades toward the background, stronger moves toward the theme's strongest colour). Stored as `chatColor` and `chatBrightness` in the `text` settings (validated one by one, bad values keep the default). Applied as `--hub-chat-fg` and a `data-chat-fg` attribute on `<html>`; inside `.hub-chat-text` the text tokens derive from it.

## Chat box folder button, bigger buttons, code blocks with Copy and Run
### Summary
Mockup (approved): `brain/design/mockups/chat-box-proposal.html`.
1. The small "Runs in <path>" text in the message box is replaced by a folder button showing the folder name. Hover shows the full path in a tooltip that wraps inside its box. Press opens a menu: Show in Explorer, Open repository on GitHub (only when `origin` is on github.com), Copy path, Open in terminal pane.
2. The context meter button is removed from the message box (the side panel keeps the context card).
3. The buttons in the box are the medium size (32 px, 14 px icons) instead of small.
4. Code blocks in replies get a header with the language, Copy, and (shell blocks inside a chat folder) Run. Run opens a small popover next to the button asking "Run in the terminal?" with Cancel and Run; nothing is dimmed. Confirming opens the folder's terminal tab, waits for its shell, pastes the code and presses Enter.

### Decision
- Run shows for blocks tagged powershell, pwsh, ps1, bash, sh, zsh, shell, cmd, bat, console, or untagged. Other languages get Copy only.
- The popover does not repeat the code or the path (both are already visible).
- "Change folder" and "Add folder" from the Claude desktop menu are not in this build: a chat's folder is fixed to its transcript, and the new-chat folder picker already chooses folders.
- The GitHub address is built only as `https://github.com/<owner>/<repo>` from the remote, whatever the remote says (`artifacts/repo.rs`, tested).

### Changes
New: `src/components/ChatFolderMenu.tsx`, `src-tauri/src/artifacts/repo.rs`. Changed: `ChatView.tsx`, `NewChatControls.tsx`, `ModelControl.tsx`, `UsageDialButton.tsx`, `composer/useComposer.tsx`, `ui/Menu.tsx` (`MenuButton` takes `size` and `tooltip`), `files/MarkdownBlocks.tsx` (`CodeBox`, `RunConfirm`), `terminal/sessions.ts` (`runInTerminal`), `artifacts/api.ts` and `devMock.ts`, `lib.rs`.

Shots: `shots/T-089/folder-hover.png`, `folder-menu.png`, `code-run.png`.

### Verification
`npm run typecheck`, `lint`, `format:check`, `build`, `npm test`; in `src-tauri`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`. UI shots are from the dev mock.

### Background under the custom theme (after use)
Appearance has two pages, Themes and Text. A custom theme's picture, GIF or video settings sit under its name and colours when the theme is edited, instead of a page of their own.

## Screenshots taken for the review
Dark theme, from the browser preview with sample data.
- Part 1: `shots/T-089/code-run.png`, Run on a code block asks first
- Part 1: `shots/T-089/folder-hover.png`, The folder path on hover
- Part 1: `shots/T-089/folder-menu.png`, The folder menu
- Part 1: `shots/T-089/message-box.png`, The message box
- Part 1: `shots/T-089/text-colour-brightness.png`, Appearance > Text with colour and brightness
- Part 1: `shots/T-089/theme-edit-background.png`, A custom theme with its Background
- Part 1: `shots/T-089/usage-chip-window.png`, The usage chip and its window
