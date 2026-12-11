# T-044: Bring the status docs up to date

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-11 · **Closed:** -
- **GitHub Issue:** -

## Summary
Agents read CLAUDE.md and TASKS.md first, and both described a project that no longer exists: CLAUDE.md said "No real provider or job logic yet", and TASKS.md listed T-021 as waiting for the owner although PRs #16 and #17 merged it.

## Decision
- CLAUDE.md: the status line says what works now and points to TASKS.md for open work, so it doesn't go stale with each ticket.
- T-021 closed (done folder, DONE.md entry with PRs #16 and #17, screenshots moved to `tickets/shots/T-021/` like the newer tickets). Its unfinished plan step 3, the `<wake` prefix in chat titles, became its own bug ticket, T-045.
- README: features for local and API model chats, the This computer card, Strata start and stop, the OpenAI API key, and themes.
- Rejected: rewriting ARCHITECTURE.md's RAM history; it's dated and still true for those measurements. A new RAM measurement is its own task.

## Changes
- `CLAUDE.md`, `README.md`, `brain/work/TASKS.md`, `brain/work/DONE.md`, `brain/work/tickets/done/T-021-telemetry-design-system.md` (moved), `brain/work/tickets/shots/T-021/` (moved), `brain/work/tickets/open/T-045-wake-prefix-in-chat-titles.md` (new).

## Verification
- Links in TASKS.md and DONE.md point at existing files; no other file referenced the moved screenshots.
