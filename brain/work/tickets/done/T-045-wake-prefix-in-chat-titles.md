# T-045: Chat titles can start with a `<wake` system prefix

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-13
- **GitHub Issue:** -

## Summary
Found during T-021: a Claude Code chat whose first user line is a `<wake reason=…>` wrapper shows that wrapper as its title in the sidebar. `chats/claude.rs` skips the other wrapper lines (`WRAPPERS`: `<command-`, `<system-reminder`, `<task-notification`, …) but not this one.

## Decision
- Add `<wake ` (with the space, so a prompt that merely starts with `<wakeup` still counts) to `WRAPPERS`. A chat whose first line is a wake then takes its title from the next real prompt.

## Changes
Branch `fix/T-045-wake-chat-titles`.
- `src-tauri/src/chats/claude.rs`: `<wake ` in `WRAPPERS`.
- `src-tauri/src/chats/tests.rs`: `a_wake_wrapper_is_not_used_as_the_title`.

## Verification
- The new test fails without the change and passes with it; `cargo test chats::` otherwise unchanged (two archive tests fail on Linux, as on main).
- Not yet checked: the sidebar title of an affected chat on the owner's PC.
