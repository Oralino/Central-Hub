# T-089: Chat upgrade: composer, reading, files, controls, approvals in the chat

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-13 · **Closed:** -
- **GitHub Issue:** -

## Summary
The chat upgrade is sent in five parts, in this order, each its own pull request on this ticket: 1 settings and controls, 2 reading and approvals, 3 files, 4 composer, 5 charts. This is part 2 of 5 and holds parts 1 to 2. What each part is: 
1. Settings and controls: Appearance (Themes with the Background under a custom theme, and Text: size, fonts, colour, brightness, spacing, width), the model menu with Claude and Local tabs, the usage chip, the folder menu, and Copy and Run on code blocks.
2. Reading and approvals: find in chat, chat search, the Quote bar and the image viewer, and permission, plan and question requests as cards in the chat (Accept edits asks about what the CLI would ask).
Each section below is the record of one piece of work: what was decided, what changed, what was checked against the real tools, and screenshots in `shots/T-089/`. Mockups (approved) are in `brain/design/mockups/`.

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
