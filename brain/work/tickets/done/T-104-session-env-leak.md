# T-104: A dev app started from an agent chat carries that chat's session variables

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
Reported by the owner: when an agent (Claude Code, inside the release app) starts the dev app, the chat in the release app does not show that the agent finished until the release app is closed and reopened. Seen twice, always with a dev app running next to the release app.

## Cause
Not confirmed. What was checked:
- Not reproduced. The same scenario (a throwaway Claude Code chat whose agent starts a background command that ends after the reply) ran in the dev app and in a second copy of the release exe, next to the owner's release app: the reply showed, the CLI's own follow-up turn showed (T-100), and the chat cleared. Two backgrounds tasks ending at different times also cleared. No shared port, lock or pipe exists between instances (every server binds port 0, the job objects are unnamed); the instances share only the app data folder, `usage.db` (WAL, 2 s busy timeout) and `~/.claude`.
- Found: a Claude Code chat sets session variables for the programs it starts (`CLAUDE_CODE_SESSION_ID`, `CLAUDE_CODE_MESSAGING_SOCKET`, `CLAUDE_CODE_MESSAGING_TOKEN`, `CLAUDE_CODE_CHILD_SESSION`, `CLAUDE_CODE_CHILD_NOTES_DIR`, `CLAUDE_CODE_SESSION_ATTENDED`, `CLAUDE_CODE_AUTO_MODE_SERVER`, `CLAUDE_PID`). A dev app started by an agent inherits them, and so does every CLI that app launches (its startup tool probe, the launch-time quota probe, every chat run), so those CLIs claim to be children of the owner's chat and carry the socket and token it uses to talk to them. The hub removed only `CLAUDECODE` and `CLAUDE_CODE_ENTRYPOINT`. A nested `claude` with the inherited variables got its own session id and did not write into the parent's transcript, so the exact harm is not shown; this is the only link found between "the dev app was started by the chat" and "the chat misbehaves".

## Decision
Harden, and ask the owner to confirm: the hub removes the parent-session variables (`PARENT_SESSION_ENV`) from its own environment at the start of `run()` (so nothing it starts inherits them: agent CLIs, `gh`, git, an extension's CLI, QA commands; the reviewer found spawns that bypass `spawn_in_job`), `spawn_in_job` drops them again for each agent CLI before the command's own `env_remove` and `env`, and `npm run dev:debug` drops them from the dev app's environment. A hub started normally has none of these, so nothing changes for it. Rejected: stripping all `CLAUDE_CODE_*` (the owner's own settings, such as the Bedrock and Vertex switches, live there).
If the symptom comes back with these dropped, the cause is something else; next step would be logging the run events the release app receives while a dev app runs.

## Changes
`src-tauri/src/providers/process.rs` (`PARENT_SESSION_ENV`, `scrub_parent_session_env`, `drop_parent_session_env`, one test), `src-tauri/src/lib.rs` (the startup call), `scripts/cdp/dev-debug.mjs`. Branch `feat/T-103-extensions-redesign` (PR #97).

## Verification
`cargo clippy --all-targets -- -D warnings`, the new unit test and the full `cargo test`; in the dev app started from an agent session: a real Claude Code chat run in a throwaway chat still works and its background follow-up still arrives. `qa-checker`: all checks pass, 803 tests. `code-reviewer`: spawn_in_job is the only path for agent CLIs and the order is right; other spawns (extension writer, QA commands, gh, git) bypassed it, so the startup scrub was added; its test only checks the removal list, not a real spawn. After the startup scrub: the dev app, started with `CLAUDE_CODE_SESSION_ID` and the token set, starts without a panic and reads its quotas; `providers::process` tests pass (20). The scrub was not re-reviewed by a second agent run, and a spawned CLI's real environment was not read back. Not verified: that this removes the owner's symptom.
