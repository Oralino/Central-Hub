// What a Strata model's load settings are and how they read (T-141, T-160). Pure, tested in
// tests/strata/loadSettings.test.ts; used by LoadRows, the load dialog and the Roster's member form.
import type { MemorySnapshot } from "../system/api";
import type { SavedLoad, StrataModel } from "./api";

/** The settings a model starts with while the owner has saved none. */
export function freshLoad(id: string): SavedLoad {
  return {
    auto: false,
    options: { id, context: "64k", drafting: "auto", loop: false, vision: false, leaveRoom: true },
  };
}

/** Drops what the model can't do, so a setting carried over from another one is never sent. */
export function fitTo(model: StrataModel, load: SavedLoad): SavedLoad {
  const { loop, vision } = load.options;
  return {
    ...load,
    options: { ...load.options, id: model.id, loop: model.loop && loop, vision: model.images && vision },
  };
}

export function sameLoad(a: SavedLoad, b: SavedLoad): boolean {
  const { id, context, drafting, loop, vision, leaveRoom } = a.options;
  const o = b.options;
  return (
    a.auto === b.auto &&
    id === o.id &&
    context === o.context &&
    drafting === o.drafting &&
    loop === o.loop &&
    vision === o.vision &&
    leaveRoom === o.leaveRoom
  );
}

/** The settings in one sentence. */
export function loadSentence({ auto, options: o }: SavedLoad): string {
  const parts = [
    auto ? "Loads by itself when a chat needs it" : "Asks you before it loads",
    `with ${o.context.toUpperCase()} context`,
    o.leaveRoom ? "leaving room for your work" : "at full performance",
    o.loop && "looping twice",
    o.vision && "reading pictures",
  ];
  return `${parts.filter(Boolean).join(", ")}.`;
}

const gb = (mb: number) => (mb / 1024).toFixed(1);

/** What the model needs and what is free; `memory` is null until it is read. */
export function memorySentence(model: StrataModel, memory: MemorySnapshot | null): string {
  const needs = `Needs ${Math.round(model.fitGb)} GB of memory.`;
  if (!memory) return needs;
  const ram = `${gb(memory.ramFreeMb)} GB of RAM`;
  if (memory.gpus.length === 0) return `${needs} Free now: ${ram}.${memory.gpuNote ? ` ${memory.gpuNote}` : ""}`;
  const graphics = memory.gpus.reduce((sum, g) => sum + g.freeMb, 0);
  return `${needs} Free now: ${gb(graphics)} GB of graphics memory and ${ram}.`;
}
