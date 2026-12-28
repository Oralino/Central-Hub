# T-158: Remove the middle dot from the rest of the app

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-24 · **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
The owner doesn't want the middle dot (U+00B7) as a separator anywhere in the app. The rule is in [UI-RULES.md](../../../design/UI-RULES.md), Copy. T-157 cleaned `src/usage` and `src/home`, T-159 `src/extensions`, T-160 `src/roster` and `src/strata`; about 240 uses remain in `src`, most in ChatView, SettingsView, AgentModal, ProjectsTree and SubagentParts. Some are code comments, which may stay. The Rust core also builds such text for the UI in `chats/mod.rs` (context reset, model switch), `subagents/mod.rs` and `subagents/quota.rs`.

## Decision
Replace each by meaning (comma, brackets, colon, a sentence or a new line), not with one find and replace. First check that no code splits text on the dot. Update the tests that expect it (`tests/chats`, `tests/lib`, `tests/roster`, `tests/settings`) and DESIGN.md's examples. When done, widen the ESLint rule from those folders to all of `src`.

## Changes
Branch `fix/T-137-open-tickets`, PR #177 (`cf1332c`, `32fe489`).
- `eslint.config.js`: widened the middle-dot `no-restricted-syntax` rule to all of `src/**/*.{ts,tsx}` and added `TemplateElement[value.cooked=/\u00b7/]`.
- `src/`: removed every user-visible middle dot across `approvals/`, `chats/`, `components/`, `files/`, `lib/`, `settings/`, and `ui/`.
- `src-tauri/src/`: removed middle dots from UI-facing text in `chats/mod.rs`, `subagents/mod.rs`, `subagents/quota.rs`, `browser/devtools.js`, `browser/scripts.rs`, and tests (`approvals`, `chats`, `subagents`).
- `tests/` (`chats/foldSections`, `chats/replyGroups`, `lib/format`, `settings/toolUpdate`) and `brain/design/` (`DESIGN.md`, `COMPONENTS.md`, `UI-RULES.md`).

## Verification
- Automated checks: `npm run lint` (ESLint middle-dot rule over all `src/`), `npm run format:check`, `npm run typecheck`, `npm test` (240 passed), `npm run build`, `cargo test` (1214 passed), plus raw grep over `src/` and `src-tauri/src/` (0 non-comment matches).
- Dev app (`npm run dev:debug` + `cdp.mjs`): scanned `document.body.innerText` for U+00B7 across Home, Needs you, Jobs, Roster, Extensions, Usage, every Settings section (General, Themes/Appearance, Rules, Build-job workers, Job limits, Model switching, Providers, Tools, Phones), and an open switched chat with switch marker and Rules row — 0 matches; visually checked screenshots of Home, Settings, Needs you, Jobs, and Chat in dark/custom theme, light theme, and narrow window (680x800, zero horizontal overflow).
- Independent review (`codex-qa-2` on Gemini Hydrogen, Pass 2a + 2b): no findings; QA searches clean.
