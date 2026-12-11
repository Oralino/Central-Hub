# T-038: Start and stop Strata models from the hub

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
Today the owner has to load a model in the Strata window before the hub can use it. The owner asked for the hub to do it. The new-chat picker's Strata block lists the installed Strata models with a **Start** button. A model the hub started stops when the hub closes, and after an idle time set in Settings. Mockup: `t038_strata_load_form_mockup`, **approved by the owner 2026-12-11** (described under "Approved mockup"; Strata's own form for reference: [shots/T-038-039/strata-load-model-form.png](../shots/T-038-039/strata-load-model-form.png)). It replaces the earlier `strata_start_in_picker_mockup`. Always-hard area: agent process lifecycle (spawning, stopping, no orphans).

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
- **Approved mockup (2026-12-11):** the inline widget wasn't saved as a file, so this is the record.
  - **Picker:** the Strata group in the new-chat picker lists installed models, each with a secondary **Start** button. The other groups (Ollama, FreeLLMAPI) stay folded as today.
  - **Dialog:** Start opens a "Load a Strata model" dialog over the picker, not a form inside the menu (a menu can't hold a form, and only two floating layers are allowed). Fields in order:
    - Model (select) and Version (select, with a Downloaded badge and "Needs N GB of memory" on the right).
    - Under Version, a caption with the graphics memory and RAM free right now, from T-039's reader.
    - Conversation context and Drafting, side by side (selects, "Auto (recommended)" default).
    - Computer use, a two-option segmented control: Leave room for my work / Full performance.
    - Loop (2 steps) select with an info icon, and a Read pictures checkbox.
  - **Footer:** the caption "Saved to the hub's own Strata profile. Strata's app-1 isn't changed.", then Cancel (secondary) and **Load model** (primary).
  - **Row states after Load model:**
    - Starting: a spinner and "Starting m:ss".
    - Started by the hub: a green dot, a **Stop** button, and the caption "Started by the hub · stops after 15 min idle" (the Settings value).
    - Started in Strata: a green dot, no Stop, and the caption "Started in Strata · the hub won't stop it".
  - **Still to read before the build:** the option lists (context sizes, Drafting and Loop values) from Strata's run config while a model is loaded.
- **How the hub starts a model (owner chose "the hub writes the run config", 2026-12-11, and asked that it follow Strata's updates by itself):**
  - *What the research found:* `strata profile set` takes only serving keys (port, parallel, queue), so it can't carry the form. `strata launch` takes the form's options (`--context`, `--drafting`, `--vision`, `--loop`, and `--set KEY=VALUE` for engine flags), but it starts the model with no `--die-with-pid`. Its Python `Runner.run(start=False)` writes the run config and the `launch-<name>` profile and stops before the start.
  - *Design:* the hub never copies Strata's rules. A small Python helper shipped inside the hub runs with Strata's own Python (`<control>\python\python.exe`):
    - `models` reads `strata_cli.launch.catalog.Catalog().rows()`, the list Strata's Load form uses, and keeps the installed rows: id, family, size, title, `needVramGb`, `needRamGb`, `fitGb` ("Needs 32 GB"), whether it reads pictures. About 3 s.
    - `prepare <launch flags>` runs Strata's own `strata launch` CLI with `Runner.run` switched to `start=False`. Strata parses the flags, applies its current rules, and writes `Strata\launch\hub-<id>.json` and the profile `launch-hub-<id>`, starting nothing. About 9 s. The helper checks `Runner.run` still takes `start` and exits 90 if Strata changed it, so the hub can say "Strata changed; update the hub" instead of guessing.
    - The hub then starts the profile with `strata runtime start --profile launch-hub-<id> --die-with-pid <hub pid> --wait <s> --json` and stops it with `runtime stop`.
  - *Following Strata's updates:* the prepare step runs at every Load, so each start uses the rules of the Strata installed at that moment. An engine or Strata update needs no hub change unless Strata renames a public `launch` flag or the `Runner.run(start=...)` hook. Both are checked and reported.
  - *Never a download:* before `prepare`, `strata launch ... --plan --output json` (public, changes nothing) must report `download.gb == 0`, `engine_missing == false` and `engine_usable == true`. Anything else is refused with Strata's own text. The hub never runs `install`, `update` or `download`.
  - *Form to flags:*
    - Model and Version: `--family <family> --model <size>`.
    - Conversation context: `--context 32k|64k|128k|256k`.
    - Drafting: `--drafting auto|mtp|dflash2|dfly|off`.
    - Loop: `--loop on|off`, Qwen4-35B-A3B only.
    - Read pictures: `--vision on|off`.
    - Computer use: "Leave room for my work" sends `--set vram-reserve-mib=2048`, which is what the Strata app's `qwen4.mjs` adds (2 GiB of graphics memory kept free; its RAM half is off in engine 0.1.74). "Full performance" sends nothing.
    - Always `--tune skip --access local --save-preset hub-<id> --no-tui --yes --output json`.
  - *Checked on this PC, 2026-12-11:*
    - A real `launch` of Qwen4-35B UD-IQ4_XS was serving in 86 s.
    - `runtime start --die-with-pid <stand-in pid>` of the same profile was ready in 49 s. Five seconds after the stand-in was killed, the engine, host and port were all gone.
    - The prepare helper with 64K, Loop on and Leave room for my work produced engine arguments with `--max-context 65536`, the Loop adapter with `--loop-passes 2`, and `--vram-reserve-mib 2048`, with nothing started.
    - Strata's `app-1` profile was untouched.
  - *Leftovers after a crash:* `--die-with-pid` ends the model when the hub process ends, a crash included. The hub also records the profiles it started in `<app data>/strata-started.json`; at the next start it stops any that still run.
  - *Known limit:* the Computer use figure (2 GiB) is the one in Strata's Qwen4 code. Strata's other families use a different rule, and the hub sends the same flag for them.
  - *Test leftovers:* the profile `launch-hub-qwen4-35b` and `Strata\launch\hub-qwen4-35b.*` now exist from the tests. The hub reuses that name, so they aren't stray.
- **Open questions for the build:** the exact JSON shapes of `runtime start/status --json` (read them on this PC before coding), and how long the 35B model takes to load (the timeout and the "Starting" text).

- **Changed by the owner (2026-12-11, T-041):** the picker's Start buttons are replaced. Installed Strata models are plain picker items like Ollama's, and loading goes through the This computer card's switch, or through Send on a model that isn't loaded. Both open this Load form. See [T-041](T-041-load-switch-this-computer.md).

## Changes
- **Merged:** PR [#21](https://github.com/Oralino/Central-Hub/pull/21), merged 2026-12-11 as `3e0b6be`. Commits: `86d392f` docs: record the approved T-038 load-form mockup and Strata's form (T-038); `b1d71d7` feat: start and stop Strata models from the hub (T-038); `e657607` merge of `main` (docs PR #20 conflict in TASKS.md). The picker Start rows were replaced by T-041 in PR #23.
- Branch `feat/T-038-strata-start` .
- `src-tauri/src/providers/strata_hub.py` (new): the helper the hub writes to `<app data>/strata_hub.py` and runs with Strata's Python (`-E -s -X utf8`; not `-I`, which drops `strata.py`'s folder from the import path). `models` (installed catalog rows) and `prepare launch ...` (Runner.run with `start=False`); exit 90 when Strata changed that code.
- `src-tauri/src/providers/strata_runtime.rs` (new): plan guard, prepare, `runtime start --die-with-pid <hub pid> --wait 600`, `runtime stop --if-instance-id`; every state change is a compare-and-set, so a Stop at any point is seen; `strata-started.json` under a file lock, cleaned at startup before any Load is allowed; idle watcher (skips while a chat run holds `StrataUse` or an unfinished job has a Strata agent); commands `strata_models`, `strata_runs`, `strata_load`, `strata_stop` and the `strata-run` event.
- `src-tauri/src/providers/process.rs`: `run_keeping_job`. The existing `start` terminates everything left in the job when the CLI exits, which would kill the service `runtime start` leaves behind; this one returns the job, which the run holds until Stop (and which dies with the hub).
- `src-tauri/src/chats/runs.rs`: a run on Strata holds `StrataUse`. `lib.rs`: state, startup cleanup, idle watcher, commands. `store/model.rs`: `strataIdleMinutes` (5/15/30/60/Never, default 15).
- UI: `src/strata/{useStrata.ts,StrataRows.tsx,StrataLoadDialog.tsx}`, `NewChatControls.tsx` (Strata rows and the dialog), `SettingsView.tsx` (Providers > Strata idle select), `ui/Menu.tsx` (`useMenuClose`, so a row's Start can close the menu before the dialog opens).
- Profile name: `launch-hub-<model id>` (this PC: `launch-hub-qwen4-35b-a3b-ud-iq4_xs`). The older test profile `launch-hub-qwen4-35b` is no longer used.

## Verification
- `runtime start --json` read on this PC first: `{"ok": true, "state": "ready", "instance_id": ..., "api_url": "http://127.0.0.1:8080"}`; `runtime status` reports `stopped`/`ready`, and `stale` (`owner_host_lost`) after the owner dies, which `runtime stop` recovers.
- Real app, over the debug port (2026-12-11):
  - Load (64K, Leave room): preparing, then starting about 8 s in, ready at 50 s. `/v1/models` served `qwen4-35b-a3b-ud-iq4_xs` at 65536 context, and the picker listed it under Strata.
  - Stop: 1.9 s, port closed, `strata-started.json` empty.
  - Stop during Starting: the row showed Stopping, and the model was stopped as soon as it finished loading.
  - Hard kill of `central-hub.exe` while serving: the model was gone within 3 s and no Strata, Python or engine process was left. The next start's cleanup emptied the list.
- Browser (dev mock): picker row with Start, the Load dialog, Starting m:ss and the ready row with Stop. Screenshots: [shots/T-038-039/](../shots/T-038-039/) `t038-*`.
- Unit tests: launch flags, plan guard (download, engine missing or unusable), prepare and start and stop results, "Strata changed" words, merge of hub and external runs, one Load at a time, the started list.
- `code-reviewer` found 9 issues; 1-5 and 7-9 were fixed (races between Load and Stop, unconfirmed stops, the idle stop during jobs and long replies, the cleanup racing a Load, a stale picker after a stop). `qa-checker`: fmt, clippy, 266 Rust tests, typecheck, lint, format and build all pass; the secret scan was clean.
- Found in the last real-app run and fixed:
  - Strata answers a stop of a profile that isn't running with `ok: false`: exit 3 when it's already stopped, exit 5 when the profile isn't saved. `runtime status` says `stopped` for both, so a failed stop is checked with it. A seeded leftover list was emptied at restart.
  - `models()` deadlocked right after a restart: a lock guard in a `match` scrutinee was held across `read_models`. After the fix, Load and Stop work from a fresh start (ready at 50 s, stopped in 2.1 s).
- Known limits: Stop during Starting waits for the load to finish (up to 10 min) before stopping. Strata's address is taken as its default `127.0.0.1:8080`. The Computer use figure is Qwen4's.
