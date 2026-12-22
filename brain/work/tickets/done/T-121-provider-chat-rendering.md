# T-121: Charts, question cards and images don't work in Codex, Antigravity and local-model chats

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-15 · **Closed:** 2026-12-22
- **GitHub Issue:** -

## Summary
Charts and question cards work in Claude Code chats only. In Codex, Antigravity and Local · API chats (tested: Strata) a chart comes out as code or as a separate HTML file, and a question either shows as a plain bullet list, is dropped, or the model says it has no way to ask. Inline images in a reply show as broken.

## Findings (dev app, 2026-12-15)
One prompt sent to each provider in a scratch folder holding `sales.csv` and `sample.png`: chart the CSV, read the image's text and mention the file, write `notes.md`, add a table and a code block, then ask a bar/line/pie question with a question tool.

| | Codex (GPT-6.3-Astra) | Antigravity (Gemini 4 Hydrogen) | Strata, Claude Code engine | Strata, plain engine |
|---|---|---|---|---|
| Chart | ❌ HTML file from its `visualize` skill, plus a raw `visualize{"path":…}` line (wrapped in U+E200/U+E202) | ❌ ` ```mermaid xychart-beta ` shown as code | ✅ ` ```chart ` drawn | ❌ no tools, nothing to chart |
| Question card | ❌ `request_user_input_async` shown as bullets; Codex then waits in `clock.sleep` calls | ❌ `ask_question` dropped ("Used ask_question", step CANCELED) | ❌ no `AskUserQuestion` tool, asked in text | ❌ asked in text |
| File cards | ✅ (`./x` links) | ✅ (`file:///` links) | ✅ (backticked paths) | - |
| Image viewer from a card | ✅ | ✅ | ✅ | - |
| Inline `![alt](./img.png)` | ❌ broken image, `src` resolves to `http://localhost:1420/sample.png` | - | - | - |
| Table, code block | ✅ | ✅ | ✅ | ✅ |
| Image text read | ✅ | ✅ | ❌ Strata's picture reader isn't downloaded (not a hub bug) | ❌ no tools |

Also found: `find_strata` looks only on PATH and under `H:\Strata`, so a default Strata Desktop install (`%LOCALAPPDATA%\Programs\Strata\control\bin\strata.cmd`) shows as "Strata isn't installed" until the owner locates it in Settings.

