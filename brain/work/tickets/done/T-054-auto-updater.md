# T-054: Auto-updater via GitHub Releases

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -
- **PR:** #33 (`0374a8a`, merged `30caeb1`)

## Summary
Add an automatic updater so Central Hub checks GitHub Releases on startup and periodically, downloads and verifies signed NSIS updates in the background, and lets users restart to install without interrupting running chats or build jobs.

## Decision
Owner decisions (2026-12-12):
1. **Update flow:** Check automatically on startup (after a short delay) and every 4 hours when enabled (`autoCheckUpdates`, default `true`), download and verify the signed NSIS installer in the background, then surface a "Restart to update" prompt (sidebar footer card, one-shot toast, and Settings > General Updates card). Installing while build jobs or chats are active asks for confirmation first.
2. **Signing & release pipeline:** Use `tauri-plugin-updater` driven from Rust (`src-tauri/src/updater.rs`) with an Ed25519 keypair (public key in `tauri.conf.json`, private key stored outside the repo / in GitHub Actions secret `TAURI_SIGNING_PRIVATE_KEY`). Keep `createUpdaterArtifacts: false` in `tauri.conf.json` so unsigned local `npm run tauri build` keeps working, and enable it in `src-tauri/tauri.release.conf.json` used by `.github/workflows/release.yml` on `v*` tags.
3. **Channel:** Track standard GitHub Releases via `https://github.com/Oralino/Central-Hub/releases/latest/download/latest.json` (no GitHub API rate limits).
4. **Tray safety:** Bypass `close_to_tray` via an atomic flag when an update install begins so the NSIS passive installer can close and replace `central-hub.exe` cleanly.

## Changes
- Branch: `feat/T-054-auto-updater`
- `src-tauri/Cargo.toml` & `src-tauri/Cargo.lock`: added `tauri-plugin-updater = "2"`.
- `src-tauri/tauri.conf.json` & `src-tauri/tauri.release.conf.json` (new): configured `plugins.updater` with Ed25519 `pubkey`, `https://github.com/Oralino/Central-Hub/releases/latest/download/latest.json`, and `windows.installMode: "passive"`; kept `bundle.createUpdaterArtifacts: false` for unsigned local builds and enabled it in `tauri.release.conf.json` for signed release builds.
- `src-tauri/src/store/model.rs`, `mod.rs`, `tests.rs`: added `AutoCheckUpdates(pub bool)` (defaults `true` for new and legacy `settings.json`) and unit test `auto_check_updates_defaults_true_and_roundtrips`.
- `src-tauri/src/tray.rs`: added atomic `set_allow_exit_for_update` bypass in `on_close_requested` so `close_to_tray` never blocks NSIS update installation.
- `src-tauri/src/chats/runs.rs` & `src-tauri/src/orchestrator/engine.rs`: added `ChatRuns::active_run_count` and `OrchestratorState::active_job_count`.
- `src-tauri/src/updater.rs` (new) & `src-tauri/src/lib.rs`: added `UpdaterState`, 10 s startup / 4 h periodic background check + verified download loop, `updater-status` event emission, `get_updater_state`, `check_for_update`, `get_active_work_counts`, `install_update`, and 6 Rust unit tests.
- `src/updater/{api.ts, client.ts, devMock.ts, useUpdater.ts}` (new): typed IPC client, browser dev mock, and `useUpdater` hook with one-shot ready toast and active-work restart confirmation.
- `src/settings/{api.ts, devMock.ts, SettingsView.tsx}`, `src/components/Sidebar.tsx`, `src/App.tsx`: added `autoCheckUpdates` toggle + Version/Updates card in **Settings > General**, dismissible sidebar footer **Update ready** banner above Settings, and active-work `ConfirmDialog`.
- `.github/workflows/release.yml` (new), `README.md`, `brain/engineering/ARCHITECTURE.md`: added signed Windows GitHub Actions release workflow (`tauri-apps/tauri-action@v0` with `includeUpdaterJson: true` and tag/version consistency verification) and documented the release process.

## Verification
- Rust (`src-tauri/`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (332 passed, 0 failed, 5 ignored).
- Frontend: `npm run format:check`, `npm run lint`, `npm run typecheck`, `npm run build` (all exit `0`).
- Release bundles: verified unsigned local `npm run tauri build` (`Central Hub_0.1.0_x64-setup.exe`, 4.33 MiB) and signed release build with `--config src-tauri/tauri.release.conf.json` (`Central Hub_0.1.0_x64-setup.exe` + `Central Hub_0.1.0_x64-setup.exe.sig`, 440 B).
- Review & QA: `code-reviewer` (5 findings, all verified and fixed) and `qa-checker` (0 secrets, 0 UI-rule violations, 0 debug leftovers; 1 `release.yml` hardening finding fixed).
- GitHub Actions CI (`check` on PR #33): passed (`4m27s`).
