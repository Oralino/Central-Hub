# T-089: Chat upgrade: composer, reading, files, controls, approvals in the chat

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-13 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
The chat upgrade is sent in five parts, in this order, each its own pull request on this ticket: 1 settings and controls, 2 reading and approvals, 3 files, 4 composer, 5 charts. This is part 5 of 5 and holds parts 1 to 5. What each part is: 
1. Settings and controls: Appearance (Themes with the Background under a custom theme, and Text: size, fonts, colour, brightness, spacing, width), the model menu with Claude and Local tabs, the usage chip, the folder menu, and Copy and Run on code blocks.
2. Reading and approvals: find in chat, chat search, the Quote bar and the image viewer, and permission, plan and question requests as cards in the chat (Accept edits asks about what the CLI would ask).
3. Files: file cards, file name chips with a menu, a viewer for each file type, wrapping tables, and the back end that decides what may be opened.
4. Composer: attachments, slash commands including /clear, @ files, drafts and voice.
5. Charts: bar, line and pie charts from a chart block, in six colours.
Each section below is the record of one piece of work: what was decided, what changed, what was checked against the real tools, and screenshots in `shots/T-089/`. Mockups (approved) are in `brain/design/mockups/`.

## Composer: attachments, working slash commands, @ files, drafts and voice
Mockups: `brain/design/mockups/chat-features-proposal.html`, scenes 1 to 4.

### Summary
Four additions to the chat composer in `ChatView.tsx`, each its own section below: attachments, slash commands that really run, `@` file mentions, and per-chat drafts with a mic. The model button, dials and Send button belong to T-089 and are untouched.

