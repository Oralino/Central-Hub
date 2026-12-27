// The phone app's addresses (T-189): `#/chat/claude/<id>` and so on, so Back, a notification and a
// reload all land on the right screen. Read by PhoneApp; built by every screen that links.
import type { ChatTool } from "../chats/api";

export type PhoneTab = "home" | "chats" | "jobs" | "needs" | "more";

export type Route =
  | { screen: PhoneTab }
  | { screen: "chat"; tool: ChatTool; id: string }
  | { screen: "tools"; tool: ChatTool; id: string }
  | { screen: "new-chat" }
  | { screen: "install" }
  | { screen: "job"; jobId: string; taskId: string | null }
  | { screen: "usage" | "roster" | "extensions" | "computer" | "phone" }
  | { screen: "settings"; section: string | null };

const PLAIN = new Set([
  "home",
  "chats",
  "jobs",
  "needs",
  "more",
  "new-chat",
  "install",
  "usage",
  "roster",
  "extensions",
  "computer",
  "phone",
]);

/** Reads a location hash; anything unknown is Home. */
export function readRoute(hash: string): Route {
  // The PC's QR code, scanned by a phone that is paired already.
  if (hash.startsWith("#pair=")) return { screen: "install" };
  const parts = hash
    .replace(/^#\/?/, "")
    .split("/")
    .map((part) => {
      try {
        return decodeURIComponent(part);
      } catch {
        return "";
      }
    });
  const [screen, a, b] = parts;
  if ((screen === "chat" || screen === "tools") && a && b) return { screen, tool: a as ChatTool, id: b };
  if (screen === "job" && a) return { screen, jobId: a, taskId: b || null };
  if (screen === "settings") return { screen, section: a || null };
  if (PLAIN.has(screen)) return { screen } as Route;
  return { screen: "home" };
}

export const chatHref = (chat: { tool: string; id: string }) => `#/chat/${chat.tool}/${encodeURIComponent(chat.id)}`;
export const toolsHref = (chat: { tool: string; id: string }) => `#/tools/${chat.tool}/${encodeURIComponent(chat.id)}`;
export const jobHref = (jobId: string, taskId?: string | null) =>
  `#/job/${encodeURIComponent(jobId)}${taskId ? `/${encodeURIComponent(taskId)}` : ""}`;

/** The tab a screen belongs to, and where its Back button goes when there is no history. */
export function parentOf(route: Route): PhoneTab {
  switch (route.screen) {
    case "chat":
    case "tools":
    case "new-chat":
      return "chats";
    case "job":
      return "jobs";
    case "home":
    case "chats":
    case "jobs":
    case "needs":
    case "more":
      return route.screen;
    default:
      return "more";
  }
}
