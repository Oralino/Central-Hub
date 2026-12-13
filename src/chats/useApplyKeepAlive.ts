import { useEffect, useRef } from "react";
import { api } from "./client";
import { getModelOptions } from "./modelOptions";

const lastDone = new Map<string, number>();

/**
 * After a reply on an Ollama model run through Claude Code, sets how long the model stays in memory
 * (T-089, "Free memory when idle"). Claude Code's requests to Ollama cannot carry `keep_alive`, so the
 * hub sets it once the reply is over; the core does nothing while a run or job still uses the model.
 * Text-only chats send `keep_alive` with the request itself.
 */
export function useApplyKeepAlive({
  chatKey,
  source,
  model,
  claudeCodeEngine,
  running,
  doneCount,
}: {
  /** The chat's key (`tool:id`), or null for a chat not started yet. Replies are counted per chat, so
   * the last count seen is kept per chat: switching to another chat never looks like a finished reply. */
  chatKey: string | null;
  source: string | null;
  model: string;
  claudeCodeEngine: boolean;
  running: boolean;
  doneCount: number;
}) {
  const key = chatKey ?? "new";
  const seen = useRef<{ key: string; count: number }>({ key, count: doneCount });
  useEffect(() => {
    if (seen.current.key !== key) {
      // A different chat came on screen: remember where its count stands, apply nothing.
      seen.current = { key, count: lastDone.get(key) ?? doneCount };
    }
    if (doneCount === seen.current.count) return;
    seen.current.count = doneCount;
    lastDone.set(key, doneCount);
    if (running || source !== "ollama" || !claudeCodeEngine || !model) return;
    // "Model default": nothing was asked for, so the server's own idle time stays.
    const keepAlive = getModelOptions().keepAlive;
    if (keepAlive === null) return;
    api.ollamaApplyKeepAlive(model, keepAlive).catch(() => {
      /* the model stays loaded for Ollama's own idle time */
    });
  }, [key, doneCount, running, source, model, claudeCodeEngine]);
}