### 1. Attachments
Paperclip, paste and drag-drop (the window's `dragDropEnabled` is off in `tauri.conf.json` so the page receives dropped files) put chips above the text box (`AttachChip`, with remove). Images are shrunk in the page to at most 1600 px on the long side (JPEG, or PNG when transparent; small images and GIFs are kept), then every file is saved by `save_chat_attachment` into `<chat folder>/.hub-attachments/` (a `.gitignore` of `*` is written there; files older than 30 days are pruned on the next save). The message names the saved paths, which Claude Code opens with its own file tools. Up to 8 files, 25 MB each. Plain Hub chats and chats without a folder have the paperclip disabled with the reason.

Screenshot: `shots/T-089/1-attachments.png`.

### 2. Slash commands
Typing `/` opens `Suggest` with two groups. Hub: `/compact`, `/handoff`, `/context` run the same actions as the context panel and leave a result card in the chat (`CommandCards`, session only). Your skills and commands: read-only `list_composer_commands` (`~/.claude/skills`, `~/.claude/commands`, `<folder>/.claude/...`; a project entry wins over a user one). A skill or project command is sent unchanged and a card notes "Sent to Claude Code as the skill /x". A command that is neither is not sent: card "No command called /x. Did you mean /y? Nothing was sent." Skills only exist for Claude Code chats. A path such as `/tmp/log.txt` is not treated as a command.

Screenshots: `shots/T-089/2-slash-menu.png`, `shots/T-089/2-command-cards.png`.

### 3. @ mentions
`@` opens a file picker for the chat folder (`list_chat_files`, read-only, skips `node_modules`, `.git`, `target`, `dist`, `build`, `.venv`, `.next` and the attachments folder, no symlinks, capped at 4000 files and 9 levels, newest first; cached 30 s). Fuzzy order: name prefix, name part, path part, letters in order. Picking inserts `@relative/path` (the path in backticks when it holds a space).

Screenshot: `shots/T-089/3-at-files.png`.

### 4. Drafts and voice
Each chat keeps its draft in `localStorage` (`hub.chatDrafts`, newest 60): saved 0.5 s after typing and at once when the chat changes, restored on open, cleared on send; the header shows "Draft saved". The mic uses the Web Speech API and is hidden when the webview has none; while listening the button is accent (live) and a "Listening" line shows the words so far; final phrases are typed into the draft; errors (blocked microphone, no network) show as a note.

Screenshots: `shots/T-089/4-draft-saved.png`, `shots/T-089/4-mic-listening.png`.

### Decision
- Attachments travel as files in the chat folder, referenced by path, not as image blocks. The Hub hands every provider a text prompt (`claude_cli.rs` writes it to stdin; the interactive form wraps it as one `user` message), so inline blocks would need a new path through all providers. Checked against the installed Claude Code: a PNG referenced by path in the Hub's own `-p` form is read correctly, and a base64 `image` block in `--input-format stream-json` also works. If inline blocks are wanted later, only the interactive Claude Code path would need it.
- Checked in the same way: a project `.claude/commands/x.md` runs when sent as `/x` in `-p` mode; an unknown `/nope` is NOT refused by the CLI (the model answers about it), which is why the Hub refuses it first; `@file` in the prompt is expanded in `-p` mode.
- The Hub's own commands are limited to ones with a real Hub action behind them (`/compact`, `/handoff`, `/context`).
- Rejected: a separate Tauri drag-drop listener (paths only, second code path); native `title` tooltips; a new menu inside `Menu` (it takes focus, which breaks typing).

### Changes
- Rust: `src-tauri/src/chats/composer.rs` (3 commands, 4 tests), `tauri.conf.json` (`dragDropEnabled: false`).
- UI kit: `src/ui/Suggest.tsx`, `src/ui/AttachChip.tsx`, icons `paperclip`, `mic`, `image`; docs in `COMPONENTS.md`.
- Composer: `src/components/composer/` (`useComposer`, `attachments`, `slash`, `mention`, `drafts`, `useVoice`, `cards`, `CommandCards`), `src/chats/composerApi.ts` (real commands plus browser mock).
- `ChatView.tsx`: one `useComposer` call, the pieces placed around the text box, `interceptSend`/`outgoing` in the send paths, `CommandCards` in the feed, draft note in the header.

### Verification
- `npm run typecheck`, `lint`, `format:check`, `build`; in `src-tauri`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
- Browser (`npm run dev`, dev mock): every flow in the screenshots, including a 6 MB image shrunk to 221 KB, `/compact` and `/handoff` cards, an unknown command, `@` picking, draft restore after switching chats and after a reload.
- Real Claude Code (Haiku, small prompts): image by path, project command by `/name`, unknown command, `@file`, image block in stream-json. 
- Not verified in the installed app: the speech recognition service in WebView2 (the mic was tested with a stub for the listening state), the Tauri drop of files from Explorer, saving through the real `save_chat_attachment` IPC call with a raw body, the skill listing against the owner's real `~/.claude`.


### /clear (added after use)
`/clear` is a Hub command: it asks first, then deletes the chat's saved messages for good (the same delete as the sidebar) and leaves an empty chat window open ("Chat cleared") in the same folder with the same model, so the whole context window is free and the next message starts a new conversation there. It will not run while a reply is running.

## Reading and finding
### Summary
Part of the chat upgrade: find in chat, question cards, chat search, quote and image viewer. Mockups: `brain/design/mockups/chat-features-proposal.html` scenes 5 to 8.

### Decision
- **Find in chat (Ctrl+F).** `FindBar` plus `src/chats/findInChat.ts`. Marks use the CSS Custom Highlight API, so React's markup is not touched; the count follows streaming text through a MutationObserver. Capped at 500 marks.
- **Question cards.** Checked against the real Claude CLI (2.1.341, haiku, `-p` stream-json) before building:
  - In Ask or Plan mode, where the Hub passes `--permission-prompt-tool mcp__hub_approval__approve`, the agent's `AskUserQuestion` reaches the approval tool as `tool_name: "AskUserQuestion"` with `input.questions[{question, header, multiSelect, options[{label, description}]}]`.
  - Replying `{"behavior":"allow","updatedInput":{...input, "answers":{"<question text>":"<label>"}}}` makes the CLI return the tool result "Your questions have been answered: ..." and the run continues. Tested with a stand-in MCP approval server and also with `--permission-prompt-tool stdio`.
  - With no permission prompt tool the CLI does not offer `AskUserQuestion` at all (ToolSearch finds nothing) and the agent asks in plain text. So every Claude Code chat now gets the approval server: in Ask and Plan it carries every permission request as before; in Accept edits and Full access it is armed for questions only (`Session::questions_only`: the broker refuses every other request at once, as a headless run with no prompt tool did). Checked with the real CLI in manual, plan, acceptEdits and bypassPermissions.
  - Fix found in the installed app: the hub narrows chats to the CLI default tool list with `--tools`, and that list has no `AskUserQuestion`, so even in Ask or Plan mode the agent never saw it. `add_approval_tool` now appends it to `--tools` when the approval tool is armed (checked with the real CLI: without it the agent says it has no such tool, with it the tool call comes through).
  - Built on the approval broker: new `RequestKind::Question`, `Answer::Question { answers }`; AllowOnce on a question is refused (it would give no answer); Skip denies with a message saying the owner skipped. Questions wait as long as plans.
- **Chat search (Ctrl+K).** `search_chats` command (`src-tauri/src/chats/search.rs`), read-only over the same history readers as transcripts. Every word must match, in any order, case-insensitive. Newest chats first, at most 30 hits, 250 chats read, files over 20 MB skipped, 2.5 s budget; `partial` is shown to the owner.
- **Quote and image viewer.** `ReadingLayer` listens on the messages; Quote sends `hub:insert-into-composer` (`src/chats/composerEvents.ts`). Replies show inline `data:image` pictures (png, jpeg, gif, webp). A picture from a web address is blocked by the app's content policy, so it shows as a named link that opens in the browser instead; a local path cannot load in the webview (Job C's file cards cover files).
- New `src/ui/` components: FindBar, Palette, QuestionCard, SelectionBar, ImageViewer (docs in COMPONENTS.md); new icon `chev-u`.