## Cause
- **Charts.** The ` ```chart ` format is taught only in `FILES_NUDGE` (`providers/claude_cli.rs`), which goes into Claude Code's `--append-system-prompt`. Codex, Antigravity and plain chats never see it, so each model uses its own format.
- **Codex questions.** Codex 0.177.4 asks with `request_user_input_async`: an `agentMessage` item with `delivery: "async"` and `questions: [{title, options}]`. The tool returns at once and the answer is expected as a new user message in the same turn. The hub shows only the item's text and offers nothing to answer with. A steer (`turn/steer`) with the answer works: tested, Codex picked up "Line" and finished the whole reply.
- **Antigravity questions.** `ask_question` arrives as a `session/update` `tool_call` with `args.questions: [{question, options, is_multi_select}]` and status `pending`, then the turn ends with `end_turn` (captured over ACP with a standalone probe). The answer is expected as the next prompt. The hub has no case for it.
- **Strata (Claude Code engine) questions.** First read as missing approvals; corrected while building: a Local · API chat on the Claude Code engine is a `Tool::ClaudeCode` chat with a backend and does get the approval server. At a context of 32k or less Strata's `connect` asks for `CLAUDE_CODE_SIMPLE=1`, and Claude Code's simple mode keeps only its basic tools, so `AskUserQuestion` is gone.
- **Plain chats.** No tools by design (ARCHITECTURE.md) and no system prompt (`system: None`).
- **Inline images.** The Markdown renderer leaves a relative image `src` as is, so the webview resolves it against the dev server or app origin.

## Decision
Every chat shows charts, questions, pictures and file cards the same way, whatever model answers:
1. **One shared instructions text** (`providers/chat_guide.rs`: file paths, the ` ```chart ` format, pictures, and how to ask) replaces Claude Code's `FILES_NUDGE` and goes to every agent: Claude Code `--append-system-prompt`, Codex `developerInstructions` on `thread/start` and `thread/resume`, Antigravity `_meta.antigravity.systemPrompt.append` on `session/new` and `session/resume` (confirmed by probe, agy 1.5.30), plain chats' system message. The handoff writer keeps no system message.
2. **One question format.** Codex's async question and Antigravity's `ask_question` become a ` ```question ` block (`question_block`), live and when a chat is reopened (Codex session files, Antigravity steps at protobuf path `[5,4,3]`). Plain chats and Claude Code in simple mode are told to write the same block. The UI draws every block with the existing `QuestionCard`. The answer is the owner's next message: a steer while the reply runs (queued when the tool can't steer), a normal send after. Once answered, the card becomes the same quiet "question, answer" line as Claude Code's. Skip sends "I'd rather not choose. Carry on with your best judgement." Only the newest reply's last question block can be answered. Claude Code chats keep `AskUserQuestion` through the approval server, unchanged.
3. **Codex is told to end its turn after asking**, so it doesn't wait in `sleep` calls.
4. **Fallbacks** for what models write anyway: Mermaid `xychart-beta` (bar, line) drawn as a chart; Codex's `visualize{"path":…}` embed line becomes that file's card; a bare question JSON line (seen from a local model that dropped the fence) becomes a card.
5. **Texts with a chart, question or picture join the answer** instead of folding away as progress notes (Codex wrote its chart before calling its question tool, which hid both in the fold).
6. **Local pictures** in a reply (`![alt](path)`) load through `file_serve`, only pictures inside the chat's folder; anything else shows a short line instead of a broken image.
7. **Strata detection** also looks in `%LOCALAPPDATA%\Programs\Strata\control\bin\strata.cmd` (Strata Desktop's default install).
Rejected: turning off Strata's simple mode (it is there to fit a small context); a separate card component per provider.

## Changes
Branch `fix/T-121-provider-chat-rendering`.
- Rust: `providers/chat_guide.rs` (new), `providers/claude_cli.rs`, `providers/codex_app_server.rs`, `providers/antigravity_acp.rs`, `providers/claude_backend.rs`, `providers/strata.rs`, `providers/mod.rs`, `chats/codex.rs`, `chats/agy_history.rs`, `chats/runs.rs`, `chats/tests.rs`.
- UI: `src/files/questions.ts`, `src/files/QuestionFence.tsx`, `src/files/directives.ts` (new), `src/files/charts.ts`, `src/files/MarkdownBlocks.tsx`, `src/ui/Markdown.tsx`, `src/chats/replyGroups.ts`, `src/components/ChatView.tsx`.
- Tests: `tests/files/questions.test.ts` (new), `tests/chats/replyGroups.test.ts`, Rust unit tests in the files above.

## Verification
**Findings** (before the change): dev app (`dev:debug`), Codex, Antigravity and Strata chats started with `inv("start_chat")` in scratch folders, transcripts read with `load_transcript`, screenshots through `cdp.mjs`. Antigravity's ACP messages captured with a standalone probe script.

**After the change**, dev app, real clicks through `cdp.mjs`:
- Codex (GPT-6.3-Astra): ` ```chart ` drawn, `notes.md` card, inline picture shown, question card; "Line" clicked and answered, Codex replied with a line chart, card became "Which chart type do you prefer? Line". Re-run after the review fixes: a new question card, "Docs" answered, Codex carried on.
- Antigravity (Gemini 4 Hydrogen, Full access): same chart, card, picture; "Other" with typed text "pie, with labels" sent, pie chart back, answered line shown.
- Strata (Qwen4-35B-A3B, 32k) on the Claude Code engine (simple mode): chart, picture, card from a bare question line; Skip sent, card shows "Skipped", the model carried on.
- Strata plain engine: chart and fenced question block from the system message alone; "Pie" answered, pie chart back.
- Claude Code (Haiku): still writes ` ```chart `.
- Reopened chats: an old Antigravity reply's Mermaid chart now drawn; an old Codex reply's `visualize` line is an HTML file card and its inline image loads; old Codex and Antigravity questions read back as question blocks (answered lines).
- Strata found with no saved path after `tool_clear_path` ("source": "detected").
- `qa-checker`: format, lint, typecheck, 81 JS tests, cargo fmt, clippy, 882 Rust tests pass; no secrets, debug leftovers or personal data. Its one flag (`.gitignore` has no `!.env.example`) existed before this change.
- `code-reviewer`: 8 findings, fixed: an async Codex message without questions lost its text; a half-filled `ask_question` could show early; two question blocks in one reply shared one answer (only the last answers now); a complete card stayed inert while the reply ran; bare question lines folded away; the answer callback changed every render. Not changed: "Local · API chats have no approval server" (not so, see Cause); a card stays busy if a queued answer is lost (it resolves when the message goes out). After the fixes: 83 JS tests, 883 Rust tests, clippy, fmt, lint, typecheck pass.

**Not tested:** Ollama, FreeLLMAPI, Anthropic API and OpenAI API (no model or key on this PC; their plain chats use the same system message path as Strata plain); Strata with a context over 32k (native `AskUserQuestion`); light theme; a narrow window. Seen but not changed: in Accept edits mode Antigravity denied its own shell command and ended the turn with no text (not caused by this change).

**Edge-case fixes (2026-12-19, PR #114):**
- Bare JSON lines without non-empty `"options"` are no longer fenced or treated as rich content (`directives.ts`, `questions.ts`, `replyGroups.ts`, `ChatView.tsx`).
- `lastQuestionSource` and `hasRichContent` match fenced `question` blocks indented inside lists or blockquotes (including nested `> -` prefixes and `~~~`), and `QuestionFence` compares parsed shapes with `isSameQuestionBlock`.
- `codex_app_server.rs` buffers `item/agentMessage/delta` for async `agentMessage` items in `pending_async` until `item/completed` (or `turn/completed`, or completion without `delivery: "async"`) so questions whose options arrive on completion aren't shown twice.
- `QuestionCard` passes positional answers alongside the keyed record, and `answerMessage` keeps distinct answers for duplicate question texts (with `header — question` when a header is present); `ChoiceRow` keys include the index.
- `localImagePath` (moved to `directives.ts`) strips `[?#].*$` before `decodeURIComponent`, so filenames containing `%23` (`#`) or `%3F` (`?`) are preserved.
- Checks: `format:check`, `lint`, `typecheck`, `npm test` (91/91), `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (894 passed, 0 failed; then 16/16 `providers::codex_app_server` tests re-run after review fix).
- Dev app (`npm run dev:debug` + `cdp.mjs`): created a temp folder with a 1×1 PNG named `chart#1.png`, called `inv("file_serve", { root, path: "chart#1.png" })` and fetched `convertFileSrc(served)` (HTTP 200, 70 bytes, `image/png`); app UI loaded cleanly; temp folder deleted and app stopped with `npm run dev:debug:stop`.
- `qa-checker`: passed (only flag: pre-existing missing `!.env.example` in `.gitignore`). `code-reviewer`: 2 should-fix (`hasRichContent` reversed key order; blockquote+list fence prefixes) and 2 consider (`pending_async` flush when `item/completed` omits `delivery: "async"`; broadened `directives.ts` header comment), all fixed and re-verified.
- Not tested in this pass: live Codex/Antigravity/Strata chats, light theme, narrow window, merging `main` into PR #114 (1 conflict in `claude_cli.rs`).
