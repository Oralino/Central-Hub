// What fills a chat's context window, in the few parts the Context card shows (T-151). Free of React,
// so the grouping can be tested on its own.
import type { ChatContextInfo } from "../chats/api";

export interface ContextPart {
  id: "system" | "connectors" | "rules" | "messages";
  label: string;
  tokens: number;
  /** Bar and dot colour. In this order neighbours stay apart for colour-blind readers in every theme. */
  ink: string;
}

const PARTS: Omit<ContextPart, "tokens">[] = [
  { id: "system", label: "System and tools", ink: "bg-chart-4" },
  { id: "connectors", label: "Connectors", ink: "bg-chart-2" },
  { id: "rules", label: "Rules and skills", ink: "bg-chart-3" },
  { id: "messages", label: "Messages", ink: "bg-chart-6" },
];

/** The part one of Claude Code's own categories belongs to; a new kind counts as system. */
function partOf(category: string): ContextPart["id"] {
  if (/^messages$/i.test(category)) return "messages";
  if (/^mcp\b/i.test(category)) return "connectors";
  if (/memory|rules|skills|agents|commands/i.test(category)) return "rules";
  return "system";
}

/**
 * The parts with tokens in them, in the bar's order: fixed ones first, so Messages grows into the free
 * space. Uses what Claude Code reported when it did. Else the hub knows only two parts: the text of the
 * messages, and all the rest (files read, tool results, instructions), so they are named that way.
 */
export function contextParts(
  info: Pick<ChatContextInfo, "categories" | "systemTokens" | "messagesTokens">,
): ContextPart[] {
  const tokens = { system: 0, connectors: 0, rules: 0, messages: 0 };
  const reported = !!info.categories?.length;
  if (info.categories?.length) for (const c of info.categories) tokens[partOf(c.name)] += c.tokens;
  else {
    tokens.system = info.systemTokens;
    tokens.messages = info.messagesTokens;
  }
  const label = (p: (typeof PARTS)[number]) =>
    reported ? p.label : p.id === "messages" ? "Chat text" : "Everything else";
  return PARTS.map((p) => ({ ...p, label: label(p), tokens: tokens[p.id] })).filter((p) => p.tokens > 0);
}

/** A share as text: "<1%" for a part too small to round to a whole percent. */
export function shareText(tokens: number, of: number): string {
  if (of <= 0 || tokens <= 0) return "";
  const pct = (tokens / of) * 100;
  return pct < 0.5 ? "<1%" : `${Math.round(pct)}%`;
}