### Changes

### Verification
- Rust tests for the question answer path (answer in tool input, AllowOnce refused, Skip message) and the search matching and snippets.
- Real CLI probe of the question round trip (above).
- Browser dev mock screenshots in `brain/work/tickets/shots/T-089/`: `find.png`, `question.png`, `question-answered.png`, `search.png`, `quote-bar.png`, `quote-inserted.png`, `image-viewer.png`.
- Not tested: the card inside the packaged app against a live Hub run, and Ctrl+K over a real chat history (only unit tests and the mock).

- QA find (installed app, Plan mode): the plan approval card never appeared because the narrowed `--tools` list also lacked `ExitPlanMode` (the CLI offers it only with a permission prompt tool). `allow_question_tool` now adds `ExitPlanMode` as well as `AskUserQuestion` whenever the approval tool is armed (checked with the real CLI: without it the agent says the tool is not available, with it the call is made).

## Files and formatting (file cards, file viewer, tables, charts)
### Summary
Part of the chat upgrade. A reply from any model that names a file shows a card instead of a raw path; the card opens a viewer in the side panel for the file's type; tables in replies wrap, align and scroll inside their own frame; a fenced chart block draws a bar, line or pie chart. Mockup: `brain/design/mockups/chat-rendering-proposal.html` scenes 1 to 4 (shots in `mockups/shots-chat-rendering/`).

