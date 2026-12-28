# T-197: Connecting NVIDIA NIM looked broken

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-27, **Closed:** -
- **GitHub Issue:** -

## Summary
A good NVIDIA key was saved as "unchecked" with "HTTPS response failed: OS Error 12002 (FormatMessageW() returned error 317)".

## Cause
The check sent its test message to the first models of the provider's list. NVIDIA's is in the alphabet's order and begins with a retired model (`starcoder2-15b`, 404) and a classifier (`gliner2-pii`). The first timeout ended the check, and Windows has no text for its own HTTP error codes.

## Decision
- The test goes to the models with the best public quality first. The first has 8 seconds, then up to four others are asked at once; the first answer decides. Rejected: all five at once from the start, as each test counts against small daily limits; and trusting the model list, which NVIDIA gives without any key.
- 404 and 410 mean the model is gone and say nothing about the key, so a wrong key (403 from the other models) is refused instead of saved.
- A second 403 refuses the key, whatever the others did; one can be a model the plan doesn't have.
- **Silent models in a row:** asked directly, five of ten NVIDIA models said nothing for 40 s, two gave 404, three answered. When a model is silent, its provider's models that never answered come last for that request, so the wait isn't paid again and again.
- WinHTTP's errors are told in words ("It didn't answer in time.").
- Code completion, classifiers, picture and translation models of NVIDIA's list are left out.

## Changes
`routing/commands.rs` (`test_message`, `probe_order`), `routing/relay.rs` (the order after a silent model), `routing/health.rs`, `routing/score.rs`, `routing/route.rs`, `providers/mod.rs`. Branch `feat/T-193-routers`, PR #173.

## Verification
- Dev app with the owner's NVIDIA key: Check gave "working", where it had timed out. A plain chat on `qwen/qwen4-35b-a3b` answered; so did one on Central API, after a silent NVIDIA model. Two chats on `kimi-k3.1-pro` and `glm-5.3-flash` got no answer in over 40 s, nor did those models when asked without Central.
- Test `one_dead_model_does_not_decide_about_a_key`: a silent and a retired model first, a wrong key refused.
- Test `after_a_silent_model_its_providers_untried_ones_come_last`, with a second key.
- cargo test, clippy, fmt. Review (Gemini Hydrogen) and a follow-up: a wrong key could still be saved when another model timed out, and a second key wasn't put back; both fixed.
- Not tested: a wrong key on the real NVIDIA.
