# Central

Windows desktop app that runs an orchestrator agent (e.g. Opus 5.5) which delegates tasks to other agents (Claude Code, Anthropic API, OpenAI/Codex, Grok, Ollama, Strata, Antigravity) to build software together. Goals and scope: [brain/product/REQUIREMENTS.md](brain/product/REQUIREMENTS.md).

Status: beta `v0.1.21`, with signed auto-updates. Working: chats with Claude Code, Codex, Antigravity, Grok and local or API models (Ollama, Strata, Anthropic, OpenAI and Grok APIs, and your own FreeLLMAPI as Central API), with model switching inside a chat; build jobs with an LLM, Claude Code or Antigravity orchestrator and workers in their own git worktrees; rosters, usage and quotas, the Extensions tab, the Telemetry design system and custom themes. Open work: [TASKS.md](brain/work/TASKS.md). <!-- x-release-please-version -->

## Stack
Tauri 2 (Rust core in `src-tauri/`) + React + TypeScript + Tailwind CSS (UI in `src/`, Vite, rendered by WebView2). Windows only. Details: [ARCHITECTURE.md](brain/engineering/ARCHITECTURE.md).

## Commands
Run from the repo root unless noted.
- `npm install`: first-time setup.
- `npm run tauri dev`: run the app with hot reload.
- `npm run dev:debug`: the same with the WebView2 debug port (9223) and its own profile, for testing with `node scripts/cdp/cdp.mjs` (required, see Verification). Its `align` command finds misaligned UI.
- `npm run tauri build`: release exe and NSIS installer in `src-tauri/target/release/bundle/nsis/`.
- `npm run typecheck`: TypeScript check. `npm run build`: typecheck plus frontend build.
- `npm run lint`: ESLint. `npm run format` / `npm run format:check`: Prettier (CI runs the check).
- `npm run icons`: regenerate `src/ui/icons.tsx` after adding an SVG to `brain/design/brand/icons/`.
- The Rust version is fixed in `rust-toolchain.toml` for every PC, CI and releases; rustup installs it by itself (T-196).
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
The team is defined in `~/.claude/` (CLAUDE.md "Engineering team" and `~/.claude/agents/`). Without those agents, the main session does the work itself. This project adds no agents of its own. The QA and review steps are spelled out in the Verification section below, so they do not depend on those files.

### Always-hard areas
Opus diagnoses and designs, plus the checks and the reviewer (see Verification), whatever the change size:
- Agent process lifecycle: spawning, streaming, cancelling, killing whole process trees, no orphans.
- Git worktree, branch and merge operations on the owner's repos (data-loss risk).
- Credentials: API keys live in Windows Credential Manager, never in config files, logs or the UI state.
- The hub's own tool loop for raw models: shell and file access limited to the worker's worktree plus a command allowlist.
- Driving Antigravity through its `agy` CLI, and any provider settings: they go only into the worker process's environment, never into the owner's global tool configs.
- Cost and token limits that stop runaway jobs.
- Phone access (`src-tauri/src/phone/`): who gets in, what they may run, and what asks for a fingerprint.
- Writing to other tools' extension configs (T-005): only on an explicit owner action, with a preview and a backup first, never silently.

### Design
`design-advisor` applies (UI project). Every UI design step (new screen, layout change, DESIGN.md direction) shows the owner a visual UI mockup before anything is built.

**Any change to UI code** (`src/**/*.tsx`, `src/styles.css`) follows [brain/design/UI-RULES.md](brain/design/UI-RULES.md): read it and the relevant [COMPONENTS.md](brain/design/COMPONENTS.md) entries first, build from `src/ui/` components and design tokens only (no raw hex, no hand-rolled buttons, no other icon library), and paste the ticked [UI review checklist](brain/design/UI-REVIEW-CHECKLIST.md) with screenshots into the PR.

### Phone (T-187)
Every new desktop feature gets a phone decision. A new command needs an entry in `src-tauri/src/phone/policy.rs` (yes, confirm, or desktop only with the reason); a test fails without one, and a command that can run code, delete, merge, publish or change settings is never a plain yes. A new screen or action also gets its version in `src/phone/`, or a line in the ticket saying why not.

