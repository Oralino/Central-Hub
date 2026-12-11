# T-038: Start and stop Strata models from the hub

- **Type:** feature
- **Status:** open
- **Opened:** 2026-12-11 · **Closed:** -
- **GitHub Issue:** -

## Summary
Today the owner has to load a model in the Strata window before the hub can use it. The owner asked for the hub to do it. The new-chat picker's Strata block lists the installed Strata models with a **Start** button. A model the hub started stops when the hub closes, and after an idle time set in Settings. Mockup: `strata_start_in_picker_mockup` (waiting for owner approval). Always-hard area: agent process lifecycle (spawning, stopping, no orphans).

## Decision (owner answers 2026-12-11)
- **Start:** an explicit Start button per model in the picker (rejected: auto-start on Send). The menu stays open, and the row shows "Starting m:ss" until `strata runtime start` reports the API ready. Then the model can be picked like any other.
- **Stop:** both when the hub closes and after idle time. Closing uses Strata's own `--die-with-pid <hub pid>`, so the server drains and ends with the hub and nothing is left running. Idle: Settings > Providers > Strata, "Stop a model the hub started after" 5/15/30/60 min/Never, default 15 min, counted from the last chat reply on Strata. A Stop button also sits on the serving row.
- **Only what the hub started:** a model the owner started in the Strata window is never stopped by the hub. The hub keeps the profile it started; it stops only that one.
- **CLI (checked on this PC, Strata Desktop):** `H:\Strata\control\bin\strata.cmd` (found since T-037).
  - `models list`: installed profiles. This PC has `qwen4-35b-a3b-ud-iq4_xs`.
  - `runtime start --profile <p> --die-with-pid <pid> --wait <s> --json`: runs it as a background service.
  - `runtime status` and `runtime stop`.
  - The hub never runs `install`, `update` or `download` commands, and never `connect --write`.
- **Load options (owner request, 2026-12-11):** Start opens a form like Strata's own "Load model" panel instead of starting with the defaults: Model, Version (with its memory need and Downloaded badge), Conversation context (for example 128K), Drafting (Auto recommended), Computer use (Leave room for my work / Full performance), Loop, Read pictures, and **Load model**. The values go into a hub-owned Strata profile through `strata profile create` and `strata profile set <name> key=value`, previewed with `--plan` first. The hub never edits Strata's own `app-1` profile. A revised mockup with this form is needed before the build (the approved one has a bare Start button). The setting names come from a run config read while a model is loaded: the `app-1` profile's `source_config` file only exists then.
- **Open questions for the build:** the exact JSON shapes of `runtime start/status --json` (read them on this PC before coding), and how long the 35B model takes to load (the timeout and the "Starting" text).

## Changes
- Planned: `src-tauri/src/providers/strata.rs` (models list, runtime start/stop/status), `src-tauri/src/chats/runs.rs` (Strata models in `LocalSource`, idle timer), a Tauri command pair to start and stop, Settings (idle option), `NewChatControls.tsx` (Start/Starting/Stop rows), `DESIGN.md`.

## Verification
- Planned: unit tests on parsed CLI output (fixtures); on this PC, start from the picker, chat, and check that closing the hub stops the server (no `strata`/engine process left) and that idle stop fires; `code-reviewer` and `qa-checker` (always-hard area).
