# T-101: Tab suggestion and a worktree option in the branch picker

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-14 · **Closed:** -
- **GitHub Issue:** -

## Summary
Started as T-097; renumbered on 2026-12-14 because open Oralino PRs already use T-097, T-098 and T-100.

Two chat box features, one ticket (owner, 2026-12-14), shipped together:
1. After a reply, the empty chat box shows a likely next message in faint text; Tab fills it in.
2. A Worktree switch in the T-096 branch picker: the chat works in its own copy of the repo on its own new branch, so it doesn't touch the owner's folder or other chats.

## Decision: Tab suggestion
- Mockups: [tab-suggestion-proposal.html](../../../design/mockups/tab-suggestion-proposal.html) (static states) and [chat-features-interactive.html](../../../design/mockups/chat-features-interactive.html) (behaviour, shared with the worktree part).
- How it knows what to suggest: after a reply ends cleanly, the hub makes one small call with the user's last message and the end of the reply: "write the user's most likely next message, 15 words max, or NONE". NONE shows nothing.
- When: only after a clean finish. Not after Stop, an error, or while a permission or question card is open. A newer turn cancels an older guess.
- Model: small and cheap by default (Haiku 5.5 for Claude Code chats); local chats use their local model. Setting in Settings > General: on or off, and which model.
- Behaviour: faint text in the empty box with a Tab hint. Tab turns it into editable text with the cursor at the end; it is never sent by itself. Enter on an empty box sends nothing. The first typed key or Esc hides it for that turn. Tab keeps its normal meaning whenever no suggestion is showing.
- Checked 2026-12-14: Claude Code 2.1.341 has `--prompt-suggestions`, but it sent no `prompt_suggestion` message in a headless run (one-shot or streaming input), so the hub makes the call itself. A lean Haiku call (`--system-prompt`, `--tools ""`, `--strict-mcp-config`, `--disable-slash-commands`, `--setting-sources ""`, no saved session) measured about 750 tokens and under a second.
- Privacy (Opus review): Haiku sees only Claude Code chats on the owner's plan. A chat on a local Ollama model guesses with that same model; other chats (APIs, Antigravity, Strata, FreeLLM) get no suggestion unless the owner picks the local writer, which stays on this PC. `chats/suggest.rs` `writer_for`.
- Built differently from the mockup: the suggestion sits as faint text over the box with a Tab chip (no new `src/ui` component); "Worktree ready" is a toast, not a card in the chat.

