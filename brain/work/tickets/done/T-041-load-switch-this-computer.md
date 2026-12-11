# T-041: Load and unload local models from the This computer card

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
The owner wants to load and unload a local model by hand, and to see whether it's loaded before chatting. A switch on the This computer card (T-039) loads and unloads the picked model. Strata works the same way as Ollama: its models are picked in the picker like Ollama's, and loading goes through the switch, which opens Strata's Load form (T-038).

## Decision (owner, 2026-12-11)
- **Placement:** the switch goes on the card's title row, right of "This computer". The rest of the card stays exactly as it was (owner: "dont change the way this card looks. Only add the toggle"). Earlier mockups with a model line under the title or a switch at the bottom were rejected.
- **States, always in words beside the switch:**
  - Grey "Not loaded".
  - Accent blue "Loading m:ss" while it loads, or "Unloading…" while it unloads. The switch can't be clicked then.
  - Green "Loaded".
  - "Started in Strata" (switch disabled) for a Strata model started in the Strata app, which the hub never stops.
  - The approved mockup had a spinner beside the timer. It was dropped in the build because the title row is about 225 px wide inside and the title wrapped. The blue switch and the timer carry the progress. An unload takes about a second, so it shows no timer.
- **Ollama:** loading sends `/api/generate` with no prompt and no `keep_alive`, so Ollama unloads it after its own idle time (5 min by default). The owner chose this over "stay loaded until switched off" so a forgotten model doesn't hold graphics memory. Unloading sends `keep_alive: 0`, which frees it at once. Loaded state comes from `/api/ps`, polled every 2 s while the card shows, so a load started elsewhere shows too.
- **Strata:**
  - On opens the T-038 Load form; off is Stop.
  - In the picker, installed Strata models are plain items like Ollama's, served or not. This replaces the picker Start buttons of T-038's approved mockup, at the owner's request.
- **Send on a model that isn't loaded:**
  - Ollama: starts loading it and sends, so the reply waits for the load and the switch shows "Loading".
  - Strata: opens the Load form for that model and keeps the message in the composer, with a note to send it once loaded. It isn't sent automatically.
- **Read pictures without the picture reader:** Strata's plan lists the missing file as a part of kind `mmproj`. The hub now says "Read pictures needs the picture reader (0.9 GB), which isn't downloaded. Turn off Read pictures, or get it in Strata first." instead of Strata's long download text.

## Changes
- **Merged:** PR [#23](https://github.com/Oralino/Central-Hub/pull/23), merged 2026-12-11 as `11b6759` (stacked on #21, retargeted to `main` after #21 merged). Commits: `9594cd1` feat: load and unload local models from the This computer card (T-041); `b5042a6` docs: list T-041 as in progress (T-041).
- Branch `feat/T-041-load-switch`, on top of `feat/T-038-strata-start` (PR #21: the card is new there).
- `src-tauri/src/providers/ollama.rs`: `parse_ps`, `same_model`, `is_loaded`, `load_body`, `set_loaded`. `system.rs`: the `ollama_loaded` and `ollama_set_loaded` commands. `strata_runtime.rs`: the picture-reader message in `check_plan`.
- `src/ui/Switch.tsx`: `Toggle` gets `status` (green when on) and `busy` (accent, not clickable). Existing switches are unchanged.
- `src/system/localLoad.ts` (new): one Ollama load in flight per model, shared by the card and Send, and the opener for Strata's form. `src/strata/StrataLoadHost.tsx` (new, mounted by App): the form's one home.
- `src/components/ThisComputerCard.tsx`: `LoadSwitch` and `useLoadedState`. `ChatView.tsx`: `readyToSend` before Send and before starting a new chat. `NewChatControls.tsx`: `withStrataInstalled`. The T-038 Start rows (`StrataRows.tsx`, `useStrata.ts`, `useMenuClose`) are removed.

## Verification
- Browser (dev mock), headless Edge, see [shots/T-041/](../shots/T-041/):
  - Ollama: Not loaded, then Loading 0:02, then Loaded.
  - Strata: Not loaded.
  - Enter on a Strata model that isn't loaded opened "Load a Strata model" and kept the message ("hello") in the composer.
  - The title stays on one line in every state.
- Real app, over the debug port (2026-12-11):
  - `ollama_set_loaded(false)` emptied `/api/ps`.
  - `ollama_set_loaded(true)` loaded `qwen38-27b-64k` in 10.4 s, and `ollama_loaded` then said true.
  - A missing model returned Ollama's own 404 text.
  - `strata_load` with Read pictures on failed with the new short message.
- Unit tests: `parse_ps`, `same_model`, `load_body` (no `keep_alive` on load, 0 on unload), and the picture-reader message.
- `code-reviewer`: 7 findings; 1-6 fixed:
  - Send is guarded while it checks the model, so a double Enter can't send twice; the box is cleared only if it still holds the sent text.
  - The Strata run is keyed to the model.
  - A load asked for during an unload runs after it instead of waiting on it.
  - A failed Ollama load from Send shows in the composer note.
  - The note clears on typing.
  - A failed poll keeps the last state.
- Checks after the fixes: typecheck, lint, format, build, clippy, 271 Rust tests.
- **Owner found in the real app that Strata didn't work, and was right.** My earlier Strata test ran only in the browser preview with the dev mock. Found and fixed:
  - Send and the switch didn't open the Load form in the real window. They reached it through a module-level callback, which a hot reload of `localLoad.ts` replaced with a fresh, empty copy. Now a window event (`hub:strata-load`) opens it, and the form reads Strata's model list up front, so it opens at once.
  - The hub ran Strata's setup code from `H:\Strata\control`, Terminal Control 0.1.77, while `strata.py` hands the start over to the Control Strata Desktop updated to (0.1.78, `%LOCALAPPDATA%\Strata\components\control`, `active.json`). `strata_hub.py` now hands over by Strata's own rule (`strata_cli.handover.find_target`), so the run config comes from the Control that starts it. Checked: 0.1.77 hands over to 0.1.78.
  - The first load after Strata's update spent over a minute preparing (later runs: about 4 s per step), and the card showed "Loading" the whole time. It wasn't hung.
  - Right after Load model, the card said "Not loaded" until its next 2 s poll. The form now signals the card (`hub:strata-changed`), so Loading shows at once.
- Real window, driven with real key presses and mouse clicks (2026-12-11), see `shots/T-041/t041-real-*`:
  1. A Strata model that wasn't loaded: the card said "Not loaded".
  2. Enter opened "Load a Strata model", and the message stayed in the box.
  3. Load model: Loading, then Loaded after 55 s.
  4. Enter sent the message, and Qwen replied.
  5. The switch turned off: "Unloading…", then "Not loaded" after 3.5 s, with port 8080 closed.
  6. Restarting the dev app stopped a model the hub had started.
