# T-009: Sidebar import of project folders and chats from Claude Code and Antigravity

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-10 · **Closed:** -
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

## Changes
Branch `feat/T-009-sidebar-chats`.

## Verification
