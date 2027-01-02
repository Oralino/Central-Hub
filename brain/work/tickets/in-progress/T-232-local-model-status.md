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
- Core: `src-tauri/src/local_models.rs` (new), `providers/ollama.rs`, `providers/strata_runtime.rs`, `chats/runs.rs`, `subagents/mod.rs`, `phone/policy.rs`, `lib.rs`, `usage/quota.rs`.
- UI: `src/localmodels/` (new), `src/ui/Rail.tsx` (`name`, `tone`, `mark`), `src/components/PanelRail.tsx`, `src/components/SubagentList.tsx`.
- Tests: `tests/localmodels/format.test.ts`, and tests in `local_models.rs` and `ollama.rs`.
- Docs: DESIGN.md, COMPONENTS.md, ARCHITECTURE.md. Mockups: `local-model-*.html` and `.png`.
- Written by the lead (core, Team list), Gemini Coder (button, pop-up, store) and Local light coder (wording and its tests, docs).
- Branch `feat/T-230-local-model-status` (named before T-230 turned out to be taken by Grok).

## Verification
Pictures: [T-232-states.png](../img/T-232-states.png).

Dev app, with real models:
- A Claude chat started a Strata subagent: the button said Loading for 40 s (also from another chat), then In use, and the Team list said "Loading its model", then "Working". Unload during that was refused. Then Loaded with its unload time.
- A plain chat on llama3.1:8b beside Strata: Loading (68 s, memory was nearly full), In use, then in use by the handoff writer, then Loaded.
- Unload of both from the pop-up: Unloading, then No model. A load of a model that doesn't exist: Failed with Ollama's words; closing the pop-up hid it.
- Pop-up: Escape, an outside click and the button close it; focus goes back to the button, and to the pop-up when Unload disappears.
- Restart with a model already loaded: shown as Loaded. One start of the dev app showed a blank page without an error; a reload and the next start were fine, and it didn't come back.
- Windows of 1000 x 640 and 1000 x 420, and the light theme.
- `cdp.mjs align` on the pop-up, rail and Team list: 0 off. The one "check" (a logo beside a block of text, 1.6 px) is meant.
- Browser mock only: Needs you, a model started in Strata, a long name, and no button when neither tool is installed.

Checks: clippy, cargo fmt, cargo test, lint, format, node tests, typecheck and build.

Review (Gemini Hydrogen): three real findings, all fixed: a failed Ollama load could show again after the model had loaded in between, and a build job or handoff kept showing Failed while it tried again. The check of those fixes also showed that a build job's lead did not count as using its model, so Unload could have stopped it. Accepted: a chat that starts in the moment between the check and Ollama's unload; Ollama then loads the model again.

Not tested live: a subagent on Ollama (no such member in the team), a build job on a local model (lead or worker; unit tests only), and a real Needs you wait (the saved settings load by themselves).
