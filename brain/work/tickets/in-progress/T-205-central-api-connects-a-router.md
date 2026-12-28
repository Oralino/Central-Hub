# T-205: Central API connects your own router

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-28 · **Closed:** -
- **GitHub Issue:** -

## Summary
Central's own router over 21 providers (T-193 to T-201) was slow and unreliable on free models. The owner chose the simplest replacement (2026-12-28): connect a FreeLLMAPI or OmniRoute you already run, and use it as "Central API".

## Decision
- Revert pull request #173, which was never released. Kept from it: plain chats without the rule files (T-194) and the fixed Rust version (T-196). Kept from #175: the roster fix (T-202). Dropped: T-193, T-195, T-197 to T-201, and the unfinished T-204. Their tickets stay in the git history.
- The FreeLLMAPI connection from before (T-016, T-033, T-034) becomes "Central API", with a choice of router, an address and a key. Both routers offer an OpenAI and an Anthropic address and a model called `auto`.
- The mockup comes first; nothing of the new screen is built before the owner approves it.

## Changes
Branch `feat/T-205-central-api-connects-a-router`.

## Verification
TBD
