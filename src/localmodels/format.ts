// The words and the order of importance for local models (T-232), kept free of React so they can be
// tested on their own. Used by ModelsButton (the rail's button and its pop-up).
import type { LocalModelStatus } from "./api";

/** The model whose state the rail's button shows, or null when none is loaded. */
export function leadModel(models: LocalModelStatus[]): LocalModelStatus | null {
  return models[0] ?? null;
}

/** A state as the button and the pop-up write it. */
export function stateWord(model: LocalModelStatus | null): string {
  return model?.state ?? "No model";
}

/** "Strata, about 32 GB of memory, 128K context". */
export function factsLine(model: LocalModelStatus): string {
  return model.source;
}

/** Who uses it, or what happens next. */
export function useLine(model: LocalModelStatus, _now: number, _currentChat: string | null): string {
  return model.error ?? "";
}
