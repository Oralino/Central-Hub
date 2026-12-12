// RAM of the hub, its agents and local models (T-063): mirrors `src-tauri/src/ram/mod.rs`.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** What a tracked process tree is. */
export type RamOwner =
  | { kind: "chat"; chatId: string; runId: string }
  | { kind: "agent"; jobId: string; agentId: string }
  | { kind: "local" };

export type Tracked = RamOwner & {
  /** "Claude Code", a worker's role, a Strata model id */
  label: string;
  /** Provider key for colour and logo: claude, antigravity, codex, strata, ... */
  provider: string;
  mb: number;
  peakMb: number;
  /** False for a minute after its processes end, so the peak can still be read */
  running: boolean;
};

export interface LocalServer {
  provider: string;
  models: string[];
  mb: number;
}

export interface RamSample {
  tMs: number;
  appMb: number;
  /** Agents' RAM by provider */
  agentsMb: Record<string, number>;
  /** Local model servers' RAM by provider */
  localMb: Record<string, number>;
  freeMb: number;
}

export interface RamNow {
  sample: RamSample;
  appPeakMb: number;
  appBudgetMb: number;
  tracked: Tracked[];
  local: LocalServer[];
  ramTotalMb: number;
  /** False where processes can't be read (not Windows) */
  supported: boolean;
}

export interface RamOverview {
  now: RamNow | null;
  /** The last hour, oldest first, one sample every 5 s */
  history: RamSample[];
}

export const ramOverview = () => invoke<RamOverview>("ram_overview");

export const onRamSample = (handler: (now: RamNow) => void): Promise<UnlistenFn> =>
  listen<RamNow>("ram-sample", (e) => handler(e.payload));
