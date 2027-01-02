# T-233: Switching models can unload an Ollama model a subagent uses

- **Type:** bug
- **Status:** open
- **Opened:** 2027-01-02 · **Closed:** -
- **GitHub Issue:** -

## Summary
Loading or switching to another local model unloads the other Ollama models that nothing uses. A model that a subagent runs on counts as unused, so it can be unloaded in the middle of the subagent's work. Ollama loads it again on the next request, so the subagent gets slower rather than failing. Found by reading the code during T-232, not seen live.

## Cause
`system::ollama_models_in_use` counts chat replies, build jobs and the handoff writer, but not subagents.

## Decision
TBD. `local_models::all_users` (T-232) already lists everything that uses a local model, subagents included, so `ollama_models_in_use` could read from it.

## Changes
-

## Verification
-
