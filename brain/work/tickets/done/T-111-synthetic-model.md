# T-111: A stopped Claude Code chat shows `<synthetic>` as its model

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-15 · **Closed:** 2026-12-15
- **GitHub Issue:** -

## Summary
After a Claude Code reply is stopped and the chat is continued, the model picker and the quota callout show `<synthetic>` ("Keep going on <synthetic>") instead of the chat's model. Found while testing [T-110](T-110-send-while-working.md).

## Cause
When a session resumes after a killed turn, Claude Code writes a placeholder reply ("No response requested.") whose `message.model` is `<synthetic>`. `claude::read_transcript_inner` took the last assistant line's model as the chat's model. `stats.rs` already skipped `<synthetic>`; the transcript reader didn't.

## Decision
The transcript reader skips `<synthetic>` when it records the chat's model; the placeholder's text still shows (Claude Code also uses `<synthetic>` for API error replies the owner should see).

## Changes
- Merged in PR #104 (2026-12-15).
`src-tauri/src/chats/claude.rs` (model filter), `src-tauri/src/chats/tests.rs` (test). Branch `feat/T-110-send-while-working`. Not committed yet.

## Verification
Unit test `a_synthetic_placeholder_reply_is_not_the_chats_model`. Dev app: after a stopped reply and a new message in the same Claude Code chat, the quota callout read "Keep going on Haiku 5.5" (before: "Keep going on <synthetic>"). Reviewed with T-110 PR 1.
