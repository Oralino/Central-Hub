# T-039: "This computer" memory card beside the chat

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
The owner asked for something like Strata's "This computer" window near the chat: the GPU name, graphics memory and RAM free right now as bars, and what the picked local model needs. It shows in the context panel beside the chat when a Local · API model is picked, and it's most useful next to T-038's Start button. Mockup: `this_computer_panel_mockup`, saved as [shots/T-038-039/t039-this-computer-mockup.png](../shots/T-038-039/t039-this-computer-mockup.png) (the owner asked for it to be built, 2026-12-11). It shows a header line with the totals (GPU name, graphics memory, RAM), then "Free right now" as large numbers over plain bars. Below a divider, one sentence gives the picked model's needs, with the graphics-memory figure in amber when it may not fit, and the caption "Updates every 2 s while shown". The bars don't mark the model's need. The T-038 load dialog reuses this reader for its "free right now" caption.

## Decision
- **Where:** a card at the top of the right-hand context panel, above the chat context or Home's quota. It shows only for models that load on this PC (Ollama, Strata). FreeLLMAPI and the Anthropic and OpenAI APIs run elsewhere, so a memory card says nothing useful for them, though the first proposal said "Local · API models".
- **Which model:** an open chat's own model, from its sidebar tag ("qwen3:8b via Ollama", `localModelOf`). In a new chat, the picker's choice, lifted from `ChatView` to `App` through `onPickedLocal`. A chat the hub just started (`isNew`) keeps the picker's choice until its tag exists.
- **Data:**
  - Graphics memory: `nvidia-smi --query-gpu=name,memory.total,memory.free --format=csv,noheader,nounits` from System32, through the new `process::run_collect` (Job Object, 3 s deadline on the whole run). It takes about 120 ms on this PC. Without an NVIDIA card, the card says the GPU can't be read and shows RAM only. The DXGI fallback was dropped: this PC has NVIDIA, and DXGI's budget numbers aren't "free" in the same sense.
  - RAM: `GlobalMemoryStatusEx` (total and available physical).
  - Polled every 2 s only while the window is visible and the panel is shown (it's hidden below 1200 px), with one call in flight at most.
- **Model needs:**
  - Ollama: the model's size from `/api/tags`, compared with free graphics memory. It matches with or without `:latest`, because the sidebar tag drops it.
  - Strata: `strata models inspect` gives no memory estimate, so the hub adds up the distinct model files the run config loads (`native`, `ple-gguf`, vision files). For `qwen4-35b-a3b-ud-iq4_xs` that's 32.3 GB, the same figure as Strata's "Needs 32 GB of memory". It's graphics memory and RAM together (Strata keeps some experts in RAM), so it's compared with both, free.
  - Read once per model, not on every poll.
- **Differences from the mockup:**
  - The bars use the shared `Meter`, which fills with memory in use and turns amber past 80% and red at 100%, like every other bar in the hub. The mockup had green bars filled with what's free.
  - "free of 15.9" became "of 15.9" so it fits the 260 px panel; "Free right now" sits above.
  - Strata's need is one combined figure rather than the mockup's "16 GB of graphics memory and 21 GB of RAM": nothing in Strata's CLI gives that split.
- **Units:** everything is shown in GiB labelled "GB", as Windows does, so free memory and needs compare directly.
- **Cost:** no polling while hidden or minimized, and no background thread in the core.

## Changes
- **Merged:** PR [#21](https://github.com/Oralino/Central-Hub/pull/21), merged 2026-12-11 as `3e0b6be`. Commit: `0d3e96b` feat: show this computer's free memory beside local model chats (T-039). The Load switch on this card came with T-041 (PR #23).
- Branch `feat/T-039-this-computer`.
- `src-tauri/src/system.rs` (new): `parse_nvidia_smi`, `read_ram`, the `system_memory` and `model_memory_need` commands, and tests.
- `src-tauri/src/providers/process.rs`: `run_collect`, lifted from `strata::read_connect`, which now calls it. T-038's Strata commands will use it too.
- `src-tauri/src/providers/strata.rs`: `parse_model_size` and `model_size`, plus tests.
- `src-tauri/Cargo.toml` (windows-sys `Win32_System_SystemInformation`) and `lib.rs` (registration).
- `src/components/ThisComputerCard.tsx` (new), `src/system/` (new: api, client, devMock), `src/App.tsx`, `src/components/ChatView.tsx` (`onPickedLocal`), and `src/ui/Meter.tsx` (optional `ariaLabel`, documented in COMPONENTS.md).

## Verification
- Tests:
  - `parse_nvidia_smi`: normal lines, a comma in a card's name, error text.
  - `parse_model_size`: real `inspect` output trimmed, with the duplicate path counted once, and Strata error JSON.
  - `read_ram`: reads this PC.
- In the real dev app (over the debug port):
  - `system_memory` returned the RTX 5080 with 13,563 of 16,303 MiB free; `nvidia-smi` said 13,607 at the same moment.
  - RAM: 9.9 of 31.1 GB free.
  - Strata need: 32,345,482,816 bytes in 1 s. Ollama `qwen38-27b-64k`: 12.3 GB.
  - The card showed for the owner's picked `qwen38-27b-64k:latest`.
- Browser preview (dev mock): the "may not fit" state (amber figure and warning sentence) and the "fits" state.
- Not checked yet:
  - That polling stops when the panel is hidden. The code checks `matchMedia` and `visibilitychange`; it hasn't been measured.
  - A Strata model in the real picker: the picker lists Strata models only while Strata serves one, which T-038 changes.
- Review (`code-reviewer`):
  - Fixed:
    - An Ollama model with no graphics reading said "fits"; it now says the hub can't tell.
    - An unknown need is asked again every 30 s.
    - A memory read that keeps failing now says so.
    - Ollama's figure says "for its weights".
    - A Strata model file that can't be read drops the figure; `/` and `\` paths are counted once.
    - The card is a named region.
  - Not changed: NVML instead of `nvidia-smi` (120 ms every 2 s while shown is fine), and `text-[12px]`-style sizes (used across the panel already).
- Screenshots: [real app, Ollama model](../shots/T-038-039/t039-real-app-ollama.png), [preview, "may not fit"](../shots/T-038-039/t039-preview-may-not-fit.png).
- Checks: `cargo fmt`, `clippy -D warnings`, `cargo test` (253 pass), `npm run typecheck`, `lint`, `format:check`, `build`.
