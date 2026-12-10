# T-012: Agent roster editor and app settings store

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-10 · **Closed:** 2026-12-10
- **GitHub Issue:** -

Built by an Antigravity agent swarm on 2026-12-10 (phases 1-2), reviewed in its phase 3; finished in Claude Code after Antigravity's usage ran out. Siblings: T-012 to T-017.

## Summary
Owner-editable rosters (Assistant orchestrator row plus workers by provider, model, effort, harness, count) saved as presets, and app settings (theme, optional per-job cost and token limits). Store in `src-tauri/src/store/`, UI in `src/roster/` and `src/settings/`. FreeLLMAPI added to the lineup at the owner's request.

## Decision
Rosters and settings are JSON files in the app data folder with atomic writes and secret rejection; built-in presets are read-only. API keys never enter the store: Settings writes them to Windows Credential Manager (T-016). The Start job dialog reads saved rosters (Assistant row becomes the orchestrator, a row with count N becomes N workers).

## Changes
Merged into `main` via [PR #8](https://github.com/Oralino/Central-Hub/pull/8) (`9a1d05c`, branch `feat/T-012-mvp-features`), with follow-up robustness fixes in T-018 and T-019:
- `6fd21dc` wip: checkpoint MVP features before review fixes (T-012)
- `0c33939` fix: harden worktree sandbox, provider HTTP and job lifecycle (T-012)
- `d239303` fix: match Usage and Jobs UI types to the Rust payloads (T-012)
- `5a36699` feat: run real workers in build jobs and enforce usage limits (T-012)
- `ca44176` docs: add tickets for the MVP features (T-012)
- `247d7d7` feat: worker permission setting and no hub-imposed output or turn caps (T-012)
- `f737d31` fix: workspace, sandbox, Strata, settings and limit robustness (T-012)
- `58d794c` fix: job view state, async guards, accessibility, cancel hooks, store robustness and Ollama context window (T-018)
- `40db73f` fix: accept uncanonicalized worktree root prefix in sandbox absolute paths (T-012)

## Verification
- CI green on PR #8 (`9a1d05c`) and PR #10 (`d60bcc6`): `193 cargo tests` passing (3 ignored), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `npm run typecheck`, `npm run build`.
- Release checks on `main`: `npm run tauri build` built `src-tauri/target/release/central-hub.exe` and `Central Hub_0.1.0_x64-setup.exe` (2.76 MiB); `scripts/measure-ram.ps1` launched the packaged exe cleanly at `96.8 MB` PrivateWS (7 processes, under the 200 MB target); repo and `dist/` secret/attribution scan clean.
- Manual owner verification remaining: live end-to-end build job per external provider (Anthropic API, Claude Code, Antigravity, Ollama, Strata).