### Decision
- **Paths are found in the reply text, not in the model's output format**, so every provider works. `src/files/paths.ts` handles backticks, links, bare paths, Windows and POSIX, `file://`, `file.ts:12`, `:12:5`, `#L12`; URLs, versions and fenced code are not paths. A line that is only a path becomes a card in place; other paths in a sentence are listed as cards after the text (existing files, plus dashed cards for backticked or linked ones that are gone), at most 8.
- **The back end decides what may be opened** (`src-tauri/src/files/`): only files inside the chat's folder; `..`, symlinks out, `.git`, `.env*`, keys, credentials, `.ssh` refused with a plain reason. Files outside the folder get a dashed card, no viewer (the existing artifact commands are folder-bound too). Read-only: no write command was added.
- **Media streams through the asset protocol**: `file_serve` adds exactly one checked file to the asset scope at runtime; the page never receives base64 of a big file. The CSP got `frame-src http://asset.localhost asset:` for the PDF viewer.
- **New `file` artifact kind** (tab in the existing panel). Text and code keep opening in the existing code (editor) artifact unless the file is over 1.5 MB, which the editor refuses; those open in the file viewer, which reads the first 2 MB and says so.
- **One added Rust dependency: `zip`** (deflate only), already in `Cargo.lock` through the updater, so no new crate is built. It lists archives and reads docx, pptx and xlsx. **One added npm dependency: `yaml`** (no dependencies, loaded only when a YAML file opens) because there is no YAML parser in the app; TOML goes through the `toml` crate already in the app; JSON uses the browser.
- **Charts are hand-drawn SVG** (about 250 lines), no chart library. Marks are greys from tokens (colour only means state); a pie is listed beside the ring so no label can overlap.
- **Tests run with Node's built-in runner** (`npm test`, `tests/files/`, added to CI): there was no JS test runner and none was added. They cover the pure code (paths, tables, charts). Rust tests cover the commands.
- **Hub-started models get a file-path hint**: `FILES_NUDGE` is appended to every hub chat's Claude Code system prompt with the task nudge (`providers/claude_cli.rs`, `add_chat_tools`), also when the task tools are unavailable. It asks for relative paths in backticks, `path:line` for lines, no links. Antigravity (`agy`) chats are not started with a system prompt by the hub, so they get the cards but not the hint.
- Rejected: parsing structured tool results for files (only Claude Code has them); a chart library (size); table-to-chart toggle on ordinary tables (not built, see Verification).

### Changes
- Rust: `src-tauri/src/files/{mod,docs,tests}.rs`, `lib.rs` (8 commands), `Cargo.toml` (zip), `providers/claude_cli.rs` (path hint), `tauri.conf.json` (frame-src).
- Pure TS: `src/files/{paths,tables,charts,svgImage}.ts`, tests in `tests/files/`.
- UI kit: `src/ui/{FileCard,TableFrame,Chart}.tsx` (documented in COMPONENTS.md).
- Chat: `src/files/{ReplyFiles,MarkdownBlocks,folderContext,open}.tsx`, small edits in `ChatView.tsx` (Reply, message column wrapper) and `ui/Markdown.tsx` (table, tr, th, td, pre).
- Viewer: `src/artifacts/FileArtifact.tsx`, `src/files/viewers/{common,media,data}.tsx`, `store.ts`, `kinds.ts`, `ArtifactPanel.tsx`.
- Dev mock: `src/files/{devMock,devMockReplies}.ts`, 2 lines in `src/chats/devMock.ts`.

### Verification
Screenshots in `brain/work/tickets/shots/T-089/` (dev mock, port 5203).

#### 1. File cards
`a-file-cards.png`, `a-file-cards-2.png`: cards for ts, png, pdf, csv, xlsx, json, toml, yaml, html, wav, docx, zip, log, bin; dashed cards for a missing file and for `.env` (secret). Windows path and README link in the text list their cards after it.

#### 2. File viewer
`e-image`, `e-csv`, `e-json`, `e-markdown`, `f-html`, `f-pdf`, `f-audio`, `f-xlsx`, `f-docx`, `f-zip`, `f-binary`, `f-toml`, `f-yaml`. The browser mock serves sample data; see the report for which types were tried with real files by `cargo test` (zip, docx, pptx, xlsx built in the tests; text cut at a multi-byte character; binary flag).

#### 3. Tables
`c-tables.png`: long words, a Windows path, an empty cell, right-aligned counts, and a 12-column table scrolling inside its frame. Copy table and Download CSV buttons. `tests/files/tables.test.ts`: quoting, CRLF, BOM, empty cells, ragged rows, 60 columns, long words and paths, numeric column detection.

#### 4. Charts
`d-chart-bar.png`, `d-chart-line.png`, `d-chart-pie.png`, `d-chart-invalid.png`, `d-chart-copied.png` (what Copy image puts on the clipboard, read back in the browser). `tests/files/charts.test.ts`: parsing and every fallback, axis scales, label thinning, pie geometry.

#### Checks
See the report: typecheck, lint, format:check, build, `npm test`, cargo fmt, clippy, test.

