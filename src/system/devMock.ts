// Browser preview (npm run dev): readings like the owner's PC, moving a little on each poll.
import type { MemorySnapshot, ModelNeed } from "./api";

let tick = 0;

export const systemMemory = (): Promise<MemorySnapshot> => {
  tick += 1;
  const wobble = (tick % 5) * 96;
  return Promise.resolve({
    gpus: [{ name: "NVIDIA GeForce RTX 5080", totalMb: 16303, freeMb: 12077 - wobble }],
    gpuNote: null,
    ramTotalMb: 31846,
    ramFreeMb: 13210 + wobble,
  });
};

/** Strata's Qwen4 35B, a 27B Ollama model that won't fit beside other apps, and a small one. */
export const modelMemoryNeed = (source: string, model: string): Promise<ModelNeed | null> =>
  Promise.resolve(
    source === "strata"
      ? { bytes: 32_340_000_000, scope: "combined" }
      : source === "ollama"
        ? { bytes: model.startsWith("qwen38") ? 17_200_000_000 : 4_920_000_000, scope: "graphics" }
        : null,
  );

/** T-041: one model in memory at a time; a load takes 4 s, an unload 1 s. */
const sameModel = (a: string, b: string) => a.replace(/:latest$/, "") === b.replace(/:latest$/, "");
let inMemory: string | null = null;
export const ollamaLoaded = (model: string): Promise<boolean | null> =>
  Promise.resolve(inMemory !== null && sameModel(inMemory, model));
export const ollamaLoadedModels = (): Promise<string[] | null> => Promise.resolve(inMemory ? [inMemory] : []);
export const ollamaSetLoaded = (model: string, loaded: boolean): Promise<void> =>
  new Promise((done) =>
    setTimeout(
      () => {
        inMemory = loaded ? model : inMemory !== null && sameModel(inMemory, model) ? null : inMemory;
        done();
      },
      loaded ? 4000 : 1000,
    ),
  );
export const unloadOtherLocalModels = (keepSource: string | null, keepModel: string | null): Promise<string[]> => {
  if (!inMemory) return Promise.resolve([]);
  if (keepSource === "ollama" && keepModel && sameModel(inMemory, keepModel)) {
    return Promise.resolve([]);
  }
  const dropped = inMemory;
  inMemory = null;
  return Promise.resolve([dropped]);
};
