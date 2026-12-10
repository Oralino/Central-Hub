# T-018: MVP robustness, accessibility and Ollama context window (review findings 11-18)

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-10 · **Closed:** 2026-12-10
- **GitHub Issue:** -

## Summary
Findings 11-18 from the MVP reviews (T-012 to T-017): UI state lost when leaving Jobs, async races, accessibility gaps, cancel hooks piling up in long tool loops, settings from a newer version quarantined, a weak roster secret check, no way to set Ollama's context window, and an unused chat job card.

## Cause
- 11: `App.tsx` unmounted `JobsView`, dropping its logs and live listener, so the sidebar running count froze; settings were refetched on every view change.
- 12: loads in Usage, Settings and Roster had no "newest request wins" or unmount guard; `listen()` promises in Jobs and ProjectsTree had no `.catch`.
- 13: a `<button>` inside a `role="button"` agent card; unlabeled key input; dialogs without focus trap/return or `role="alert"`; row menu without `aria-haspopup`/`aria-expanded`; spinners ignored reduced motion.
- 14: `post_json`/`post_stream` (`raw_models.rs`) and `run_command` (`sandbox.rs`) registered a cancel hook per request/command on the worker token and never removed it.
- 15: `deny_unknown_fields` on settings and roster structs made a newer build's file fail to parse and be moved to `*.bad`, and each quarantine overwrote the last `.bad`.
- 16: the secret check only looked at whole-value prefixes of role/name/model.
- 17: Ollama's OpenAI-compatible `/v1` endpoint ignores `num_ctx` (checked against Ollama 0.40.19: a `/v1` request with `options.num_ctx: 12288` loaded the model at 131072; native `/api/chat` loaded it at 12288).

## Decision
- 11: keep `JobsView` mounted and hidden (`display: contents`/`hidden`) instead of lifting its state into a store: smallest change, keeps the listener alive. Settings load once and again on each visit to Jobs (limits).
- 12: small `useLatestRequest` hook (request id + unmount) shared by the three views.
- 13: `useDialogFocus` hook (Tab cycle, Escape, focus back to the opener read during render, since `autoFocus` moves focus before effects run). Dialog and menu shadows set to DESIGN.md's 0.12.
- 14: `CancelToken::register_scoped` returns a `CancelGuard` that removes its hook on drop; `register` keeps permanent hooks (child tokens, provider cancels).
- 15: unknown fields are ignored on load and never written back (serialization writes only known fields, so stray secrets still can't reach disk). Trade-off: an older build drops a newer build's extra keys on its next save. Quarantined files are named `<name>.<unix ms>.bad`; the newest 5 are kept. Rejected: a version field and migration (more code than the problem needs now).
- 16: words split on spaces and punctuation; known key prefixes (only on words of 16+ chars, to spare names like "sk-learn"), AWS ids, JWTs, 32+ hex runs, long mixed-case runs; also ids. Run on save only, so a stricter rule never quarantines an existing `rosters.json` (code-reviewer finding).
- 17: optional setting `ollamaContextTokens` (Settings > Build-job workers; off by default = Ollama's own default, per the owner's "everything a setting, off by default"). When set, hub tool-loop workers on Ollama use native `/api/chat` with `options.num_ctx`; request/response are mapped to and from the chat-completions shape. Claude Code on Ollama (Harness A) is not affected.
- 18: `ChatJobCard.tsx` kept, not wired: DESIGN.md shows it when the assistant starts a job from chat, which needs the LLM orchestrator task. Deferred there.
- Not done here: git timeout in a Job Object plus `merge --abort` (own ticket, T-019); UsageView's hard-coded quota labels and RosterView marking providers available when status fails (small, left for T-017 polish).

## Changes
Branch `feat/T-012-mvp-features`. Rust: `harness/cancel.rs`, `harness/raw_models.rs`, `harness/sandbox.rs`, `orchestrator/launchers.rs`, `lib.rs`, `store/{io,mod,model,tests}.rs`. UI: `App.tsx`, `components/useLatestRequest.ts`, `components/useDialogFocus.ts`, `jobs/JobsView.tsx`, `jobs/ChatJobCard.tsx`, `chats/ProjectsTree.tsx`, `roster/{RosterView,AgentModal,SavePresetDialog}.tsx`, `settings/{SettingsView.tsx,api.ts,devMock.ts}`, `usage/UsageView.tsx`. Commits: `58d794c` fix: job view state, async guards, accessibility, cancel hooks, store robustness and Ollama context window (T-018); `088eb36` docs: add tickets for review findings 11-18 and the git timeout follow-up (T-018).

## Verification
- `cargo test` 191 passed (3 ignored), new tests for scoped hooks, unknown fields, `.bad` naming and pruning, secret shapes and real model names, Ollama body/reply mapping; clippy `-D warnings` and `cargo fmt --check` clean; `npm run typecheck` and `npm run build` clean.
- code-reviewer on the Rust diff: no cancel bugs; secret-check load quarantine, punctuation splitting, hex keys, false positives, `.bad` pile-up and `_raw` arguments fixed after review.
- Owner approved the Settings > Build-job workers > Ollama context window control from a screenshot (2026-12-10).
- Browser preview (dev mocks): sidebar running count shown before Jobs is opened; Jobs log kept after switching tabs; no nested buttons; agent filter toggles `aria-pressed`; Add agent dialog traps Tab, closes on Escape and returns focus; row menu has `aria-haspopup`; new Settings control saves.
