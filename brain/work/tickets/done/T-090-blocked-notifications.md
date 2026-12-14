# T-090: Blocked status and Windows notifications

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
A task or job can be Blocked: it needs the user (a pending T-065 approval, a failure the agent cannot get past, or a later phase's review-round cap). It shows with an icon and the word "Blocked" (warning tone, never blue) on the task board, the Jobs screen and the chat list. A "Needs you" inbox lists everything Blocked or waiting, with a jump to it. Windows toasts tell the owner when something becomes Blocked, finishes or fails while the window is not focused; clicking one focuses the app on that item. Notifications can be switched on or off per kind.
Phase 1 of 5 of the roadmap prototype (T-090 to T-094, stacked local branches).

## Decision
- **Number:** renumbered before the first PR so it does not clash with tickets that landed in main meanwhile.
- **Design:** option B (native Windows toasts) on top of option A's inbox (earlier design notes, kept outside the repo). Option C (a pinned "waiting on you" lane with inline Approve) is left for later.
- **Toast sender:** `tauri-winrt-notification` directly, not `tauri-plugin-notification`, because the plugin has no click callback on desktop. The click handler focuses the window (`tray::show_main_window`) and emits the `notify-open` event.
- **Needs-you list is derived** from live state (Blocked jobs and tasks, pending approvals), not a separate store: Blocked is saved with the job snapshot, so it survives a restart.
- **Reusable setter:** `set_blocked` / `clear_blocked` on the job handle, used by the approval flow, a new `report_blocked` orchestrator tool and, in later phases, the 3-round review cap.
- **Restart:** the agent process is gone after a restart, so a Blocked job stays Blocked with its reason (and a note) until the owner cancels it or starts a new one.
- **Overlaps:** T-065 (approval broker: source of the Approval kind), T-043 (job snapshots), T-073 (background tasks, untouched).
- **Out of scope:** security hardening (set aside by the owner), a JS notification plugin, inline approve in the inbox.

## Changes
Branch `feat/T-090-blocked-notifications` (local, from main at 1d6f48a). Two feature commits: backend (`orchestrator/blocked.rs`, `notify/`, history, settings, `report_blocked` tool) and frontend (`src/needsyou/`, Blocked in jobs/chats/StatusDot, Settings > Notifications). Screenshots: `brain/work/tickets/shots/T-090/`.

## Verification
- Local CI: format check, lint, typecheck, build, `cargo fmt --check`, clippy with `-D warnings` and `cargo test` (513 passed, 12 ignored) all pass.
- Rendered in the browser dev mock (needs-you, jobs, settings screenshots).
- Not checked on a real desktop: a real Windows toast and its click (needs a running Tauri app).