### Verification: every bug fix and every feature (owner rule, 2026-12-14)
Applies to everyone and every AI working in this repo, and overrides the "Review and QA by tier" table in the global team rules (no tier skips it, however small the change). A bug fix or a new feature is not done, and is not committed or put in a PR, until all of this has run. Exempt: changes that alter no behaviour of the app or its tooling (docs, ticket and index edits, comments, formatting). Rust-only, config, CI, script and test changes are not exempt: test them through the app too (for Rust, call the command with `inv(...)` from `cdp.mjs eval`).
1. **Run the dev app and test it through the debug port.** `npm run dev:debug` starts `tauri dev` with WebView2's debug port (9223) and its own WebView2 profile, so it runs beside an installed Central. Drive the changed behaviour with `node scripts/cdp/cdp.mjs` (real clicks and key presses, page eval and Tauri commands, screenshots, accessible names): the happy path, the edge and error cases, and what sits next to the change. Details and limits: [scripts/cdp/README.md](scripts/cdp/README.md). The browser mock (`npm run dev`) is a supplement, never the only test. If the app cannot run (for example no Windows machine), say so in the PR instead of skipping it silently. Stop the dev app when done with Ctrl-C or `npm run dev:debug:stop`; never kill it by image name (`taskkill /IM central-hub.exe`), which also kills the owner's release app.
2. **Look at it and measure it (owner, 2027-01-01).** For every change that can alter what is on screen, however small, and whoever wrote the code:
   - **Look:** the lead takes a screenshot of each changed screen and state with `cdp.mjs shot`, opens the picture, and compares it with the mockup or the screen before the change: alignment, spacing, clipping, overlap, wrapping, and the parts next to the change. A screenshot nobody opened doesn't count. Cover a narrow window, long text and the empty or error state where they apply, and light theme if colours changed.
   - **Measure:** a small misalignment is easy to miss in a picture, for people and models. Run `cdp.mjs align` on each changed screen and state (T-222): it lists what is out of line, unevenly spaced, overlapping or cut off. Fix or explain every "off", look at every "check", and put the result in the ticket. It doesn't compare things in different parts of a screen: measure those with `getBoundingClientRect()` in `cdp.mjs eval`. A clean result doesn't replace looking.
   - **States that come and go:** record what appears while the action runs (a `MutationObserver` in `eval`), not only the end result (T-221 was visible for a moment only).
   - **Saved data and chats:** also restart the app, look at a chat or screen the change should not touch, and try the related setting off.
   - **Code written by subagents:** writers work in their own worktree and never start the dev app (one debug port, and it uses the owner's real data). Their report lists the screens and states they changed. After their work is merged into the lead's folder, the lead does this whole step on the merged result; a writer saying "it looks right" is not a check.
3. **The lead (main session) runs the checks, then one reviewer subagent does both the review and the QA searches** on the finished diff, whatever its size (owner, 2026-12-22: one agent, not two; a second one pays the start-up cost again). The lead runs the check commands itself, as plain commands. In Central, start the reviewer through its subagent tools (`hub_list_models`, then `hub_start_subagent` with role `reviewer`), as a reviewer member of the chat's team (T-144; older versions: a model enabled in Settings › Subagents), preferably from another provider than the lead's; outside Central use the `code-reviewer` agent. Its task holds the spec below, the diff, the changed line ranges, what was tested in the app, and for a visual change the screenshots and the mockup. A member in Central can only open files in its own worktree, so commit those pictures to `brain/work/tickets/img/` on the branch first. The repo is public: crop them, or use test content, so they show no private chats, names or folders. The lead checks every finding, fixes the real ones, re-tests the fixes in the dev app, and has the same reviewer check them as a follow-up (`continue_from`), not a new one. This is the owner's standing approval to start this one agent, so the global "ask before spawning" rule and its model and effort listing do not apply to it (any other agent still needs approval). Agents that cannot spawn subagents (for example `engineer`) hand this step back to the lead.
4. **Say what was and was not run.** The ticket's Verification section and the PR description list the dev-app tests (what was driven, what happened), the check results and the review result, and anything not tested (for example light theme or a narrow window). Never write "tested" for something that was not run.
5. **Safety while testing.** The dev app uses the owner's real app data (chats, settings), configs and Credential Manager entries: only the WebView2 browser profile is separate. Do not send messages in real chats, cancel previews that would write to another tool's config unless the test needs the write, and never print secrets. The debug port is open to every program on this PC while the app runs, and `eval` can call any Tauri command, so close the app when the test is done (`npm run dev:debug:stop`, never a kill by name).
6. **Leave no test chats behind (owner, 2026-12-25).** Chats and jobs made for a test go in a folder whose name ends in `-scratch` (such as `~/central-scratch`), never in a real project's folder: Central keeps those out of Projects (T-168). When the test is done, archive every chat it made, leads of test jobs included, with `inv("archive_chat", { tool, id })`. Only archive chats you made; never delete them without asking.

#### What the checks and the reviewer do
Defined here so any agent reading this file does them the same way, whether or not it has the owner's global agent files. If no subagent can be started, the lead does the review itself using this spec and says so. The reviewer is read-only: it never edits, moves or deletes files, and never commits.

**Checks** (the lead, no subagent): the check commands listed under Commands in this file, without `--fix` or `--write`. Independent ones may run at the same time, but never two cargo commands at once. For builds, confirm the expected outputs exist. A check that does not exist is reported as "not configured", never improvised.

**Reviewer** (one read-only subagent). It finds problems and ranks them, and does the QA searches; the lead decides what to fix.
- Before reviewing: read this file first (stack, architecture, secrets policy, guidelines are the rules). Read `brain/design/DESIGN.md` only when the change is visual, and `CONTENT.md` if it exists. Review the diff and line ranges the lead gives; read whole files or neighbouring files (imports, shared types, callers) only where context is needed. Scope is this repo or any folder the lead names.
- Visual changes: open every screenshot and compare it with the mockup. Report anything misaligned, clipped, overlapping or unevenly spaced, and say which pictures were opened. Missing pictures or measurements are a finding. This is a second look; the lead's own is still required.
- Name the cases the lead's tests did not cover that could break: a restart, another chat, a setting off, a narrow window, a state that shows only for a moment.
- What to look for, in priority order: (1) **bugs**: wrong logic, off-by-one, edge cases (empty input, one item, mixed data), unhandled errors, race conditions, resource leaks, broken paths. Stack checks: React hook dependencies and list keys; Python GUIs blocking the UI thread or calling widgets from worker threads; C# missing `await` and undisposed resources; SQL injection; web broken routes or asset paths. (2) **types and contracts**: `any` or unsafe casts, missing or loose types, data that does not match its declared shape, public functions whose behaviour contradicts their name or docs. (3) **security and privacy**: secrets in source, in client-exposed env vars (`VITE_*`, `NEXT_PUBLIC_*`) or in committed config; personal information this file forbids; unsafe input handling. (4) **accessibility** (UI): semantic structure, heading order, keyboard use, visible focus, labels and alt text, colour-only meaning, reduced motion. (5) **responsive and layout** (UI): small screens, overflow, fixed sizes, layout shift. (6) **performance**: needless work in hot paths or renders, large unoptimised assets, blocking I/O, heavy imports. (7) **maintainability**: duplicated logic, dead code, needless abstraction, functions doing too much, content hard-coded where the project keeps it as data. (8) **docs accuracy** when asked: every claim in a README or doc backed by the code, quoting the contradicting line.
- QA searches, on the diff or the files the brief names (the whole repo only for a release): secrets (`AIza`, `sk-` keys, `gh[pousr]_` tokens, `AKIA` keys, `BEGIN ... PRIVATE KEY`, and any client-exposed env value that looks like a key); tracked `.env` files other than `.env.example`, build or dependency folders, and anything else this file forbids; `.gitignore` still lists `.env`, `.env.*` and `!.env.example`; debug leftovers (`console.log`, `debugger`, stray `print(`) in library or UI code; relative imports and links to files that do not exist, and source files imported nowhere (reported as "possibly unused"); in UI code, images without alt text; any personal names, emails, locations or AI attribution this file forbids. Read-only commands only (`git diff`, `git status`, `git log`, `git grep`, `git ls-files`). An agent without a shell uses its search tools and says what it could not check.
- Does not run builds, linters or tests (the lead did). Skips style points a formatter handles.
- Report: findings ranked most severe first, at most 10, under 15 lines of report text. Each has `path/to/file:line`, a one-sentence problem, why it matters (a concrete failure scenario), and a brief suggested fix (described, not a rewritten file). Each is labelled **Bug**, **Should fix** or **Consider**. Unsure findings are said to be unsure. If nothing significant is found, one line says so. Then the QA searches in one to three lines: what passed, and `file:line` for each problem; expected matches (such as a secret pattern written in this file) are kept apart.
- The lead checks every finding before acting: reviewer findings are not orders.

### Release checks
The version, changelog and tag come from the release pull request (T-148, README "Releases and auto-updates"): never bump a version or push a `v` tag by hand. Run these checks on its branch before the owner merges it.

Besides lint, tests and build: a secret scan of the repo and bundle; a packaged-app smoke test (`tauri build`, launch, run a job on the mock provider); idle RAM of the whole app under 200 MB private working set (raised to 200 MB by the owner on 2026-12-10, T-011; was 80 MB then 90 MB) with the window visible (`scripts/measure-ram.ps1` after `npm run tauri build`).

## Git workflow
- `main` plus feature branches (`feat/T-012-name`, `fix/T-013-name`); every change reaches `main` through a pull request on https://github.com/Oralino/Central-Hub (public).
- CI (`.github/workflows/ci.yml`, T-007) runs on every PR and push to `main`, in parallel jobs with a final `check` that must pass (T-174): frontend format check, lint, typecheck and build, `cargo fmt --check`, clippy with warnings as errors, `cargo test`. Merge only when CI is green (owner rule, 2026-12-09); a red build gets fixed on the PR branch first.
- Conventional Commits, one logical change per commit, message ends with the ticket ID: `feat: add Ollama adapter (T-004)`.
- Commit after a task's checks and review pass. Only the main session commits.
- Never commit secrets. Never push or force-push without asking the owner. Ask before committing if the tree has unrelated changes.
- No AI attribution anywhere.
