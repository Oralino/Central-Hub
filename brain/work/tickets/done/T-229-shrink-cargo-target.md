# T-229: Shrink Cargo target folder and stop debug build bloat

- **Type:** change
- **Status:** done
- **Opened:** 2027-01-01 · **Closed:** 2027-01-01
- **GitHub Issue:** -

## Summary
`src-tauri/target` grew to 59.4 GB in five days (32.2 GB in `target/debug/build/central-hub` across 133 hash folders, 17.5 GB in `target/debug/incremental` across 83 `central_hub_lib-*` folders, plus 2.2 GB of orphaned `.tmp*.temp-archive/tmp.a` files).

## Cause
1. `src-tauri/Cargo.toml` kept the Tauri 2 template default `crate-type = ["staticlib", "cdylib", "rlib"]`. `staticlib` and `cdylib` are only needed for native iOS/Android builds; on Windows desktop `main.rs` only links `rlib`, while `staticlib` packed the crate and all transitive dependencies with debug symbols into a ~1.4 GB `central_hub_lib.lib` on every build hash.
2. Frequent release version bumps (`0.1.13` to `0.1.19`) and dependency changes generated new Cargo metadata hashes without garbage-collecting previous build and incremental folders.
3. Default `[profile.dev]` emitted full debug info for both the crate and all dependencies.

## Decision
- Switch `[lib]` `crate-type` in `src-tauri/Cargo.toml` to `["rlib"]`. The mobile web app (`phone.html` / `src/phone/`) is served over HTTP by the desktop binary and is unaffected.
- Add `[profile.dev] debug = "line-tables-only"` and `[profile.dev.package."*"] debug = false` to keep dev artifacts small while retaining `file:line` stack traces.
- Phone decision: no new desktop command or UI; no change to `src-tauri/src/phone/policy.rs` or `src/phone/`.

## Changes
- `src-tauri/Cargo.toml`
- Branch: `fix/T-229-shrink-cargo-target`

## Verification
- `cargo clean` in `src-tauri/`: removed 26,411 files (59.2 GiB).
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` in `src-tauri/`: all passed (1,304 passed, 0 failed, 14 ignored).
- Dev app (`npm run dev:debug`): built in 2.44s and launched; `node scripts/cdp/cdp.mjs eval` confirmed `document.title === "Central"` and `inv("phone_status")` responded cleanly; stopped with `npm run dev:debug:stop`.
- Target size after `clippy` + `test` + `dev:debug`: **3.44 GB** total (down from 59.39 GB), 0 `central_hub_lib.lib`/`.dll` files, `libcentral_hub_lib.rlib` 207.2 MB (down from 768.2 MB), `central_hub.pdb` 95.1 MB (down from 295.9 MB).
- Reviewer (`codex-qa-2` on Gemini Hydrogen): no findings; QA searches passed.
- Not run: `npm run tauri build` (`[profile.release]` untouched), frontend checks (no frontend files changed).