#### Not built / not verified
- Table-to-chart on ordinary Markdown tables is not built (only fenced chart blocks).
- Not run in the packaged app: the viewers were exercised in the browser with a mock back end; the Rust commands were exercised by unit tests only. PDF display in WebView2, asset-protocol streaming of audio and video, Reveal in folder and Open need a try in the installed app.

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

## Permission requests as cards in the chat
### Summary
Mockup (approved): `brain/design/mockups/chat-approvals-proposal.html`.
1. A permission request (command, file edit, plan, other tool) of the chat in view is a card in the conversation, where the agent asked, instead of a pop-up window. Same choices as the dialog: Deny (focus starts there, Esc inside the card denies), Add note (a reason sent with Deny, or what to change when keeping planning), Allow for this chat (shows the exact rule it saves), Allow once; plans have Keep planning, Approve with asks, Approve and accept edits. N, Y, A, S still answer when no text box has focus.
2. Answered requests fold into one quiet line while the reply runs ("Allowed `npm test` · rule for this chat", "Denied `curl ...` · "note"").
3. Job workers' requests and requests of chats not in view keep the docked "Waiting for you" card and the review dialog.
4. Accept edits chats now ask the owner for what the CLI would ask about (an install, a network call) instead of refusing it. Edits and the CLI's own safe commands still pass without a prompt. Full access still never asks; its approval server carries questions only.

5. The usage dial is replaced by a text chip left of the model button, "5h 32% · wk 19%" (amber from 70, red from 90), with the same small window (a bar and a readable reset time for each limit). Mockup: `brain/design/mockups/chat-usage-indicator-proposal.html`, option D.

### Changes
New: `src/approvals/ApprovalCards.tsx`. Changed: `ApprovalDialog.tsx` (exports its body pieces), `ApprovalHost.tsx`, `store.ts` (`decisions`), `ChatView.tsx`, Rust `approvals/session.rs` (`arm_asking`), `chats/runs.rs` (Accept edits arms the full approval tool and keeps its chat rules).

### Verification
Frontend checks and `npm test`; `cargo fmt --check`, `clippy`, `cargo test` (557 passed). Card shots from the dev mock.


### Missing files get no card (after use)
A path in a reply whose file is not on disk (moved, deleted, or a name used in passing) stays plain text. Cards remain for files that exist, folders, and files the hub refuses to open (secrets, unreadable), so the owner sees why.

### Only the files people open get a card in prose (after use)
A file named in the middle of a sentence becomes a card only when it is a kind people open to look at (PDF, picture, spreadsheet or table, Office document, audio, video, HTML, archive, Markdown). A source or config file named in an explanation stays text. A path alone on a line, as in a list of what changed, is a card for any file that exists.

### File names in a sentence are chips with a menu (after use)
A file name in inline code stays the shaded code chip but is a button: its menu has Open (when the file exists), Show in folder and Copy path. Whether the file exists is asked only when the menu opens.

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
- Part 2: `shots/T-089/approval-command.png`, A command asks for permission
- Part 2: `shots/T-089/approval-file.png`, A file edit with its changes
- Part 2: `shots/T-089/approval-note-and-queue.png`, The note box, with a second request waiting
- Part 2: `shots/T-089/approval-plan.png`, A plan
- Part 3: `shots/T-089/chip-menu-existing.png`, A file name that exists
- Part 3: `shots/T-089/chip-menu-missing.png`, A file name that is not in the folder
- Part 4: `shots/T-089/chat-cleared.png`, The chat after /clear
- Part 4: `shots/T-089/clear-dialog.png`, /clear asks first
- Part 5: `shots/T-089/chart-bar.png`, Bar chart
- Part 5: `shots/T-089/chart-line.png`, Line chart
- Part 5: `shots/T-089/chart-pie.png`, Pie chart in the six colours

## Follow-ups (open when closed)
- Table-to-chart on ordinary Markdown tables (only fenced chart blocks work).
- Not yet tried in the installed app: speech recognition in WebView2, dropping files from Explorer, the real `save_chat_attachment` call, the skill list against the real `~/.claude`, permission and question cards against a live Hub run, Ctrl+K over a real history, PDF, audio and video viewers, Reveal in folder and Open, Ollama `num_ctx` and `keep_alive` against a live Ollama.
