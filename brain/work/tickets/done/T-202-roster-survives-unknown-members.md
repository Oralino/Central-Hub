# T-202: The roster vanished after opening an older Central

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-28 · **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
After the merge of the API router (T-193) every roster of the owner was gone and only the built-in one was left.

## Cause
The dev build and the installed 0.1.15 share one data folder. A member "Central QA and Reviewer" was added in the dev build on the new provider `router`. At its next start (01:54:58) 0.1.15 didn't know that provider, called the whole `rosters.json` corrupt and set it aside as `rosters.json.1798440898980.bad`. Nothing was deleted: both rosters (9 and 6 members) are in that file.

## Decision
- Members, or whole rosters, that a version can't read are left out of the list, kept as they are and written back in their place with every save. The rest of the roster stays usable.
- When `rosters.json` is missing, the newest `.bad` copy is taken back if this version can read it. Only the newest, as older ones may hold rosters changed since. The `.bad` file stays.
- A file with a later format number is left alone and not saved over, instead of being set aside.
- A really corrupt file (broken JSON, values that aren't allowed) is set aside as before.
- Limits: 0.1.15 and older can't be changed and will set the file aside again each time they start while a roster has a `router` member; the next start of a fixed version takes it back. The UI doesn't say that members are hidden, only the log does.
- Not covered: an extra field on a member that can be read is still dropped at the next save, as before.
- `settings.json` has the same weakness: T-203.
- **Phone:** no new commands or screens.

## Changes
Branch `fix/T-202-roster-survives-unknown-members`, on top of T-201. `src-tauri/src/store/rosters_file.rs` (new), `store/mod.rs`, `store/tests.rs`.

Merged in PR #176. Commits:
- `62c535a` fix: keep roster members this version can't read and take back rosters set aside (T-202)

## Verification
- **App on the owner's real data (dev build of this branch, debug port):** before, `list_rosters` gave only "Default Team". The first start of the fixed build took the file back, byte for byte the same as the `.bad` copy. The Roster page shows both rosters, "Central QA and Reviewer" included.
- **Tests:** hidden members and rosters kept in place over a save, an id taken by a new member, a full roster, delete, restore from the newest copy only, a later format of another shape. Whole Rust suite: 1,307 passed, 0 failed, 14 ignored. `cargo fmt --check` and clippy clean.
- **Review (Sonnet 5.6 through the team, read only):** found that a new member could push out a hidden one with the same id, that a later format of another shape was set aside, and that restore ran when the file could not be looked at. All fixed; the follow-up was clean.
- **Not tested:** a real 0.1.15 started on the restored file, light theme, the packaged build. No frontend file changed, so the frontend checks were not run again.
