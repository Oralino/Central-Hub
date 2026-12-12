// Loading local models from more than one place (T-041): the This computer card's switch and
// the composer's Send both start an Ollama load or ask for Strata's Load form. This keeps the
// one load in flight per model, so the card shows "Loading m:ss" whichever started it, and
// lets Send open the form even when the context panel (and the card) is hidden.
import { useSyncExternalStore } from "react";
import type { LocalSourceId } from "../chats/api";
import { api } from "./client";

export type LoadPhase = { kind: "loading" | "unloading"; since: number };

const phases = new Map<string, LoadPhase>();
const listeners = new Set<() => void>();
let version = 0;
const emit = () => {
  version += 1;
  listeners.forEach((l) => l());
};
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};

/** The Ollama load or unload in flight for `model`, if any. */
export function useOllamaPhase(model: string): LoadPhase | null {
  useSyncExternalStore(subscribe, () => version);
  return phases.get(model) ?? null;
}

/** Loads or unloads `model` in Ollama once (a second call while one runs waits on the first).
 * Rejects with Ollama's error. Used by the card's switch and by Send. */
const inFlight = new Map<string, { loaded: boolean; done: Promise<void> }>();
export function setOllamaLoaded(model: string, loaded: boolean): Promise<void> {
  const running = inFlight.get(model);
  // The same change already running: wait on it. The opposite one: do this after it.
  if (running?.loaded === loaded) return running.done;
  const after = running ? running.done.catch(() => undefined) : Promise.resolve();
  const done = after
    .then(() => {
      phases.set(model, { kind: loaded ? "loading" : "unloading", since: Date.now() });
      emit();
      return api.ollamaSetLoaded(model, loaded);
    })
    .finally(() => {
      if (inFlight.get(model)?.done === done) {
        inFlight.delete(model);
        phases.delete(model);
        emit();
      }
    });
  inFlight.set(model, { loaded, done });
  return done;
}

/** The window event that asks StrataLoadHost to open the Load form; its detail is the model id.
 * An event rather than a registered callback, so it reaches the form whatever module copy
 * (hot reload) or mount order there is. */
export const STRATA_LOAD_EVENT = "hub:strata-load";

/** Opens Strata's Load form for `id` (the card's switch, or Send on a model that isn't loaded). */
export function openStrataLoad(id: string) {
  window.dispatchEvent(new CustomEvent<string>(STRATA_LOAD_EVENT, { detail: id }));
}

/** Sent when the Load form closes (T-047): `started` is the model whose load began, or null
 * when the form was closed without loading. A chat with a message waiting on `requested` reads it. */
export const STRATA_LOAD_CLOSED_EVENT = "hub:strata-load-closed";
export type StrataLoadClosed = { requested: string; started: string | null };

/** Sent when a Strata load starts, so the This computer card reads the run at once instead of
 * at its next 2 s poll, and never shows "Not loaded" right after Load model. */
export const STRATA_CHANGED_EVENT = "hub:strata-changed";
export function strataChanged() {
  window.dispatchEvent(new Event(STRATA_CHANGED_EVENT));
}

/**
 * Unloads any other loaded local model (Ollama in memory, or hub-started Strata runs) before
 * switching to a different model or loading a local one, freeing GPU memory and RAM.
 */
export async function unloadOtherLocalModels(keep: { source: LocalSourceId; model: string } | null): Promise<string[]> {
  const stopped = await api.unloadOtherLocalModels(keep?.source ?? null, keep?.model ?? null);
  if (stopped.length > 0) strataChanged();
  return stopped;
}
