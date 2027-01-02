// Which local models are in memory and who uses them (T-232): mirrors `src-tauri/src/local_models.rs`.
import { invoke } from "@tauri-apps/api/core";
import type { LocalSourceId } from "../chats/api";

/** "waiting": a subagent needs it and the owner has to start the load. */
export type LocalModelState = "waiting" | "failed" | "loading" | "unloading" | "inUse" | "loaded";

/** Something working with a local model now. */
export interface LocalModelUser {
  /** The run's, subagent's or job agent's id; a subagent's is its `Subagent.id`. */
  id: string;
  kind: "chat" | "subagent" | "job" | "handoff";
  /** The member's name or the job's title; empty for a chat or the handoff writer. */
  name: string;
  /** The chat's `chatKey`, for a chat's own reply. */
  chat: string | null;
  sinceMs: number | null;
}

export interface LocalModelStatus {
  source: LocalSourceId;
  model: string;
  state: LocalModelState;
  /** When the load or unload began, or when it failed. */
  sinceMs: number | null;
  /** GB. Ollama's is measured; Strata's is its own estimate of the need. */
  memoryGb: number | null;
  contextTokens: number | null;
  /** When it unloads by itself; null for never, unknown or in use. */
  unloadsAtMs: number | null;
  /** False for a model started in the Strata app, which Central never stops. */
  canUnload: boolean;
  error: string | null;
  users: LocalModelUser[];
}

export interface LocalModels {
  /** Ollama or Strata is installed, so the button has a use. */
  available: boolean;
  models: LocalModelStatus[];
}

export const localModels = () => invoke<LocalModels>("local_models");
/** Rejects while something uses the model. */
export const unloadLocalModel = (source: LocalSourceId, model: string) =>
  invoke<void>("unload_local_model", { source, model });
