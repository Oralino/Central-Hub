// Browser preview (npm run dev) for local model status (T-232): cycles one Strata model through
// none, loading, inUse and loaded every 8 s, with an idle Ollama model alongside inUse. Used by
// src/localmodels/client.ts when running outside Tauri.
import type { LocalSourceId } from "../chats/api";
import type { LocalModels, LocalModelStatus } from "./api";

const PHASE_MS = 8000;
const UNLOAD_MS = 1000;
const STRATA_MODEL = "qwen4-35b-a3b-ud-iq4_xs";
const OLLAMA_MODEL = "qwen38-27b-64k";

const startedAt = Date.now();
const unloaded = new Set<string>();
const modelKey = (source: LocalSourceId, model: string) => `${source}:${model}`;

/** Returns the current mock snapshot of local models in memory, omitting any unloaded ones. */
export function localModels(): Promise<LocalModels> {
  const now = Date.now();
  const step = Math.floor((now - startedAt) / PHASE_MS);
  const phase = step % 4;
  const phaseStart = startedAt + step * PHASE_MS;
  const models: LocalModelStatus[] = [];

  if (phase === 1) {
    models.push({
      source: "strata",
      model: STRATA_MODEL,
      state: "loading",
      sinceMs: phaseStart,
      memoryGb: 21.4,
      contextTokens: 131_072,
      unloadsAtMs: null,
      canUnload: true,
      error: null,
      users: [{ id: "sub-docs", kind: "subagent", name: "Docs writer", chat: null, sinceMs: phaseStart }],
    });
  } else if (phase === 2) {
    models.push(
      {
        source: "strata",
        model: STRATA_MODEL,
        state: "inUse",
        sinceMs: phaseStart,
        memoryGb: 21.4,
        contextTokens: 131_072,
        unloadsAtMs: null,
        canUnload: true,
        error: null,
        users: [{ id: "sub-docs", kind: "subagent", name: "Docs writer", chat: null, sinceMs: phaseStart }],
      },
      {
        source: "ollama",
        model: OLLAMA_MODEL,
        state: "loaded",
        sinceMs: null,
        memoryGb: 14.2,
        contextTokens: 65_536,
        unloadsAtMs: phaseStart + 5 * 60_000,
        canUnload: true,
        error: null,
        users: [],
      },
    );
  } else if (phase === 3) {
    models.push({
      source: "strata",
      model: STRATA_MODEL,
      state: "loaded",
      sinceMs: null,
      memoryGb: 21.4,
      contextTokens: 131_072,
      unloadsAtMs: phaseStart + 5 * 60_000,
      canUnload: true,
      error: null,
      users: [],
    });
  }

  return Promise.resolve({
    available: true,
    models: models.filter((m) => !unloaded.has(modelKey(m.source, m.model))),
  });
}

/** Resolves after 1 s and removes the model from subsequent mock polls. */
export function unloadLocalModel(source: LocalSourceId, model: string): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(() => {
      unloaded.add(modelKey(source, model));
      resolve();
    }, UNLOAD_MS);
  });
}
