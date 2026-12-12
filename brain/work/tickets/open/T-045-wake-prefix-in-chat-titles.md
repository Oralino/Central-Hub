# T-045: Chat titles can start with a `<wake` system prefix

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-11 · **Closed:** -
- **GitHub Issue:** -

## Summary
Found during T-021: a Claude Code chat whose first user line is a `<wake reason=…>` wrapper shows that wrapper as its title in the sidebar. `chats/claude.rs` skips the other wrapper lines (`WRAPPERS`: `<command-`, `<system-reminder`, `<task-notification`, …) but not this one.

## Decision
- Planned: add `<wake` to `WRAPPERS`, with a fixture test in `chats/tests.rs`.

## Changes
-

## Verification
- Planned: `cargo test chats::`, and the sidebar title of an affected chat on the owner's PC.
