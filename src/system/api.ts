// "This computer" readings (T-039): mirrors `system.rs`.
import { invoke } from "@tauri-apps/api/core";

export interface Gpu {
  name: string;
  /** MiB, as nvidia-smi reports them */
  totalMb: number;
  freeMb: number;
}

export interface MemorySnapshot {
  /** Empty when no graphics card could be read; gpuNote says why */
  gpus: Gpu[];
  gpuNote: string | null;
  ramTotalMb: number;
  ramFreeMb: number;
}

/** Ollama loads into graphics memory; Strata's figure is graphics memory and RAM together. */
export type NeedScope = "graphics" | "combined";

export interface ModelNeed {
  bytes: number;
  scope: NeedScope;
}

export const systemMemory = () => invoke<MemorySnapshot>("system_memory");

/** Null when the need isn't known (another source, a model that isn't installed). */
export const modelMemoryNeed = (source: string, model: string) =>
  invoke<ModelNeed | null>("model_memory_need", { source, model });
