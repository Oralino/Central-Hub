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

/** T-041: whether Ollama has the model in memory now; null when Ollama didn't answer. */
export const ollamaLoaded = (model: string) => invoke<boolean | null>("ollama_loaded", { model });
/** T-123: the models Ollama has in memory now; null when Ollama didn't answer. */
export const ollamaLoadedModels = () => invoke<string[] | null>("ollama_loaded_models");
/** T-041: loads or unloads the model in Ollama; resolves once done. */
export const ollamaSetLoaded = (model: string, loaded: boolean) => invoke<void>("ollama_set_loaded", { model, loaded });
/** T-046: unloads other loaded local models (Ollama or hub-started Strata runs) before switching or loading. */
export const unloadOtherLocalModels = (keepSource: string | null, keepModel: string | null) =>
  invoke<string[]>("unload_other_local_models", { keepSource, keepModel });
