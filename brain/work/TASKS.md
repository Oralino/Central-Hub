# Tasks

Index of open and in-progress tickets. Closed ones: [DONE.md](DONE.md). Template: [tickets/_TEMPLATE.md](tickets/_TEMPLATE.md).

## In progress
- [T-153 The whole window gets a scrollbar while a subagent works](tickets/in-progress/T-153-whole-window-scrolls.md): hidden labels in a long list stretched the window
- [T-152 Chats lose the browser after a second Central has run](tickets/in-progress/T-152-browser-tools-after-second-instance.md): each running Central now keeps its own run files
- [T-150 A Codex update can leave Codex unable to start](tickets/in-progress/T-150-codex-half-published-update.md): Central installed a release before its Windows program was published
- [T-151 One right-hand panel instead of two](tickets/in-progress/T-151-side-panel-redesign.md): five fixed tools, status always visible, two tools at once; built, waiting for review and the pull request
- [T-149 Finished subagents and tasks move into the chat](tickets/in-progress/T-149-finished-cards-in-chat.md): they stay with the reply that did the work
- [T-148 Prepare releases in an automatic pull request](tickets/in-progress/T-148-release-pr.md): one open PR holds the next version and changelog; merging it releases
- [T-147 The Roster doesn't list Strata's models](tickets/in-progress/T-147-roster-strata-models.md): the member dialog offered only a placeholder
- [T-144 One team for chats and build jobs](tickets/in-progress/T-144-roster-in-chats.md): the Roster decides who a chat can hand work to and replaces Settings › Subagents; a used-up budget ends in a handoff and the owner's choice
- [T-145 Fold Home's Activity sections](tickets/in-progress/T-145-fold-home-sections.md): Plans, Live job and the team open and close from their titles; same PR as T-143
- [T-143 Each plan's usage on Home](tickets/in-progress/T-143-home-plan-usage.md): the Plans section from PR 116 replaces the quota rings; the rest of PRs 115 and 116 is left out
- [T-142 Subagent chats out of Projects](tickets/in-progress/T-142-hide-subagent-chats.md): they show only on their card and in Activity
- [T-141 Subagent local models](tickets/in-progress/T-141-subagent-local-models.md): collapsible model list, Central starts Ollama and Strata for a subagent

## Open
- [T-146 A Codex member sometimes says it has no tools](tickets/open/T-146-codex-member-without-tools.md): at Low effort it gives up without reading anything
- [T-140 Antigravity's research helper fails in Accept edits](tickets/open/T-140-antigravity-research-in-accept-edits.md): Central refuses the shell command it searches with
- [T-138 A build job blocks when a worker doesn't commit its files](tickets/open/T-138-uncommitted-worker-files.md): the lead sees an empty diff, the merge waits for a review, and the tasks end as stuck
- [T-137 Rules imported with @file don't reach Codex and Antigravity](tickets/open/T-137-imports-in-codex-and-antigravity.md): they see only the `@docs/rules.md` line
