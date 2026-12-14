# Central Hub

Windows desktop app that runs an orchestrator agent (e.g. Opus 5.5) which delegates tasks to other agents (Claude Code, Anthropic API, OpenAI/Codex, Ollama, Strata, Antigravity) to build software together. Goals and scope: [brain/product/REQUIREMENTS.md](brain/product/REQUIREMENTS.md).

Status (2026-12-12): beta `v0.1.2`, with signed auto-updates. Working: chats with Claude Code, Antigravity and local or API models (Ollama, Strata, FreeLLMAPI, Anthropic and OpenAI APIs), with model switching inside a chat; build jobs with an LLM, Claude Code or Antigravity orchestrator and workers in their own git worktrees; rosters, usage and quotas, the Extensions tab, the Telemetry design system and custom themes. Open work: [TASKS.md](brain/work/TASKS.md).

## Stack
Tauri 2 (Rust core in `src-tauri/`) + React + TypeScript + Tailwind CSS (UI in `src/`, Vite, rendered by WebView2). Windows only. Details: [ARCHITECTURE.md](brain/engineering/ARCHITECTURE.md).

## Commands
Run from the repo root unless noted.
- `npm install`: first-time setup.
- `npm run tauri dev`: run the app with hot reload.
- `npm run dev:debug`: the same with the WebView2 debug port (9223) and its own profile, for testing with `node scripts/cdp/cdp.mjs` (required, see Verification).
- `npm run tauri build`: release exe and NSIS installer in `src-tauri/target/release/bundle/nsis/`.
- `npm run typecheck`: TypeScript check. `npm run build`: typecheck plus frontend build.
- `npm run lint`: ESLint. `npm run format` / `npm run format:check`: Prettier (CI runs the check).
- `npm run icons`: regenerate `src/ui/icons.tsx` after adding an SVG to `brain/design/brand/icons/`.
- In `src-tauri/`: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Documents
| File | Owns | Maintained by |
|---|---|---|
| `CLAUDE.md` | rules, commands, workflow, high-risk areas | lead |
| `README.md` | public description, setup, build | lead |
| `brain/product/REQUIREMENTS.md` | goal, features, owner decisions, scope, acceptance | lead, from owner answers |
| `brain/design/DESIGN.md` | look and UI rules | design-advisor drafts, owner approves |
| `brain/design/UI-RULES.md`, `COMPONENTS.md`, `IMPLEMENTATION.md`, `UI-REVIEW-CHECKLIST.md` | rules for writing UI, component catalogue, how v2 is built, UI PR checklist | lead, with DESIGN.md |
| `brain/design/brand/` | brand book, tokens (JSON source, generated CSS), logo, icons, provider logos | design-advisor drafts, owner approves |
| `brain/engineering/ARCHITECTURE.md` | stack, modules, adapters, data flow, limits | lead |
| `brain/work/TASKS.md` / `DONE.md` | index of open / closed tickets | lead |
| `brain/work/tickets/` | one file per change or bug, by status | lead |
| `brain/archive/` | retired docs (PROJECT_SETUP.md); not context | - |

This project keeps no `WALKTHROUGH.md` (owner, 2026-12-11: it cost tokens for no use). The global rule to write one does not apply here: decisions live in the tickets' Decision sections.

## Agents
The team is defined in `~/.claude/` (CLAUDE.md "Engineering team" and `~/.claude/agents/`). Without those agents, the main session does the work itself. This project adds no agents of its own.

### Always-hard areas
Opus diagnoses and designs, plus `code-reviewer` and `qa-checker`, whatever the change size:
- Agent process lifecycle: spawning, streaming, cancelling, killing whole process trees, no orphans.
- Git worktree, branch and merge operations on the owner's repos (data-loss risk).
- Credentials: API keys live in Windows Credential Manager, never in config files, logs or the UI state.
- The hub's own tool loop for raw models: shell and file access limited to the worker's worktree plus a command allowlist.
- Driving Antigravity through its `agy` CLI, and any provider settings: they go only into the worker process's environment, never into the owner's global tool configs.
- Cost and token limits that stop runaway jobs.
- Writing to other tools' extension configs (T-005): only on an explicit owner action, with a preview and a backup first, never silently.

