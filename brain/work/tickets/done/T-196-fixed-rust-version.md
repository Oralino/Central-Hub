# T-196: One fixed Rust version

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-27, **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
CI installed the newest stable Rust on each run. Rust 1.101 came out with a stricter clippy rule and failed pull request #173, while the same check passed on the PC with 1.100.

## Decision
`rust-toolchain.toml` in the repo root names the version (owner, 2026-12-27). rustup reads it on every PC, and CI and the release build run `rustup toolchain install`, which reads it too, so the number is in one place. Rejected: a version in each workflow (three places to keep the same), and always the newest (fails on days nobody changed anything). Updating is now a deliberate change of one number.

## Changes
`rust-toolchain.toml`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `README.md`, `CLAUDE.md`. Branch `feat/T-193-routers`, PR #173.

Merged in PR #173, kept in #176. Commits:
- `0b5338b` ci: use one fixed Rust version everywhere (T-196)

## Verification
- On the PC with 1.101.0 from the file: fmt, clippy and cargo test (1,275) pass; the dev app builds, starts and answers commands.
- Review (Gemini Hydrogen): no findings.
- CI: see the checks of PR #173. Not run: the release workflow, which only runs on a release.
