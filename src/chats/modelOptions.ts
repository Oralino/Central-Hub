// The model menu's options that reach a run (T-089): Fast mode for Claude Code, and for Ollama the
// context window and how long an idle model stays in memory. Kept in localStorage ("hub.modelOptions")
// and pushed to the core whenever they change and once at start; the core reads them when a run begins.
import { useEffect, useSyncExternalStore } from "react";
import { api } from "./client";

export type KeepAlive = "5m" | "30m" | "1h" | "-1";

export interface ModelOptions {
  /** Fast mode for Claude Code. One switch for every chat (the core keeps one value). */
  fast: boolean;
  /** Context window in tokens for text-only chats on Ollama; null is "Model default" (the model's
   * own setting is used, nothing is sent). One value for every chat. */
  numCtx: number | null;
  /** How long an idle Ollama model stays loaded; null is "Model default" (the server's own setting). */
  keepAlive: KeepAlive | null;
}

export const CTX_CHOICES = [65_536, 131_072, 262_144] as const;
export const KEEP_ALIVE_CHOICES: { value: KeepAlive; label: string }[] = [
  { value: "5m", label: "5 min" },
  { value: "30m", label: "30 min" },
  { value: "1h", label: "1 hour" },
  { value: "-1", label: "Never" },
];
export const MIN_CTX = 2_048;
export const MAX_CTX = 4_194_304;

const KEY = "hub.modelOptions";
const DEFAULTS: ModelOptions = { fast: false, numCtx: null, keepAlive: null };

/** "64k" for 65536, "128k" for 131072; other numbers as written. */
export function ctxLabel(n: number): string {
  return n % 1024 === 0 ? `${n / 1024}k` : String(n);
}

/** Reads a typed context window: "96k", "100000" or "1.5m"; null when it is not a usable number. */
export function parseCtx(text: string): number | null {
  const m = /^\s*(\d+(?:\.\d+)?)\s*([km]?)\s*$/i.exec(text);
  if (!m) return null;
  const mult = m[2].toLowerCase() === "m" ? 1_048_576 : m[2].toLowerCase() === "k" ? 1024 : 1;
  const n = Math.round(Number(m[1]) * mult);
  return n >= MIN_CTX && n <= MAX_CTX ? n : null;
}

function read(): ModelOptions {
  try {
    const o: unknown = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    const r = o && typeof o === "object" ? (o as Record<string, unknown>) : {};
    const numCtx = typeof r.numCtx === "number" && r.numCtx >= MIN_CTX && r.numCtx <= MAX_CTX ? r.numCtx : null;
    const keep = KEEP_ALIVE_CHOICES.find((k) => k.value === r.keepAlive)?.value;
    return {
      fast: r.fast === true,
      numCtx,
      keepAlive: keep ?? null,
    };
  } catch {
    return DEFAULTS;
  }
}

let current: ModelOptions = read();
const listeners = new Set<() => void>();

function push(o: ModelOptions): Promise<void> {
  return api.setModelOptions(o.fast, o.numCtx, o.keepAlive).catch(() => {
    /* the core keeps its last values; the menu still shows the choice */
    throw new Error("not sent");
  });
}

export function setModelOption(patch: Partial<ModelOptions>) {
  current = { ...current, ...patch };
  try {
    localStorage.setItem(KEY, JSON.stringify(current));
  } catch {
    /* storage blocked: the choice lasts for this session only */
  }
  push(current).catch(() => undefined);
  listeners.forEach((l) => l());
}

export function getModelOptions(): ModelOptions {
  return current;
}

/** Sends the saved options to the core. Called once when the app starts: the core begins with its own
 * defaults, so without this a saved Fast mode or context window would be ignored until the model
 * menu was opened. */
export function syncModelOptions() {
  if (synced) return;
  synced = true;
  // A first send that fails is tried again the next time something asks.
  push(current).catch(() => {
    synced = false;
  });
}

/** The options, live. */
export function useModelOptions(): ModelOptions {
  useEffect(() => {
    syncModelOptions();
  }, []);
  return useSyncExternalStore(
    (cb) => {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
    () => current,
  );
}
let synced = false;
