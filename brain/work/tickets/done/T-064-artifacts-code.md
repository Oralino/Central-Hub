# T-064: Artifacts panel and code artifacts (phase 1)

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
The hub had no way to look at what agents produce: job tasks have a diff in the core (`workspace::diff_task`) but the UI never showed it, and a chat's edits were only tool names. Goal: a right-hand artifacts panel where the owner opens, reviews and acts on what agents make, from chats and from jobs. The owner chose 17 artifact kinds plus a shared base; mockups of all 17 were approved on 2026-12-12. This ticket is phase 1: the base panel and the five code artifacts.

## Decision
- **Base panel:** tabs, full screen, per-artifact versions (one per agent change, 20 kept), Copy, Download, Open in the Windows app. In chat it replaces the context panel while artifacts are open; in Jobs it opens as a drawer over the job detail, so the task board keeps its width.
- **RAM (200 MB idle budget):** the panel and each artifact kind are lazy chunks; CodeMirror and its languages load only with the code artifact. Nothing mounts until an artifact is opened, and closing a tab frees it (owner, 2026-12-12).
- **Code:** CodeMirror 6 (MIT) rather than Monaco (several MB, heavy in WebView2). Gutter marks for lines changed since HEAD, Ctrl+S save with a conflict check, a callout when the agent changes a file being edited.
- **Changes (diff):** Accept marks a hunk reviewed and commits nothing; Reject reverses the hunk in the working tree after saving its patch, with Undo from the toast. Line comments are collected and sent to the chat as one message (copied to the clipboard where there is no chat). Rejected: committing on Accept, which would write history on the owner's branch without an explicit action.
- **Files:** git-tracked plus untracked files (ignored ones left out), status letters, "Changed" filter, and a preview.
- **Terminal:** one command per run in its own Job Object (killed with its tree on Stop or when the tab closes); commands the agent ran are listed so the owner can run them again. Not a full PTY: interactive programs are out of scope.
- **History (git):** a lane graph of all branches, job branches included, commit details and the commit's diff (first parent for merges).
- New kit components TabStrip and ListRow, six `syntax-*` tokens (4.5:1 on every surface in all four themes), ten icons.
- Later phases, each its own ticket: web (browser preview, live sandbox), documents and data (document, spreadsheet, PDF, Mermaid, slides, JSON/YAML, SQLite), design (design system, canvas, images/SVG).

## Changes
Branch `feat/T-064-artifacts-code`.
- Core: `src-tauri/src/artifacts/` (`mod.rs`, `terminal.rs`, `tests.rs`), registered in `lib.rs`.
- UI: `src/artifacts/` (panel, store, the five artifacts, chat and job hooks), `src/ui/TabStrip.tsx`, `src/ui/ListRow.tsx`; wired into `App.tsx`, `ChatView.tsx`, `jobs/TaskBoard.tsx`, `jobs/JobsView.tsx`, `jobs/useJobFeed.ts`.
- Design: syntax tokens (`tokens.json`, `tokens.css`, `styles.css`), icons, DESIGN.md (Syntax, Artifacts panel), COMPONENTS.md (TabStrip, ListRow), ARCHITECTURE.md (Artifacts).

## Verification
- `cargo test --lib artifacts`: 27 tests (paths and symlink escapes, refs, tree and status parsing, read/write conflicts, binary and large files, diffs for untracked files, branches, non-git folders and repos without commits, revert and undo, git log and merge commits, terminal). Two terminal tests are Windows-only (stderr merge and exit code, Stop kills the command).
- Typecheck, lint, format check, frontend build (lazy chunks checked).
- UI checked in the browser dev build with the sample repo: chat edit card, diff review (accept, reject with undo, comments), split view, file tree, code editor, history, terminal, full screen, Jobs drawer.
- Not yet run on Windows with a real agent.
