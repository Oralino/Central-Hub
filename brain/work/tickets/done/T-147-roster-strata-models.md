# T-147: The Roster doesn't list Strata's models

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-22
- **GitHub Issue:** -

## Summary
In the Roster's member dialog, choosing Strata offered only a placeholder called `strata`. The chat's model picker lists the installed models.

## Cause
- `RosterView` passed the dialog live model lists for five providers, without Strata, Ollama and FreeLLMAPI. The dialog then fell back to built-in names.
- Provider statuses that arrived while the dialog was open reset its form to Claude Code, so a quick choice of Strata was lost.
- Strata counts as unavailable while it serves nothing, so an installed model still got the "not installed or running" warning.

## Decision
- The Roster reads Strata's installed models the way the chat picker does (T-041): the list cached at startup first, then a fresh one. An empty fresh read keeps the cached list.
- Ollama and FreeLLMAPI use the catalog's live list too. While they are stopped the dialog still offers the built-in names.
- The form uses the lists and statuses from when it opened. Labels and warnings use the live statuses.
- No warning for a chat member whose Strata model is installed, because Central loads it on demand. The build job lead keeps the warning: build jobs don't load Strata. Other members in a build job need the model loaded first as well, and the dialog doesn't say so.

## Changes
`src/roster/RosterView.tsx`, `src/roster/AgentModal.tsx`, `src/components/NewChatControls.tsx`. Branch `fix/T-147-roster-strata-models`, PR https://github.com/Oralino/Central-Hub/pull/136

## Verification
Dev app over the debug port, with Strata and Ollama stopped. No member was saved.
- Strata lists `qwen4-35b-a3b-ud-iq4_xs`, with its load settings below and no warning.
- Opened right after entering the Roster: Strata stays selected when the statuses arrive, and Codex's "not installed" label clears. Before the fix, the same steps reset the form to Claude Code.
- A mistyped Strata model, stopped Ollama, and the build job lead on Strata still show the warning.
- Claude Code, Antigravity and Codex still show their own lists.
- Dark and light theme: `brain/design/evidence/T-147-roster-strata.png`, `T-147-roster-strata-light.png`.

Not tested: Ollama and FreeLLMAPI while running, a failing Strata read, a narrow window, opening the dialog within the first seconds after Central starts.

Checks: lint, format, typecheck and build pass; 124 frontend tests pass. No Rust changes, so cargo was not run.

Review: Sonnet Reviewer through Central, four findings; three fixed, the one about build jobs is recorded under Decision.

## Closed
Merged in [PR 136](https://github.com/Oralino/Central-Hub/pull/136). Commits:
- `148b7dc` fix: list Strata's installed models in the Roster (T-147)
- `13640ed` chore: bump version to 0.1.6 for the release (T-147)
