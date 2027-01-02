# T-232: Show which local model is loaded

- **Type:** feature
- **Status:** in progress
- **Opened:** 2027-01-02 · **Closed:** -
- **GitHub Issue:** -

## Summary
It is hard to tell whether an Ollama or Strata model is loaded when a subagent uses it. The "This computer" card follows only the model picked for the chat itself, so a local model that a subagent loaded shows nowhere, and the Team list says "Spawning" or "Working" while it loads.

## Decision
- **Where:** a button in the side panel's rail, under Browser and a hairline. Its label is the state itself (No model, Loading, Unloading, In use, Loaded, Needs you, Failed), so it reads without a click. A click opens a pop-up with every local model: memory, context, who uses it, when it unloads, and Unload. Owner, 2027-01-02, from the mockups `local-model-rail-window.png` and `local-model-rail-states.png`.
- **Rejected:** a section at the bottom of the left sidebar (`local-model-sidebar-*.png`). It shows the model's name on every screen but takes height from Projects; the owner asked for the rail.
- **Two models:** the button shows the most important state, in the order Needs you, Failed, Loading, Unloading, In use, Loaded.
- **One list in the core:** `local_models` joins Ollama's `/api/ps`, Strata's runs and the running chats, subagents, build jobs and handoff writer. The button, the pop-up and the Team list read the same answer.
- **Ollama's loading is worked out:** Ollama doesn't report it. A model that something uses but that isn't in memory counts as loading, unless it was already seen loaded for that same user.
- **Unload is safe:** `unload_local_model` refuses while anything uses the model. A model started in the Strata app is never stopped from here.
- **Team list:** a live subagent whose model loads says "Loading its model".
- **Phone:** both commands are allowed (the phone could already load and unload local models). The rail doesn't exist on the phone, so the phone gets no new screen.

## Changes
Branch `feat/T-230-local-model-status` (named before T-230 turned out to be taken by Grok).

## Verification
TBD
