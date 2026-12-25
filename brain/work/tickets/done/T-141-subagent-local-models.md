# T-141: Subagent local models: collapsible list, Central starts them

- **Type:** feature
- **Status:** done
- **Dates:** opened 2026-12-22, closed 2026-12-22
- **Branch:** `feat/T-141-subagent-local-models`, PR https://github.com/Oralino/Central-Hub/pull/133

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

Second round, same day:
- Saved settings: Edit and Save wrote 32K; the drop-down switched between asking and loading; editing kept "Ask me every time".
- Light theme, and a 760x640 window with the groups collapsed, looked right; the Strata row did not overflow.
- An Ollama subagent (`llama3.1:8b`, server started by Central, 32768 context) finished and its answer reached the parent.
- Real Strata load with saved settings: no card, ready in 2 min 38 s, the subagent answered "OK". Real load from the card, with "Remember" ticked: saved, loaded, answered "OK". Parents were Gemini Hydrogen chats.
- Model-list read made to fail (temporary edit, reverted): the ask was declined, no subagent left waiting.
- Ollama mid-update: a temporary unit test held the update gate and `ensure_running` refused (not committed).

Not tested: the Strata row itself in a narrow window while expanded in a screenshot, a failing Strata load reopening the card with its reason.

The group headers were then changed to the `ListRow` component (UI rule: no hand-made buttons); collapsing, both themes and the load card were checked again. Screenshots: `brain/design/evidence/T-141-*.png`.

Checks: format, typecheck, lint, `cargo fmt --check`, clippy clean; `cargo test` 1080 passed; frontend build passed.

Review: Gemini Hydrogen through Central; six findings, then two on the follow-up, all fixed.

## Closed
Merged in [PR 133](https://github.com/Oralino/Central-Hub/pull/133). Commits:
- `18a69ac` feat: list and start local models for subagents, collapsible provider groups (T-141)
- `dbea3d2` fix: use ListRow for the subagent group headers, add screenshots (T-141)
