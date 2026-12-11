# T-039: "This computer" memory card beside the chat

- **Type:** feature
- **Status:** open
- **Opened:** 2026-12-11 · **Closed:** -
- **GitHub Issue:** -

## Summary
The owner asked for something like Strata's "This computer" window near the chat: the GPU name, graphics memory and RAM free right now as bars, and what the picked local model needs. It shows in the context panel beside the chat when a Local · API model is picked, and it's most useful next to T-038's Start button. Mockup: `this_computer_panel_mockup` (waiting for owner approval).

## Decision (proposed)
- **Where:** a card at the top of the right-hand context panel (`ContextPanel`, static today). Shown for Local · API models only; Claude Code and Antigravity run elsewhere.
- **Data:**
  - Graphics memory: `nvidia-smi --query-gpu=name,memory.total,memory.used --format=csv,noheader,nounits`, run through `process::start` with a short timeout. Without NVIDIA, a DXGI query, or the card says the GPU isn't readable.
  - RAM: `GlobalMemoryStatusEx`.
  - Refresh every 2 s, only while the card is visible.
- **Model needs:** for Strata, from `strata models inspect` (its estimate, as in Strata's window); for Ollama, the model file size from `/api/tags` as a rough lower bound, labelled "about". The bar marks the need, and the text warns when it doesn't fit in what's free.
- **Cost:** no polling while hidden; the idle RAM limit (200 MB) still applies.

## Changes
- Planned: a small `system` module in `src-tauri/src/` (GPU and RAM reader), a Tauri command, `src/components/ContextPanel.tsx`, `DESIGN.md`.

## Verification
- Planned: parser tests on `nvidia-smi` output; numbers compared with Task Manager on this PC; no polling once hidden.
