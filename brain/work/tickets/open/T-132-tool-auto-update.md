# T-132: Update the CLI tools automatically

- **Type:** feature
- **Status:** open
- **Opened:** 2026-12-21 · **Closed:** -
- **GitHub Issue:** -

## Summary
Central updates the CLIs it drives when a new version is out (owner, 2026-12-21). This replaces T-116's rule that every installer run needs a click, for updates only; first installs still ask.

## Decision
Proposed, waiting for the owner's approval of the [mockup](../../../design/mockups/tool-auto-update-proposal.html):
- A switch in Settings > Tools, on by default. Checks at launch and every 6 hours.
- Each tool's own updater, with fixed arguments: `claude update`, `codex update`, `agy update`, and `winget upgrade` for Ollama. Strata has none.
- A tool is updated only while no chat, job or helper in Central uses it, and no new run of it starts during the update.
- After an update the version is read again, and the model lists (T-131) are refreshed.
- A failure is shown on the tool's row and tried again at the next check, never in a loop.

Facts found on 2026-12-21: Codex was 0.177.4 with 0.179.0 out; Ollama 0.40.17 with 0.40.25 out. Central turns off agy's own updater (T-123, a console window flashed), so an owner who only uses agy through Central never gets updates.

To settle while building: whether `agy update` flashes the T-123 window, and whether updating Ollama unloads a running model.

## Changes
TBD

## Verification
TBD
