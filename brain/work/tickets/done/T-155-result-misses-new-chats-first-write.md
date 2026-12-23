# T-155: Result misses what a new chat writes in its first reply

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-23 · **Closed:** 2026-12-23
- **GitHub Issue:** -

## Summary
A new chat that created a file said "Nothing has changed since you opened this chat. 1 file was already uncommitted." Found while testing [T-140](T-140-antigravity-research-in-accept-edits.md).

## Cause
Overview's Result takes its starting point on the first read of a chat, and a new chat can be read only once it is listed, which can be after the write.

## Decision
Note the folder as a new chat's run starts and hand that to the chat once it has its id. Chats opened later keep counting from when they are first read.

## Changes
`chats/workspace_info.rs` (`begin`, `adopt`, `forget`), `chats/runs.rs`.

## Verification
A Rust test, and in the dev app a new Antigravity chat's first write shows in Result.

## Closed
Merged in [PR 145](https://github.com/Oralino/Central-Hub/pull/145). Commits:
- `782717c` fix: keep approval cards clear, call a step done only when it was, and count a new chat's first write (T-140, T-155)
