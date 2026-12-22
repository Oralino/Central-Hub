# T-135: Spend less on subagents

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-21 · **Closed:** 2026-12-21
- **GitHub Issue:** -

## Summary
Follow-ups to [T-134](T-134-lean-subagents.md) from research into how others run subagents (sources October to December 2026). The main finding: starting fewer subagents saves more than making each one smaller.

## Cause
Two bugs found on the way:
- **Codex subagents could start their own agents.** `features.multi_agent = false` does nothing in Codex 0.179; `agents.enabled = false` does (probe), and saves about 1.4k tokens a start.
- **Ollama tokens counted about three times.** Ollama's `message_start` holds an estimate; the real count, cached input apart, comes in `message_delta`.

## Decision
- **Owner, 2026-12-21:** do all six recommendations; they must work for anyone, not one setup; show the whole chat's cost in the Context card ([mockup](../../../design/mockups/whole-chat-cost-proposal.html)).
- **When not to delegate:** a few sentences in the hub agents server's instructions and in `hub_start_subagent`. What the user or their rules ask for comes first.
- **`effort`** (low, medium, high). Default: high for a reviewer (Cloudflare lost real findings at medium), low for qa, the tool's own for writers. The nearest level the model offers is used.
- **Follow-ups:** `continue_from` with a finished reviewer or qa resumes its own session on the same model, one follow-up per answer. Not for writers: their changes are merged and their worktree doesn't follow the chat after that. If its context fills up, it restarts with the earlier question and answer.
- **Diffs:** `.env` and key files are never sent (the diff may go to another company's model); lock and generated files only when `paths` names them. Both are listed by name.
- **Gemini line numbers:** Antigravity's file reader shows none since 1.6.1, so the hub numbers the diff for it. It is also told it can't run commands: one refused search ended a review without an answer.
- **Cost:** `chats.json` keeps which chat started which subagent. The chat's own figures are the "This chat" row's, so the two agree. Each answer tells the parent its tokens and steps.
- **Rejected:** dropping rules for subagents (against [T-133](T-133-shared-rules.md)); several reviewers by default (no better in studies).

## Changes
`src-tauri/src/subagents/` (`mod.rs`, `diff.rs`, `catalog.rs`, `server.rs`), `rules/deliver.rs`, `providers/claude_cli.rs`, `chats/stats.rs`, `usage/`; `src/components/ChatContextCard.tsx`, `ChatView.tsx`. Evidence: `T-135-whole-chat.png`. Branch `feat/T-133-shared-rules`; commits: `git log --grep=T-135`.

## Verification
- Dev app, scratch repositories, a planted bug, changed `.env` and lock files. Reviews on Codex, Gemini, Claude and Ollama subagents each got the diff without the two files, and named them; Codex, Gemini and Claude gave the right line (`src/stats.py:63`), llama3.1 8B a wrong one.
- Follow-ups, new input tokens against the first review: Claude 665 (10.7k), Codex 254 (6.3k), Gemini 3.1k (4.8k), Ollama 2.2k (9.4k). Cached input now counts apart for Ollama.
- A Codex subagent listed its tools: none starts agents. A follow-up on another model and a diff of only `.env` gave clear errors.
- Context card: "This chat" equals the row below it (56.0k), plus 1 subagent (6.0k).
- QA (`qa-checker`): all passed but two clippy errors in new tests, fixed. Review (`code-reviewer`): 9 findings, 8 fixed: a renamed `.env` was sent under its new name; `diff.relative` got past the filter; `prod.env` and `.envrc` weren't known; hundreds of generated files broke the git command; a follow-up lost its diff on a restart; one that never started blocked the next; two runs could write one session; the last chat's cost showed for a moment in the next. Retested in the app: the renamed file and continuing a cancelled follow-up; the rest by unit test or reading only.
- After the fixes: `cargo test` 1047, `npm test` 117, clippy, fmt, typecheck, lint, format, build pass.
- **Not tested in the app:** Strata, writers with an `effort`, a full context during a follow-up, switching chats while the cost loads, light theme, a narrow window.
- **Known limits:** a local model's reply stopped midway isn't counted (its server gives real counts only at the end); Claude Code's own subagents aren't in the whole-chat figure.

### Combined with PR #127's fixes (2026-12-22)
Merged [T-130](T-130-cross-model-subagents.md)'s "Fixes after the second PC test" into this branch. Where they met:
- Default wait: 240 s, theirs, instead of T-134's 300 s (inside the 5-minute prompt cache).
- Their Haiku fix also covers follow-ups. The Claude figures above ran before it and may be Sonnet's.
- Their Ollama check needed 32k of context, sized for Claude Code's full prompt. Now 24k, or the task, diff, rules and a follow-up's earlier session plus 16k when that is more.
- A streamed wait ended in a connection reset on Windows (their test failed each time beside the others): the server now closes it cleanly.
- Dev app: a Haiku review took 13.4k new input tokens with a 7.4k-token global rules file and stayed on `claude-haiku-5-5`, its follow-up too (2.4k). A Codex subagent cancelled midway read "stopped" and kept its 9.7k tokens. Ollama at 8k context failed with the reason and the size needed.
- QA passed (two full runs). Review: 4 findings, all fixed: an Ollama follow-up ignored what its session already held; the context error could read as a quota error when its numbers held "429"; the limit had too little room for a reviewer that opens files; ARCHITECTURE.md gave the old limit. Retested: an Ollama review and follow-up at 32k. After the fixes: `cargo test` 1059, clippy and fmt pass; `npm test` 118 and the frontend checks passed before them (Rust-only fixes).
- **Tested after the push** (owner asked), dev app, scratch repository:
  - Merging: two writers (Codex at low effort, Haiku) merged automatically; with auto-merge off nothing merged until "Merge into chat" was clicked. The fresh-check notice went away while the changes were stashed and came back with them.
  - Budget: at 10k a Codex writer was stopped, its edit and handoff kept, and the next start refused with the reason.
  - Antigravity (Gemini Hydrogen) as the main agent: model list, review, follow-up and a merged writer.
  - No agent process was left.
- **Bug found there, fixed:** three of three Codex writers had a PowerShell that started in `C:\`, and two gave up without an edit. Codex's elevated Windows sandbox runs as another Windows user, who can't see into `AppData`, where worktrees are. Codex is now told how to work there (`with_folder_note`: full paths, `git -C`, `cmd`), in subagents, chats and build-job workers. After it the next writers worked. Review: the first wording wrongly said git was fine, and build jobs were missing; both fixed.
- Retested: a low-effort Codex writer and a Codex chat in a worktree folder each edited a file, ran `git status` and a Python line there.
- **Not tested in the app:** the note in a build job, light theme, a narrow window.
