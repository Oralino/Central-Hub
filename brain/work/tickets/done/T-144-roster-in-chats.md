# T-144: One team for chats and build jobs

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-22
- **GitHub Issue:** -

## Summary
Two places set up helpers and didn't know of each other. The Roster drove only build jobs, though Home showed it beside the new-chat box, and Settings › Subagents drove only chats. On the owner's own default team, one of five members could work in a chat.

## Decision (owner, 2026-12-22, mockup `brain/design/mockups/roster-in-chats-interactive.html`)
- **One team.** A chat hands work only to members of its team; Settings › Subagents is gone. The role decides the access: writers edit, reviewers and QA read.
- **The lead.** In a chat the model the owner talks to leads. The roster's lead is for build jobs only, so it has its own card.
- **Per member:** a "Use in chats" switch. Members billed per use start off, so an update never starts spending by itself; the rest start on.
- **Per chat:** Home picks the team for the next new chat, or "No team". The chat keeps it across model switches and resets. A deleted team falls back to the default one.
- **Honest status:** the Roster and Home show who can work now and why not (model not listed, tool not set up, out of quota).
- **New installs** use the team in chats from the start. A saved on/off choice stays.
- **Old settings:** models allowed by hand under Settings › Subagents that aren't on the default team are offered once.
- **Budget:** at 90% members wrap up and write a handoff. Then the owner chooses: add 500k for this chat, let the chat's model finish, or start fresh with the handoff. "The lead finishes alone" skips the question. Before, members were cut off and only the lead saw the handoff Central built.
- **Room for the handoff:** Antigravity reports a whole reply's tokens only at its end, so one report can jump past the limit. Members that weren't asked yet still are, and are stopped after another tenth of the budget (at least 10k tokens).
- **Saving:** every Roster change saves at once. The built-in team can't change, so editing it makes the owner's own copy, which becomes the default if the built-in one was.
- **Rejected:** keeping a per-model list beside the teams (two places again); letting the lead pick a member's effort (the Roster would not mean what it says); adding budget by itself (it would not be a limit).

## Changes
- Core: `subagents/team.rs` (new), `subagents/mod.rs`, `catalog.rs`, `server.rs`, `own_agents.rs`, `tests.rs`; `store/model.rs` (`use_in_chats`, `on_budget_out`); `chats/runs.rs` (`start_chat` takes a team); `providers/mod.rs`; `lib.rs` (`check_team`, `get_chat_team`, `choose_team_budget`; `list_subagent_models` removed).
- UI: `src/roster/` (`RosterView`, `AgentModal`, `ChatTeamSettings`, `StrataLoadChoice`, `TeamNameDialog`, `team.ts`, `useTeamStatus.ts`), `src/home/HomeSidePanel.tsx`, `src/components/` (`ChatTeamSection`, `SubagentList`, `TeamBudgetCard`, `ChatView`), `src/chats/chatTeam.ts`, `src/App.tsx`. Removed: `SubagentsSettings.tsx`, `SavePresetDialog.tsx`, `SubagentsRow.tsx`.
- Docs: `DESIGN.md`, `ARCHITECTURE.md`, `REQUIREMENTS.md`, `CLAUDE.md`, both mockups.
- **Branch:** `feat/T-144-roster-in-chats`, on top of `feat/T-143-home-plan-usage`, PR https://github.com/Oralino/Central-Hub/pull/135

## Verification
- **Checks:** `cargo fmt --check`, clippy with `-D warnings`, `cargo test` (1092 pass), typecheck, lint, format check, build and `npm test` (124 pass).
- **Dev app, Roster, real data:** the owner's team showed one ready plan member of each kind that works, the two missing models and the billed member as designed, and the offer for the two old models. On a throwaway team: switching a member off and on, adding a billed member (off by default), renaming (a taken name is refused), duplicating, deleting (also while it was picked on Home), and the built-in team turning into a copy. Each was checked in `rosters.json`.
- **Dev app, live chats** led by Haiku in a scratch repo, with members on Gemini Hydrogen, GPT-6-Luna and Haiku:
  - Three members worked side by side and showed in the Team row and under the reply.
  - Budget: Gemini and Haiku members wrote their own handoffs. "Add 500k" continued both from their handoffs and raised only that chat's limit. "Let Haiku finish" worked after an app restart. "Start fresh" kept the team and began a new budget.
  - "No team" gave the chat no team tools and was remembered; the next new chat was back on the default team.
- **Browser version with sample data:** the budget card and its Dismiss, dark and light, 1000px and 1300px windows.
- **Found and fixed while testing:** Antigravity's late token report cut other members off without a handoff; too little room for a handoff at small budgets; the member table hid its switches at 1000px; the Roster waited for a slow tool check before showing teams.
- **Review** (Gemini Hydrogen through Central, three parts and checks of the fixes): every bug it found is fixed. Left on purpose: the "Edit load settings" button is full size beside a full-size select, and `QuotaRing` stays as a catalogued component though nothing shows it now. The important ones: a Claude Code member with a leftover background command never ended (now `process::start_steerable`); a late HANDOFF could replace a finished answer; a handoff message could be lost when a reset failed; a failed Roster save could race the next one.
- **Number fields** (afterwards, owner's request): a typed limit was lost when a shortcut such as Ctrl+N left the page; it is saved now, and both limits show their unit. Reproduced before the fix and tested after it in the dev app: Ctrl+N, clicking away, an empty field and a number over the maximum.
- **Wide sidebar** (afterwards): the member table was sized by the window, so a 420px sidebar cut off the switches at 1280px, and its hidden labels gave the page a scrollbar. It now follows its page's width. Measured without overflow in the browser version at window/sidebar 1280/420, 1000/240, 1000/420 and 1500/240.
- **Not tested:** a Codex member writing a handoff (it takes the message the same way as in chats; its runs were too short), a local model as a member after this change, a real build job, the installed release build.
- Seen on the way: [T-146](../open/T-146-codex-member-without-tools.md), a Codex member at Low effort giving up without reading anything.

## Closed
Merged in [PR 135](https://github.com/Oralino/Central-Hub/pull/135). Commits:
- `3802cf7` feat: one team for chats and build jobs, with a handoff when its budget runs out (T-144)
- `b44e885` fix: keep a typed limit, show its unit and fit the member table beside a wide sidebar (T-144)
