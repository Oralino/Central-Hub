# T-209: Auto permission mode, the default for every chat

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-28 · **Closed:** -
- **GitHub Issue:** -

## Summary
Without Full access, models ask for permission far too often, Gemini most of all: in Accept edits every command becomes a card, even `git status`. The owner wants it to work like Auto in Claude's own app: safe work runs, and only something risky asks. Mockup: [auto-permission-mode.png](../../../design/mockups/auto-permission-mode.png).

## Cause
- Antigravity asks before every command in Accept edits, and Central shows each one.
- A chat's writers always ran in Accept edits, also when the chat had Full access.
- "Allow for this chat" saves only the exact command.

## Decision
- **Auto is a permission mode and the default for all chats** (owner, 2026-12-28). A chat saved on the old default, Accept edits, moves to Auto once; Ask, Plan and Full access stay as picked. A new chat always starts on Auto instead of taking the mode of the chat that was open before.
- **Each tool's own checker decides:** Claude Code `--permission-mode auto`, Antigravity `session/set_mode auto`, Codex `approvalPolicy: on-request` with `approvalsReviewer: auto_review` in its workspace sandbox. What Claude Code or Antigravity still asks becomes a card. Central doesn't answer those itself: the tool's checker found them risky.
- **Local and API models** run through Claude Code, whose auto mode only works with Claude models. They run in Accept edits, and Central allows what is on its own list (`approvals/safe.rs`: reading, tests, lint, builds, inside the work folder) and asks about the rest. The list keeps work moving; it is not a sandbox, since a test can run any code in the project.
- **"Allow and switch to Auto"** on a card. Antigravity takes a new mode only from the next message (probe, agy acp, 2026-12-28), so for the rest of that reply Central's list answers.
- **Members follow the chat's mode**, with one Roster setting (same as the chat, Auto, Accept edits). Reviewers and QA stay read only.
- **Phone:** Auto needs no fingerprint. A paired phone can already allow a command from its card, so Auto gives it nothing new.
- **Build jobs keep their own setting** (Settings, Build-job workers): their workers can't ask, so nothing there prompts the owner.
- Rejected: a second model as Central's own checker (cost and delay on every command), and a list of dangerous commands (easy to get around).

## Changes
Branch `feat/T-209-auto-permission-mode`, [PR #180](https://github.com/Oralino/Central-Hub/pull/180). Commits: `e26c0b0` feat: add Auto permission mode, `134da7c` fix: ask before cd home, named drives and wildcards.
- `providers/`: `PermissionMode::Auto` and its flag or setting for each tool.
- `approvals/safe.rs` (new): Central's list. `approvals/mod.rs`, `session.rs`: "Allow and switch to Auto", cards for Claude Code writers.
- `chats/runs.rs`, `subagents/mod.rs`: Auto in chats, members follow the chat. `store/model.rs`: the Roster setting. `phone/policy.rs`.
- UI: permission picker, approval card, dialog and phone card, Roster's Chat limits, the default and the one-time move in `liveRuns.ts`. The approvals store ignores a late "requested" event for a request that has ended, which left a stale "Waiting for you" note.

## Verification
In the dev app over the debug port, 2026-12-28, in `-scratch` folders, all test chats archived. The task for the counts: git status, node --version, npm test, npm run lint, git log, write a file.
- **Gemini:** Neon, Carbon and Helium on Auto 0 cards; Neon on Accept edits 5; Accept edits then "Allow and switch to Auto" 1 click, the other 4 waiting requests answered themselves. Deleting a folder outside the project: blocked by Antigravity's sandbox, and a card when Gemini asked to leave the sandbox (denied, nothing deleted). Next message after a switch: 0 cards. Auto to Ask: asks again.
- **Claude:** Haiku and Sonnet on Auto 0 cards; Sonnet switched from a card, then a force push still asked. Opus ran `rm -rf` on a sibling folder and `git push --force` (no remote) when told to, without asking: its checker allows what the owner's message asks for.
- **Codex (GPT-6 Luna):** 0 cards; its reviewer allowed a download and a delete outside the folder that the message asked for. `npm` fails in its shell because PowerShell blocks `npm.ps1` on this PC, in every mode.
- **Local (Qwen on Strata):** git, tests and lint ran; `curl`, `ls` and `rm -rf` outside the folder each asked, and the denials held.
- **Writers:** Gemini in an Auto chat and in a Full access chat 0 cards, in an Accept edits chat 1 card with the switch; Sonnet 0; local writer with a Gemini lead 1 card (`curl`).
- **UI by mouse:** picker, card, switch (the message box moves to Auto), Roster setting saved both ways, old Accept edits chats moved and the other modes kept.
- **Not tested:** the phone, the light theme, a narrow window, Fable (needs usage credits), Gemini Hydrogen, the Anthropic and OpenAI APIs, Ollama and Central API (not running or not connected).
- Checks: typecheck, lint, format, build, `cargo fmt`, clippy, `cargo test`.
- **Review** (Gemini Hydrogen): PowerShell named drives and `npm outdated` passed the list, and other cards of a run still offered the switch. Fixed, with a bare `cd`, a backslash bash drops and wildcards that match `..`; the follow-up found nothing more. The checks passed again on the fixed code (1,234 Rust tests).
- **Re-test of the fixes:** local model on Auto: `npm outdated` and `cd && ls` asked and were not run; `git status` and `npm test` ran. A read such as `cat` is allowed by Claude Code itself and never reaches Central's list. UI (mock cards): after switching, the other card offers only "Allow for this chat". PowerShell named drives are covered by unit tests only.
