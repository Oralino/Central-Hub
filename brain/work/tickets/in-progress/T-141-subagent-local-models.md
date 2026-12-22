# T-141: Subagent local models: collapsible list, Central starts them

- **Type:** feature
- **Status:** in progress
- **Dates:** opened 2026-12-22
- **Branch:** `feat/T-141-subagent-local-models`

## Summary
Settings › Subagents loaded slowly, could not be collapsed, and listed no local model unless its server was running, so an agent could not use an unloaded Strata model.

## Cause
The model lists were read one after another and shown only when all had finished. Local models came only from running servers.

## Decision (owner, 2026-12-22, mockup `brain/design/mockups/subagents-local-models.html`)
- Each provider group loads by itself and collapses.
- Installed Strata and Ollama models are listed while not running (Ollama's `manifests` and `manifests-v2`).
- A subagent on an unloaded Strata model opens the Load card and waits. Per model, saved settings can load it without asking. Central never swaps a loaded model out.
- Central starts `ollama serve` itself, in a kill-on-close job, with a 32768 context unless `OLLAMA_CONTEXT_LENGTH` is set.

## Changes
`providers/strata_runtime.rs`, `providers/ollama_runtime.rs` (new), `subagents/catalog.rs`, `subagents/mod.rs`, `tools/updates.rs`, `SubagentsSettings.tsx`, `StrataLoadDialog.tsx`, `StrataLoadHost.tsx`, `App.tsx`. Saved load settings are in `strata-saved-loads.json` in the app data folder.

## Verification
Dev app over the debug port:
- The five groups load separately (Claude 5 ms, Antigravity 2.7 s first read, Codex 2 ms, Local 2.0 s, Paid API 1.9 s); collapse works with a real click.
- Unloaded Strata and Ollama models are listed.
- A Codex chat's Strata subagent opened the Load card; "Don't load" failed it and the parent was told why; Stop while waiting closed the card.
- Central started Ollama; it ended with the dev app. That run failed on a 4096 context; the fix (`OLLAMA_CONTEXT_LENGTH=32768`) was checked against `ollama serve` directly (`/api/ps` showed 32768), not by a second subagent run (the Gemini parent never called the tool).
- After the review fixes, the Load card opened again and "Don't load" failed the subagent.

Not tested: a real Strata load (card or saved settings; the PC had too little free memory), the Save and drop-down flow of the saved settings, an Ollama subagent finishing with an answer, the two follow-up guards (Ollama mid-update, failed model-list read), light theme, a narrow window.

Checks: format, typecheck, lint, `cargo fmt --check`, clippy clean; `cargo test` 1080 passed; frontend build passed.

Review: Gemini Hydrogen through Central; six findings, then two on the follow-up, all fixed.
