// Starting and stopping Strata models from the hub (T-038): mirrors `providers/strata_runtime.rs`.
// The run config comes from Strata's own launch code; the hub only passes the form's choices.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** One installed Strata model, from the list Strata's own Load form uses. */
export interface StrataModel {
  /** The installed id, which is also the model id Strata serves ("qwen4-35b-a3b-ud-iq4_xs") */
  id: string;
  /** Strata's family ("qwen4-35b-a3b") and its title ("Qwen Qwen4-35B-A3B") */
  family: string;
  familyTitle: string;
  /** The version (size) within the family: "UD-IQ4_XS" */
  model: string;
  /** Strata's estimates, GB: graphics memory, RAM, and the total its form shows as "Needs N GB" */
  needVramGb: number;
  needRamGb: number;
  fitGb: number;
  /** Can read pictures (the Read pictures box) */
  images: boolean;
  /** Offers Loop (2 steps): Qwen4-35B-A3B only */
  loop: boolean;
}

export type StrataContext = "32k" | "64k" | "128k" | "256k";
export type StrataDrafting = "auto" | "mtp" | "dflash2" | "dfly" | "off";

/** The Load form's choices. */
export interface StrataLoadOptions {
  id: string;
  context: StrataContext;
  drafting: StrataDrafting;
  loop: boolean;
  vision: boolean;
  /** Computer use: "Leave room for my work" (true) or "Full performance" (false) */
  leaveRoom: boolean;
}

/** A Strata model that's loading or serving. */
export interface StrataRun {
  /** The model's id (StrataModel.id) */
  id: string;
  /** preparing: Strata writes the run config; starting: the engine loads; ready: serving */
  state: "preparing" | "starting" | "ready" | "stopping" | "stopped" | "failed";
  /** When Load was pressed, Unix ms; the row shows "Starting m:ss" from it */
  startedMs: number;
  /** Started by the hub (it has Stop and the idle stop); false for one started in the Strata app */
  byHub: boolean;
  /** The failure, in Strata's words, when state is "failed" */
  error: string | null;
}

/** Load settings saved for one model (T-141). `auto` lets a subagent load it without asking. */
export interface SavedLoad {
  auto: boolean;
  options: StrataLoadOptions;
}

/** A subagent waiting for the owner to load its model. */
export interface StrataAsk {
  /** The subagent's id */
  request: string;
  /** The model's id (StrataModel.id) */
  id: string;
  role: string;
  title: string;
  /** Why the hub's own try to load it failed, if it did */
  reason: string | null;
}

export const strataAsks = () => invoke<StrataAsk[]>("strata_asks");
export const strataAskDecline = (request: string) => invoke<void>("strata_ask_decline", { request });
export const onStrataAsks = (cb: (asks: StrataAsk[]) => void): Promise<UnlistenFn> =>
  listen<StrataAsk[]>("strata-asks", (e) => cb(e.payload));
export const strataSavedLoads = () => invoke<Record<string, SavedLoad>>("strata_saved_loads");
export const strataSaveLoad = (saved: SavedLoad) => invoke<void>("strata_save_load", { saved });
export const strataModels = () => invoke<StrataModel[]>("strata_models");
export const strataRuns = () => invoke<StrataRun[]>("strata_runs");
/** Returns at once; progress arrives as "strata-run" events. */
export const strataLoad = (options: StrataLoadOptions) => invoke<void>("strata_load", { options });
export const strataStop = (id: string) => invoke<void>("strata_stop", { id });
export const onStrataRun = (cb: (run: StrataRun) => void): Promise<UnlistenFn> =>
  listen<StrataRun>("strata-run", (e) => cb(e.payload));
