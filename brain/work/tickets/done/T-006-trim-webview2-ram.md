# T-006: Trim WebView2 memory

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-09 · **Closed:** 2026-12-09
- **GitHub Issue:** -

## Summary
T-001 measured 350 MB idle for the whole app (Rust process plus WebView2). The owner decided the RAM target counts the whole app and asked to trim WebView2.

## Cause
The 350 MB was the sum of working sets, which counts memory shared between WebView2's processes (DLLs, shared buffers) once per process. Private working set, the measure Task Manager's Processes tab uses, was 81 MB for the whole tree.

## Decision
- **Measure:** private working set of the whole process tree, averaged over 3 samples after 10 s idle, using `scripts/measure-ram.ps1`. Target: under 80 MB with the window visible.
- **Browser flags: tried, then removed at the owner's request.** Running the network service inside the browser process and turning off background networking, component updates, sync, crash reporting and pings saved about 12 MB (81 → 69 MB). The owner chose to keep all of those WebView2 features on, so `tauri.conf.json` keeps Tauri's default flags.
- **Memory target when minimized (kept):** `src-tauri/src/memory.rs` sets WebView2's memory usage target to low on minimize and normal on restore. Minimizing alone freed nothing. 79 → 66 MB minimized.
- Rejected: `--disable-gpu` (another −7 MB, but software rendering costs CPU and smoothness once logs and the task board scroll).

## Changes
`scripts/measure-ram.ps1` (new), `src-tauri/src/memory.rs` (new), `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml` (`webview2-com` 0.39 and `windows-core` 0.62, the versions Tauri already uses; no duplicates in Cargo.lock). Docs: REQUIREMENTS.md, ARCHITECTURE.md, CLAUDE.md. Branch `feat/T-001-scaffold`. Commits: `git log --grep=T-006`.

## Verification
| Build | Processes | Private | Working set |
|---|---|---|---|
| T-001 defaults | 7 | 81 MB | 354 MB |
| With the flag trim (removed), visible | 6 | 69 MB | 313 MB |
| With the flag trim (removed), minimized | 6 | 57 MB | 261 MB |
| **Final: default flags, visible** | 7 | 79 MB | 352 MB |
| **Final: default flags, minimized** | 7 | 66 MB | 301 MB |

The final visible figure is just under the 80 MB target; repeated runs of the same build ranged 79-81 MB, so there is almost no margin.

`cargo clippy --all-targets -- -D warnings` clean, `cargo fmt --check` clean, `cargo test` 3 passed, `npm run tauri build` passes. Window minimized and restored, then captured with PrintWindow: fully repainted.
