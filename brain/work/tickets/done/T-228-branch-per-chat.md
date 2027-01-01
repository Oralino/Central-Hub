# T-228: A separate branch for every chat

- **Type:** bug
- **Status:** done
- **Opened:** 2027-01-01 · **Closed:** 2027-01-01
- **GitHub Issue:** -

## Summary
Changing the branch in one chat changed it in every chat of the project (owner, 2027-01-01). Claude and Antigravity worked on two things at once, both switched branches, and clashed. Every chat should have its own branch, and a model should be able to set one up by itself.

## Cause
A chat had no branch of its own: it runs in the project folder, and git has one branch per folder. The branch button ran `git switch` there, and so did the agents. The Worktree option of T-101 avoids this, but it was off by default and only possible before the first message, because Claude Code was thought to find a chat only from its own folder.

## Decision
Mockup approved by the owner on 2027-01-01: [branch-per-chat-proposal.html](../../../design/mockups/branch-per-chat-proposal.html).
- **Changing a chat's branch moves the chat, not the folder.** Every branch in use has its own folder: the project folder for the branch it is on, a chat worktree (T-101) for any other. Picking a branch takes only this chat to that folder; two chats on one branch share it, and the menu says so first. Probed: `claude --resume` works from another worktree of the repo and back, also for a chat begun in a subfolder; Codex and Antigravity take the folder with every reply.
- **Where a chat works** is kept in `chat-folders.json` and laid over what the tools report (`ChatsState::apply_moves`), so replies, the sidebar, Changes and model switches follow.
- **A new chat starts in the project folder, on the branch it is on** (normally `main`), until the owner or the model makes a branch for the work (owner, 2027-01-01, after trying it). The first version, and the mockup, gave every new chat its own branch by default and remembered the choice per project; both were dropped. "Own branch" (the former Worktree switch) is now a choice for that one new chat. Picking another branch for a new chat opens that branch's folder, without switching the project folder.
- **The project folder** changes branch only through "Switch the project folder…", which says that every chat in it follows. Refused while one of them replies. Kept because the owner may need the folder itself on a branch; not in the mockup.
- **Creating a branch** asks whether the uncommitted changes come along (through `git stash`, put back if anything fails). Refused while another chat replies in that folder: they could be its work.
- **The branch shown is the one git is on**, read from `.git` files at each refresh, so a rename or switch by the agent shows. Consequence for Remove: a branch is deleted only when Central made it (or git's log shows it is that branch renamed) and its work is safe elsewhere. A branch that existed before is never deleted.
- **Agents**: `hub_use_branch`, served by the agents server to Claude Code, Codex and Antigravity chats that work in the shared project folder, with a rule never to switch the branch there. It moves the chat; the running process stays where it started, so the answer tells the agent the new path for the rest of the reply. Not offered in Plan mode, nor in "Ask every time" outside Claude Code, where it could not ask first. It is a rule, not a lock: an agent that ignores it still switches the folder.
- Antigravity does not pass a server's instructions to its model (test: it ran `git switch`), so the rule also goes into its system prompt.
- Antigravity in Auto and Accept edits only reaches its own folder, which broke every git command in a worktree (since T-101). Its chats now also get the project's `.git` (`--add-dir`), which a chat in the project folder has anyway.
- Codex in Auto: its sandbox refuses `.git`, in the project folder too, and its own reviewer then allows the commit. Left as it is: opening `.git` to the sandbox would let a command plant a git hook.
- **Leaving a branch brings the chat back to the project folder** (owner, 2027-01-01: after "we don't need this branch" a chat was left on a detached HEAD). `main` is open in the project folder, so an agent can't switch to it from its own folder with git. Agents in their own folder now get `hub_use_branch` too, with a rule of their own and `done_with_branch`: the chat moves back at once, and Central removes the old folder when the reply's process has ended (Windows keeps a folder a process runs in), and the branch when its work is merged. Uncommitted files keep the folder, unmerged commits keep the branch, another chat there keeps both.
- **When an agent uses plain git anyway**: at the end of a reply, a chat whose branch is gone goes back too, if its folder has nothing to lose (`is_abandoned`: no open changes, no unfinished operation, no commit that no branch has). A folder git already dropped is noticed (`dropped_by_git`) and deleted only when empty: nothing shows that files left in it are saved elsewhere.
- The menu's "Remove this folder" takes every chat on it back to the project folder as well, instead of leaving it read only.
- Rejected: a hub-side lock on `git switch` (each CLI runs its own shell), and copying Claude's session file to the new folder (not needed).
- Phone: the phone uses the same chat view, so it gets the same menu. New commands are a plain yes in `policy.rs`, like `switch_branch` was: none runs code of its own (the setup command is set with a confirm), deletes or publishes.

## Not built, open follow-ups
- Nothing removes a branch's folder by itself when its pull request is merged, or its chat is archived, deleted or moved to another branch by the owner. A folder waiting for the end of a reply stays when Central is closed first. A plain copy is small (about 10 MB for this repo); `node_modules` and build output made in it are not.
- The GitHub side of a renamed branch: a PR opened under the old name is not followed; Create PR then links or opens one for the new name.

## Changes
Branch `fix/T-228-branch-per-chat`, [PR #194](https://github.com/Oralino/Central-Hub/pull/194), merged 2027-01-01 as `a06de82`. Commit `3a7129b` fix: give every chat its own branch (T-228).
- Rust: `chats/moves.rs` (new), `chats/worktrees.rs`, `chats/branches.rs`, `chats/mod.rs`, `chats/model.rs`, `chats/threads.rs`, `chats/runs.rs`, `subagents/mod.rs`, `subagents/parent.rs`, `subagents/server.rs`, `phone/policy.rs`, `lib.rs`.
- UI: `components/BranchPicker.tsx`, `components/worktreeActions.tsx` (was `WorktreeMenu.tsx`), `components/ChatView.tsx`, `chats/branchNote.ts` (new), `chats/api.ts`, `chats/devMock.ts`, `chats/ProjectsTree.tsx`, `home/RecentChats.tsx`, `ui/Menu.tsx` (`MenuGroup` with an icon), `App.tsx`.

## Verification
Dev app over the debug port, in a scratch repo, every model at low effort:
- Four chats in one folder on `main` (two Claude Code, Codex, Antigravity). Three moved to other branches, all four asked at the same time: each named its own folder and branch and the word from before the move; the project folder stayed on `main`. Moving a replying chat and switching a folder in use were refused.
- "Create a branch and commit" without naming the tool, in the shared folder: Claude Code and Codex used `hub_use_branch`; Antigravity did after the rule went into its system prompt (2 of 2).
- Commit on an own branch in Auto: Claude Code, Antigravity (after the `.git` fix) and Codex (2 of 2 with a plain request; once, asked to report refusals, it stopped at the first one, which also happens in the project folder).
- Screens: menu of a moved chat, create with changes (they came along), remove and go on from another branch, switch the project folder with a stash, new chat with Own branch on and off, a rename outside Central, a model switch from Claude to Codex after a move, and restarts of the app. Dark and light, wide and narrow middle column.
- One chat Claude, Antigravity, back to Claude ([picture](../img/T-228-model-switch.png)): Antigravity was on the same branch, saw Claude's uncommitted file and knew the word; after a move to a new branch while on Antigravity, Claude went on in the new folder and committed there.
- New chats stay put (after the owner's change): one started on `main` and stayed there for a question, moved to its own branch when asked for work on a new one, with the project folder still on `main`; Own branch on and a picked existing branch each worked for that chat only, and the next new chat was back on `main`.
- The owner's own words in a scratch repo ("start a new branch we are testing something", "Nevermind we dont need this branch"): Claude Code, Codex and Antigravity each went back to `main`, and folder and branch were gone. With an unmerged commit the branch stayed and the model said so; with an uncommitted file folder and branch stayed; after a plain `git switch --detach` and `git branch -D` the chat was back on `main` when its next reply ended. The menu's Remove: back on `main`.
- Found on the way: a chat opened from a list read before its move kept the old folder on screen (fixed in `App.tsx`).
- Found by testing two branches left in one reply: a branch made from one that is gone was kept although `main` had its commits, and a branch with no other to compare with counted as merged into itself and could be deleted with its work. A branch is now judged by what its start branch or the default branch holds, never by itself (test in `worktrees.rs`).
- Clean-up by the model, before `done_with_branch`: Antigravity refused while the branch was not merged; after the merge Claude Code and Antigravity each deleted the branch and left the folder. Before the fix that left the chat with no branch button; after it, both chats offered "pick a branch". The menu's Remove after a merge took folder and branch.
- `align`: nothing off in the dialogs. In the menus it marks the box around the branch list as 4 px left of the search box: the search box has its own padding, the rows line up.
- Pictures: [menus](../img/T-228-menus.png), [dialogs](../img/T-228-dialogs.png), [sidebar](../img/T-228-sidebar.png). The folder's path is blanked out in the menu picture.
- Checks: format, lint, typecheck, build, 314 page tests, `cargo fmt`, clippy, 1304 Rust tests, on the branch rebased onto `main` after #193.
- Review (Gemini Hydrogen, two parts and a check of the fixes): no way found to lose a branch or uncommitted work, no deadlock. Fixed from it: a scan finishing during a move could give the chat its old folder back; a message sent while a chat moves is refused (the chat is reserved like during a model switch, tested with a slow setup command); a move in one chat no longer blocks sending in another; an agent can't start a team member while it changes branch. Not taken: two claims that did not hold in the code.
- Left over from review: a brand-new chat in its first second has no id yet, so switching the project folder in that moment does not see it.
- Not tested: the phone itself, a real pull request from a renamed branch, `/clear` in a moved chat, Antigravity in Accept edits.