## Decision: worktree option
Designed from scratch on 2026-12-14 (an earlier plan with a PR-fix flow, helper branches and "Open chat in folder" was dropped by the owner). Mockup: [chat-features-interactive.html](../../../design/mockups/chat-features-interactive.html).
- Where: a Worktree switch at the bottom of the branch picker, only where the picker shows (git folder, chat that runs in the folder). Chosen before the first message, then fixed: Claude Code finds a chat's session by its folder (`find_claude_session` in `chats/runs.rs`), so the folder can't change mid-chat. Disabled while a reply runs.
- Always a new branch, never an existing one (git refuses a branch checked out twice). Named `hub/<chat title slug>`, made unique. Started from a local branch the owner picks in the same list (default: the folder's current branch); build-job branches can't be picked. Remote branches and opening a PR's own branch: not included (owner).
- Location: the hub data folder, `worktrees\` next to the build jobs' (owner). Outside the repo so file watchers, indexers and searches don't pick it up.
- Setup: ignored files listed in the repo's `.worktreeinclude` (Claude Code's convention) are copied; nothing is copied otherwise. Optional setup command per repo set by the owner, empty by default (owner). Progress shows in the chat; a failed setup keeps the worktree and shows the error.
- Inside a worktree chat the picker shows the worktree instead of branches: branch, start point, commits not sent, uncommitted changes, size, path, and the actions below.
- Create PR: push the branch and `gh pr create` into the start branch; afterwards "Push to PR #N". Asks first, never forced.
- Merge to…: any local branch of the same repo (owner). Runs in the folder where that branch is checked out, or in a temporary worktree removed afterwards. Refused if that folder has uncommitted changes, the merge would conflict, or a build job uses the branch. Nothing is pushed. Merging into another clone (such as Private-Central-Hub) is not a hub feature: the owner asks the chat to run `scripts/pull-feature.sh` there.
- Remove worktree: plain `git worktree remove`, refused with uncommitted changes, never forced. The branch is deleted when fully merged (owner): `git branch -d` when git sees it merged into its start branch; for squash or rebase merges, only when GitHub says the PR is merged and the PR's last commit is exactly the branch's last commit (then `git branch -D`). In every other case (not merged, newer local commits, GitHub unreachable, no PR) the branch is kept and the dialog says why. The chat becomes read-only. No Restore.
- Start-up check: compare the hub's records with `git worktree list` and run `git worktree prune`, so a folder deleted by hand or a moved repo doesn't leave a broken chat; the branch is kept.
- Sidebar: worktree chats get a small "worktree" tag.
- Hardening from the Opus review (2026-12-14): a removed worktree's path is never reused; the start-up check forgets only the hub's own vanished worktrees (no repo-wide `git worktree prune`); merges are checked for conflicts with `git merge-tree` before any folder is touched, and a merge that stops half way (including a timeout) is aborted; a temporary merge worktree that can't be removed is reported; a removal that Windows half-finishes (a file in use) marks the record removed and names the leftover folder; `gh` always gets `--repo` for `origin` (a clone with an `upstream` can't open a PR on the wrong repo) and an existing PR is adopted; refs are always `refs/heads/...`; the branch delete is `update-ref -d <ref> <checked tip>`; one worktree write at a time; build-job branches can't be a start point; a deleted start branch still counts the work; a worktree made for a new chat whose send didn't go through is reused on the next Enter, and the switch turns off only when the chat really starts.
- Second Opus pass (2026-12-14): the write lock covers only naming, `worktree add` and saving the record (not the setup command, pushes or GitHub calls); a merge killed after git wrote the files but before the commit (no `MERGE_HEAD`) is undone with `git reset --merge` in the folder that was checked clean just before, or the owner is told which folder to check; the suggestion uses the freshly loaded transcript's source and the hub's own record of a chat's Local · API source, so a stale page can't send a local chat to Haiku; a "Job …" title gets a `hub/chat-job-…` branch; the sidebar's start-up check skips while a removal runs.
- Icon: the existing `layers` icon stands for worktrees (the hub set has no worktree icon).

## Plan
- Rust: `src-tauri/src/chats/worktrees.rs` (new): create, status, remove, branch clean-up, push and PR, merge, start-up check. Reuse the job worktree git helpers (`orchestrator`, `JobWorkspace`). Tests with real git in temp repos, as `chats/branches.rs` has.
- Chat record gains an optional `worktree { path, branch, base, repo }`; `chat_cwd` returns the worktree path, so Claude Code, Antigravity and the hub tool loop run there unchanged.
- UI: `BranchPicker.tsx` (Worktree row, settings, worktree view), sidebar tag, suggestion ghost text in the composer, settings in Settings > Chat. From `src/ui/` components per UI-RULES.
- Always-hard area (git worktree, branch and merge operations): Opus design review, `code-reviewer` and `qa-checker`.

## Not built, open follow-ups
- Remove isn't blocked while a background task (T-073) of the chat still runs in the worktree; the dialog asks to close programs first, and a half-finished removal is reported.
- A chat started from a subfolder of a repo runs at the worktree's root.
- No sweep of stale `_merge-*` temporary worktrees beyond reporting them.
- A worktree made for a new chat and then abandoned (switch turned off before sending) has no chat and no UI to remove it.
- From the Opus QA pass (minor, not fixed): a branch mid-rebase in an owner worktree is offered as a merge target (the merge then fails safely); the setup command is saved per chat folder, so a subfolder chat doesn't see the repo root's; picking the Worktree row closes the menu (the mockup switched the list in place); focus goes to the page after saving Worktree settings; the PR dialog's command preview leaves out `--repo`.

## Changes
Branch `feat/T-101-chat-suggestions-worktrees`, [PR #92](https://github.com/Oralino/Central-Hub/pull/92). Commits `2222807` feat: Tab suggestion and a worktree option in the branch picker (T-101); `9859070` docs: ticket, mockups and screenshots (T-101). Merged into Private-Central-Hub on 2026-12-14 (one conflict in `ChatView.tsx` with the private changed-files dock, both kept).
- Rust: `src-tauri/src/chats/worktrees.rs` and `suggest.rs` (new); `chats/mod.rs` (store, `build_index_with`), `chats/handoff.rs` (`run_haiku_oneshot`, `run_local_oneshot`), `chats/branches.rs` (helpers made `pub(crate)`), `workspace/git.rs` (shared `run_command_with_timeout`), `store/model.rs` (`prompt_suggestions`, `suggestion_writer`), `lib.rs`.
- UI: `src/components/WorktreeMenu.tsx`, `src/chats/worktrees.ts` (new); `BranchPicker.tsx`, `ChatView.tsx`, `src/chats/ProjectsTree.tsx`, `api.ts`, `devMock.ts`, `src/settings/SettingsView.tsx`, `api.ts`, `devMock.ts`.
- Mockups: `brain/design/mockups/tab-suggestion-proposal.html`, `brain/design/mockups/chat-features-interactive.html`.
- Screenshots (dark theme, dev server on mock data): `brain/work/tickets/shots/T-101/`.

## Verification
- `cargo test` 595 passed (20 new: 18 in `chats::worktrees` with real git in temp repos, 2 in `chats::suggest`), clippy with warnings as errors, `cargo fmt --check`; typecheck, lint, Prettier check, `npm test` (57) and `npm run build` clean.
- Dev server on mock data, with Playwright: Worktree switch and start list, settings dialog, first message makes the worktree (toast), the chat's folder and branch buttons, suggestion ghost text and Tab, worktree menu, Merge and Remove dialogs, sidebar tag.
- Opus review (2026-12-14): no data-loss blockers; 7 important findings fixed, then a second pass found 3 more important ones (lock scope, a killed merge without `MERGE_HEAD`, a stale source for suggestions), fixed. 597 Rust tests pass.
- Opus QA (2026-12-14): every acceptance point passed in the dev server and in exploratory real-git tests (13, in temp folders, removed afterwards). Fixed from it: New chat no longer starts in another chat's worktree (`App.tsx` remembers the repo, not the worktree); a moved or deleted repo makes its worktree chat read-only; a "Job" title never makes a `hub/job*` branch; merge commits read "Merge branch 'hub/x' into main"; skipped `.worktreeinclude` files are mentioned in the toast; Create PR works when the agent already pushed the branch. 598 Rust tests pass.
- Not yet done: a run in the packaged app against a real repository, a real `gh pr create` and squash-merged PR, `qa-checker`.
