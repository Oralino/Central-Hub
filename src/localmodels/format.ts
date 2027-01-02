// The words and the order of importance for local models (T-232), kept free of React so they can be
// tested on their own. Used by ModelsButton (the rail's button and its pop-up).
import type { LocalSourceId } from "../chats/api";
import type { LocalModelState, LocalModelStatus, LocalModelUser } from "./api";

/** States the rail's button shows in order of importance; the first one found wins a tie. */
const IMPORTANCE: LocalModelState[] = ["waiting", "failed", "loading", "unloading", "inUse", "loaded"];

/** A state as the button and the pop-up write it. */
const STATE_WORDS: Record<LocalModelState, string> = {
  waiting: "Needs you",
  failed: "Failed",
  loading: "Loading",
  unloading: "Unloading",
  inUse: "In use",
  loaded: "Loaded",
};

/** States where a memory reading says something about right now. */
const MEMORY_STATES: LocalModelState[] = ["loading", "inUse", "loaded", "unloading"];

/** The name of each source in a line of facts; anything else keeps its own id. */
const SOURCE_WORDS: Partial<Record<LocalSourceId, string>> = { ollama: "Ollama", strata: "Strata" };

/** The model whose state the rail's button shows, or null when none is loaded. */
export function leadModel(models: LocalModelStatus[]): LocalModelStatus | null {
  for (const state of IMPORTANCE) {
    const found = models.find((model) => model.state === state);
    if (found) return found;
  }
  return null;
}

/** A state as the button and the pop-up write it, or "No model" for none. */
export function stateWord(model: LocalModelStatus | null): string {
  return model === null ? "No model" : STATE_WORDS[model.state];
}

/** Where it comes from, how much memory it holds and how large its context is, as one line. */
export function factsLine(model: LocalModelStatus): string {
  const parts: string[] = [SOURCE_WORDS[model.source] ?? model.source];
  if (model.memoryGb !== null && MEMORY_STATES.includes(model.state)) {
    // Ollama measures what it holds; Strata only estimates what a model would need.
    const memory = model.source === "strata" ? `about ${Math.round(model.memoryGb)}` : model.memoryGb.toFixed(1);
    parts.push(`${memory} GB of memory`);
  }
  if (model.contextTokens !== null) {
    parts.push(`${Math.round(model.contextTokens / 1024)}K context`);
  }
  return parts.join(", ");
}

/** Who uses it, or what happens next, as the one line under the state. */
export function useLine(model: LocalModelStatus, now: number, currentChat: string | null): string {
  const who = whoPhrase(model.users, currentChat, true);
  switch (model.state) {
    case "waiting":
      return `${who ?? "A subagent"} needs it loaded`;
    case "failed":
      return model.error ?? "It didn't load.";
    case "loading": {
      const spent = model.sinceMs === null ? null : clock(now - model.sinceMs);
      const waiting = whoPhrase(model.users, currentChat, false);
      if (waiting === null) return spent === null ? "Loading now" : `Loading for ${spent}`;
      return spent === null ? `For ${waiting}` : `For ${waiting}, ${spent}`;
    }
    case "unloading":
      return "Freeing memory";
    case "inUse": {
      const user = model.users[0];
      if (!user) return "Working";
      const head = who ?? "Working";
      return user.sinceMs === null ? head : `${head}, ${clock(now - user.sinceMs)}`;
    }
    default: {
      // Central can't see who uses a model the owner started in the Strata app, nor stop it.
      if (!model.canUnload) return "Started in Strata, so it is unloaded there";
      // "loaded": either it stays in memory or it leaves on its own.
      if (model.unloadsAtMs === null) return "Not in use, stays loaded";
      const left = model.unloadsAtMs - now;
      const minutes = Math.ceil(left / 60000);
      if (minutes > 1) return `Not in use, unloads in ${minutes} min`;
      return `Not in use, unloads in ${left < 60000 ? "under a minute" : "1 min"}`;
    }
  }
}

/** The first user as words, plus " and 1 other" when more are using it; null when nobody is.
 * `caps` writes the plain phrases in lower case for the lines that begin with "For "; a member's name keeps
 * its capitals either way. */
function whoPhrase(users: LocalModelUser[], currentChat: string | null, caps: boolean): string | null {
  const first = users[0];
  if (!first) return null;
  const word = (upper: string, lower: string) => (caps ? upper : lower);
  let text: string;
  switch (first.kind) {
    case "chat":
      text =
        first.chat !== null && first.chat === currentChat
          ? word("This chat", "this chat")
          : word("Another chat", "another chat");
      break;
    case "subagent":
      text = first.name === "" ? word("A subagent", "a subagent") : first.name;
      break;
    case "job":
      text = `Build job: ${first.name}`;
      break;
    default:
      text = word("Chat handoff", "chat handoff");
      break;
  }
  const others = users.length - 1;
  return others > 0 ? `${text} and ${others} other${others === 1 ? "" : "s"}` : text;
}

/** Milliseconds as "m:ss", or "h:mm:ss" past an hour; never below zero. */
function clock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = String(total % 60).padStart(2, "0");
  return hours === 0 ? `${minutes}:${seconds}` : `${hours}:${String(minutes).padStart(2, "0")}:${seconds}`;
}
