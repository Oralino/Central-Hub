# T-096: Branch picker and a two-row chat box

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-13 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
The owner wants to choose which git branch a chat works in. A branch button sits in the chat box right next to the folder button. With it, the chat box's single row was too full (labels turned into "Acc…" and "inv…"), so the owner chose layout A: two rows that shorten their text first, then turn labels into icons. Both parts are one ticket and ship together.

## Decision: branch picker
- Mockups approved by the owner on 2026-12-13: [branch-picker-proposal.html](../../../design/mockups/branch-picker-proposal.html) (static states) and [branch-picker-interactive.html](../../../design/mockups/branch-picker-interactive.html) (behaviour).
- The button shows only when the chat's folder is a git repository, and only for chats that really run in the folder (not a Hub chat, which is just filed under it). Menu: search, local branches (current one checked, ahead-of-main or merged note, "uncommitted changes" on the current one), then "Create new branch…" (a small dialog; the Menu component closes on any selection, so an inline field was not used).
- A branch that is checked out in another worktree (a job's `hub/job-N`) is shown locked and cannot be picked: git refuses it, and a chat must not fight a job over the same files.
- Switching with uncommitted changes opens a dialog that lists the files; "Stash and switch" stashes (including untracked files) with a named stash, then switches. Nothing is discarded.
- Git commands are non-forcing: `git switch <branch>` and `git switch -c <name>`, never `--force`, `--discard-changes`, branch deletion or reset. Branch names are checked (`git check-ref-format`, no leading `-`) and must exist for a switch.
- The picker is disabled while a reply is running in the chat (switching files under a running agent is unsafe).
- The folder comes from the page, like `repoUrl` already does; the Rust side requires it to be an existing directory that is a git work tree.
- Safety rules from the Opus review (2026-12-13): a switch or create is refused while a merge, cherry-pick, revert, rebase or bisect is unfinished (`git stash` would end it for good); a switch away from a detached HEAD no branch contains is refused (its commits would only be in the reflog); whether a stash was made is decided by `refs/stash` changing, not by the exit code, and a failed switch puts back exactly the entry it made (by commit id), never whatever is on top; after a git timeout nothing is popped and the owner is told the changes are in `git stash`.

## Decision: chat box layout A
- Mockups approved by the owner on 2026-12-13/14: [chat-box-layout-proposal.html](../../../design/mockups/chat-box-layout-proposal.html) (options) and [chat-box-a-shorten-proposal.html](../../../design/mockups/chat-box-a-shorten-proposal.html) (the chosen behaviour). Shortest name: 100 px (owner).
- Two rows inside the box. Top: folder, branch, permission, plan usage. Bottom: attach, voice, model, send or Stop. Top-row controls use the compact (sm) button size.
- Each row measures itself (`composer/fitRow.ts`, `ToolbarRow.tsx`): CSS shortens the folder and branch names with "…" down to `--fit-floor` (100 px); if the row is still too wide it takes one step at a time. Top row: 1 usage loses "wk 19%", 2 permission becomes one word (Ask, Edits, Plan, Full), 3 usage is the dial only, 4 permission is its icon, 5 branch is its icon (the dot stays), 6 folder is its icon. Bottom row: 1 effort goes, 2 model is a sparkle icon and the token count hides. The step numbers live in one `TOP_ROW` / `BOTTOM_ROW` map. Once any step is taken, names stay at the floor so space freed by an icon never grows a name back. A name shorter than the floor keeps its own width.
- Every icon keeps its name in a tooltip and its aria-label (the disabled branch button too, through a wrapper). No fixed pixel breakpoints: it works for any name length or font size.
- Rejected: a single row with an overflow menu (hides controls), and a strip under the box (context sits outside the box).

## Not built, open follow-ups
- The branch under each chat in the sidebar (chats in one folder share a working tree, so it would be per folder, read live).
- Blocking a switch while another chat or a job worker runs in the same folder (only this chat's own running reply disables the picker today).
- An open menu does not follow its trigger if the row re-fits underneath it; the bottom row re-fits on each streamed token count update (cheap).

## Changes
Branch `feat/T-096-branch-picker`, not committed yet.
- Rust: `src-tauri/src/chats/branches.rs` (new), `src-tauri/src/chats/mod.rs`, `src-tauri/src/lib.rs`.
- Branch picker: `src/components/BranchPicker.tsx` (new), `src/chats/api.ts`, `src/chats/devMock.ts`. Uses the existing `branch` icon.
- Layout: `src/components/composer/fitRow.ts` and `ToolbarRow.tsx` (new), `tests/composer/fitRow.test.ts` (new), `src/components/ChatView.tsx`, `src/ui/Menu.tsx` (`MenuButton` `fit` option), `NewChatControls.tsx`, `ChatFolderMenu.tsx`, `UsageDialButton.tsx` (dial plus text), `ModelControl.tsx` (effort and icon steps), `src/styles.css`.
- Mockups in `brain/design/mockups/`: `branch-picker-proposal.html`, `branch-picker-interactive.html`, `chat-box-layout-proposal.html`, `chat-box-a-shorten-proposal.html`.
- Screenshots (dark theme, dev server on mock data) in `brain/work/tickets/shots/T-096/`: the wide chat box, the branch menu, the stash dialog, the narrow chat box.

## Verification
- `cargo test` 575 passed (10 in `chats::branches`, real git in temp repos: list and relations, locked worktree branch, stash and restore, older stash left alone, merge in progress, detached HEAD, bad names, non-repo folder); `npm test` 57 passed (6 for the fit steps); clippy with warnings as errors, `cargo fmt --check`, typecheck, lint, format check and `npm run build` clean.
- Checked in the dev server on mock data with Playwright: branch button, menu, locked job branch, dirty confirm dialog, stash and switch; the two rows at window widths 1700, 1250, 980 and 760 (box 790 down to about 470 px): every row fits, names cut at the floor first, then usage and permission shorten, then become icons, no overlaps.
- Two Opus reviews (2026-12-13/14). Branch picker: two blockers (stash restore, unfinished merge) and the important findings fixed. Layout: no blockers; fixed the picker showing on Hub chats, the scattered step numbers, late fonts, the disabled button's tooltip. Fixes after each review were not re-reviewed.
- Not yet done: a run in the packaged Tauri app against a real repository, the Fold, and `qa-checker`.
