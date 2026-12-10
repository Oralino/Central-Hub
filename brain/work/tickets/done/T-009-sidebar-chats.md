# T-009: Sidebar import of project folders and chats from Claude Code and Antigravity

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-10 · **Closed:** 2026-12-10
- **GitHub Issue:** -

## Summary
The sidebar's Projects and Chats sections were static. Show the real project folders and chats found in Claude Code and Antigravity history on this PC, merged by folder, in the layout the owner approved on 2026-12-09:
- folders, newest activity first, with "Show N more folders";
- one row per tool with chats there (provider dot and count), plus a muted "Hub chats" row once the hub has its own chats;
- that tool's chats, 3 newest first, then "Show more".

Open and closed state is remembered. Opening a chat shows its history (read-only in this ticket; continuing it is T-010). Codex shows as not installed.

## Decision
- **Read-only scanner in Rust** (`src-tauri/src/chats/`). It never loads full transcripts for the sidebar. On this PC the Claude Code history is 477 files and ~880 MB (largest 36 MB). Per file it reads:
  - the head until the first `cwd` and first real prompt (capped at 1 MB);
  - the last 64 KB for the newest `custom-title`/`ai-title`. Claude Code re-appends titles as a chat goes on; all 458 titled files had one in the last 64 KB.

  Results are cached by (length, mtime). Rejected: a full read per file (slow) and the encoded folder name as the folder (lossy).
- **Title order:** custom title, then AI title, then the first prompt cut to 60 characters, then "Untitled chat".
- **Antigravity:** both `conversation_summaries.db` files, opened read-only with `rusqlite` (bundled). Subagent conversations (`nesting_depth > 0`, 41 of 52) are left out, and the two files are deduplicated by id. Transcripts are protobuf blobs, so they are not decoded: an Antigravity chat shows its title only, with a note.
- **Grouping:** folders are merged case-insensitively. Claude Code worktrees (`<repo>\.claude\worktrees\<name>`) group under their repo (5 such folders on this PC); each chat keeps its own folder for resuming.
- A transcript is loaded only when its chat is opened: user prompts, assistant text and tool step names, newest 300 kept.

- **RAM:** the real sidebar brings idle RAM to 85–87 MB, where `main` was 80 MB. The owner raised the target to 90 MB (2026-12-10) rather than trim further; the numbers are in ARCHITECTURE.md "Known limits".

## Changes
Branch `feat/T-009-sidebar-chats`. PR: (opened after the owner's go-ahead).
- Core: `src-tauri/src/chats/` (`claude.rs`, `antigravity.rs`, `model.rs`, `mod.rs`, `tests.rs`) is new. `extensions/roots.rs` gains the history paths. `lib.rs` registers `list_chats` and `load_transcript`. `rusqlite` (bundled) was added.
- UI: `src/chats/` (`ProjectsTree.tsx`, `api.ts`, `client.ts`, `devMock.ts`) is new. `Sidebar.tsx`, `ChatView.tsx` (read-only transcript) and `App.tsx` changed.
- Docs: ARCHITECTURE.md, WALKTHROUGH.md, DESIGN.md (sidebar), REQUIREMENTS.md and CLAUDE.md (90 MB target).
- Commits: 4b6a1b3 feat: add read-only scanner for Claude Code and Antigravity chats; d8c79b3 feat: show imported project folders and chats in the sidebar; 02934c8 docs: document the chat import and open T-009; plus the RAM-target and close-out commits.

## Verification
- `cargo test`: 23 chat tests (64 in all) passed. They use fixture homes covering:
  - title order and the tail window (including a title starting exactly at the window edge);
  - prompt fallback that skips meta lines, wrappers, tool results and sidechains, while keeping a real prompt starting with `<`;
  - huge early lines, the 1 MB head cap and the 256 KB line cap;
  - the scan cache, duplicate session ids, and transcript joining and truncation;
  - Antigravity dedupe, nesting filter, integer-typed columns, a bad database, URI decoding (lossy, UNC), and time parsing;
  - grouping with worktree folding, and Codex shown as not installed.
- The ignored `real_home_timing` test on the owner's history (counts only): 53 folders, 477 Claude Code and 13 Antigravity chats; cold scan 0.73 s (release), cached rescan 6 ms.
- Clippy (`-D warnings`), fmt, `npm run build`: clean.
- `code-reviewer`: no blocking findings. Its 10 findings were fixed: rows of any SQLite type, a busy timeout, dedupe by id, known wrappers only, tool results skipped before parsing, the tail boundary, lossy URI decoding, safe `localStorage`, ordered refreshes, and labels. FreeLLMAPI review: 1 of 4 findings was real (a `shorten` guard); the other 3 were false.
- Packaged app (release build, driven over CDP): the real folders, tool rows, "Show 10 more folders" and loose chats render. Dev mock in the browser: opening a chat shows its transcript.
- RAM (`scripts/measure-ram.ps1`, 3 runs): 85.5–87.3 MB, against 79.7–80.2 MB for `main`. Target raised to 90 MB.
