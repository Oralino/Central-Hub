# T-198: Newly added providers said "limit reached"

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-28, **Closed:** -
- **GitHub Issue:** -

## Summary
Right after connecting, all models of Google, Hugging Face, Ollama Cloud and Mistral showed "Out of quota" with a time they'd be back, though none had been used.

## Cause
- **Google:** the check asks the best models first (T-197). Those aren't in the free plan, and a limit met by the test messages rested the whole key instead of the models asked.
- **The others** answered 402: they want a card, credit or a subscription. Central treated 402 like a used-up quota that comes back in an hour.

## Decision
- A 429 in a check rests, and teaches the limit of, only the model asked. The key counts as working, unless all of the provider's models were asked and none had quota.
- 402 is its own state, "Needs credit or a paid plan.", without a time. It is asked again after an hour or by Check. Such a provider isn't counted among the tokens left.
- Ollama Cloud is no longer marked as having a free tier: it asks for credit or a subscription for every model tried.

## Changes
`routing/route.rs`, `health.rs`, `commands.rs`, `relay.rs`, `answers.rs`, `catalog.json`. Branch `feat/T-193-routers`, PR #173.

## Verification
- Dev app with the owner's keys: Check gives Google "working" with 25 of 27 models usable and Neon and Carbon "Not in this plan"; the other three say they need credit. Asked without Central, those three answered 402 too.
- Test `a_check_rests_only_the_models_it_asked_and_names_a_missing_credit`.
- cargo test (1,289), clippy, fmt, npm test. Review (Gemini Hydrogen) and a follow-up: an unpaid key could hide a second one that only waits, and a provider with paid and free models could be rested as a whole; both fixed, with tests.