### Design
`design-advisor` applies (UI project). Every UI design step (new screen, layout change, DESIGN.md direction) shows the owner a visual UI mockup before anything is built.

**Any change to UI code** (`src/**/*.tsx`, `src/styles.css`) follows [brain/design/UI-RULES.md](brain/design/UI-RULES.md): read it and the relevant [COMPONENTS.md](brain/design/COMPONENTS.md) entries first, build from `src/ui/` components and design tokens only (no raw hex, no hand-rolled buttons, no other icon library), and paste the ticked [UI review checklist](brain/design/UI-REVIEW-CHECKLIST.md) with screenshots into the PR.

### Verification: every bug fix and every feature (owner rule, 2026-12-14)
Applies to everyone and every AI working in this repo, and overrides the "Review and QA by tier" table in the global team rules (no tier skips it, however small the change). A bug fix or a new feature is not done, and is not committed or put in a PR, until all of this has run. Exempt: changes that alter no behaviour of the app or its tooling (docs, ticket and index edits, comments, formatting). Rust-only, config, CI, script and test changes are not exempt: test them through the app too (for Rust, call the command with `inv(...)` from `cdp.mjs eval`).
1. **Run the dev app and test it through the debug port.** `npm run dev:debug` starts `tauri dev` with WebView2's debug port (9223) and its own WebView2 profile, so it runs beside an installed Central Hub. Drive the changed behaviour with `node scripts/cdp/cdp.mjs` (real clicks and key presses, page eval and Tauri commands, screenshots, accessible names): the happy path, the edge and error cases, and what sits next to the change. Details and limits: [scripts/cdp/README.md](scripts/cdp/README.md). The browser mock (`npm run dev`) is a supplement, never the only test. If the app cannot run (for example no Windows machine), say so in the PR instead of skipping it silently. Stop the dev app when done.
2. **The lead (main session) always runs a `qa-checker` and a `code-reviewer` subagent** on the finished diff, whatever its size. The reviewer gets the diff and the changed line ranges. The lead checks every finding, fixes the real ones, and re-tests the fixes in the dev app. This is the owner's standing approval to spawn these two agents for this work, so the global "ask before spawning" rule and its model and effort listing do not apply to them (any other agent still needs approval). Agents that cannot spawn subagents (for example `engineer`) hand this step back to the lead.
3. **Say what was and was not run.** The ticket's Verification section and the PR description list the dev-app tests (what was driven, what happened), the QA result and the review result, and anything not tested (for example light theme or a narrow window). Never write "tested" for something that was not run.
4. **Safety while testing.** The dev app uses the owner's real app data (chats, settings), configs and Credential Manager entries: only the WebView2 browser profile is separate. Do not send messages in real chats, cancel previews that would write to another tool's config unless the test needs the write, and never print secrets. The debug port is open to every program on this PC while the app runs, and `eval` can call any Tauri command, so close the app when the test is done.

### Release checks
Besides lint, tests and build: a secret scan of the repo and bundle; a packaged-app smoke test (`tauri build`, launch, run a job on the mock provider); idle RAM of the whole app under 200 MB private working set (raised to 200 MB by the owner on 2026-12-10, T-011; was 80 MB then 90 MB) with the window visible (`scripts/measure-ram.ps1` after `npm run tauri build`).

## Git workflow
- `main` plus feature branches (`feat/T-012-name`, `fix/T-013-name`); every change reaches `main` through a pull request on https://github.com/Oralino/Central-Hub (public).
- CI (`.github/workflows/ci.yml`, T-007) runs on every PR and push to `main`: frontend format check, lint, typecheck and build, `cargo fmt --check`, clippy with warnings as errors, `cargo test`. Merge only when CI is green (owner rule, 2026-12-09); a red build gets fixed on the PR branch first.
- Conventional Commits, one logical change per commit, message ends with the ticket ID: `feat: add Ollama adapter (T-004)`.
- Commit after a task's review and QA pass. Only the main session commits.
- Never commit secrets. Never push or force-push without asking the owner. Ask before committing if the tree has unrelated changes.
- No AI attribution anywhere.
