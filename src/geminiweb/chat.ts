// What Central's own Gemini chat shows and can do (T-210). `useGeminiChat` fills it from Google's
// hidden page; `GeminiChatScreen` draws it. Pure types and helpers, tested in tests/geminiweb/.

import type { IconName } from "../ui/icons";

/** Google's own pages in Gemini's menu. src-tauri/src/gemini_web/mod.rs allows the same paths. */
export interface GeminiSection {
  path: string;
  label: string;
  icon: IconName;
}
export const SEARCH = "/search";
export const SECTIONS: GeminiSection[] = [
  { path: SEARCH, label: "Search chats", icon: "search" },
  { path: "/agent", label: "Agent", icon: "robot" },
  { path: "/library", label: "Library", icon: "layers" },
  { path: "/image", label: "Images", icon: "image" },
  { path: "/scheduled", label: "Scheduled", icon: "clock" },
  { path: "/students", label: "Students", icon: "document" },
];
/** What Google keeps under More. */
export const MORE_SECTIONS: GeminiSection[] = [
  { path: "/customize", label: "Customize", icon: "settings" },
  { path: "/videos", label: "Videos", icon: "play" },
  { path: "/labs", label: "Labs", icon: "bolt" },
];
export const notebookPath = (id: string) => (id === "create" ? "/notebooks/create" : `/notebook/${id}`);

/** The heading over an open section. */
export function sectionTitle(path: string, notebooks: GeminiChatRow[]): string {
  if (path === notebookPath("create")) return "New notebook";
  return (
    [...SECTIONS, ...MORE_SECTIONS].find((s) => s.path === path)?.label ??
    notebooks.find((n) => notebookPath(n.id) === path)?.title ??
    "Notebook"
  );
}

/** The menu entry for the page's address, or null when it isn't one (a chat, for example). */
export function sectionAt(path: string | null): string | null {
  const clean = (path ?? "").replace(/^\/u\/\d+/, "");
  const fixed = [...SECTIONS, ...MORE_SECTIONS].find((s) => clean === s.path || clean.startsWith(`${s.path}/`));
  if (fixed) return fixed.path;
  if (clean === notebookPath("create")) return clean;
  return /^\/notebook\/[\w-]+/.exec(clean)?.[0] ?? null;
}

export interface GeminiMessage {
  role: "user" | "gemini";
  /** Markdown for Gemini's replies, plain text for the owner's messages. */
  text: string;
}

export interface GeminiChatRow {
  id: string;
  title: string;
}

export interface GeminiMode {
  id: string;
  label: string;
  /** The model behind it, such as "Neon", or a short description. */
  detail: string;
  current: boolean;
  /** False when the owner's plan doesn't include it. */
  available: boolean;
}

/** One reading of Google's page, as src-tauri/src/gemini_web/page.js returns it. */
export interface GeminiPage {
  /** False on Google's sign-in and account pages. */
  onGemini: boolean;
  signedIn: boolean;
  signedOut: boolean;
  /** The message box is there. */
  ready: boolean;
  /** The text of a Google dialog that covers the page, if any. */
  dialog: string | null;
  chatId: string | null;
  title: string | null;
  messages: GeminiMessage[];
  replying: boolean;
  /** The picked mode's label, such as "Auto". */
  mode: string | null;
  chats: GeminiChatRow[];
  notebooks: GeminiChatRow[];
  /** The page's address without the site, such as "/image". */
  path: string;
}

/** loading: Google's page is starting. signed_out: the owner has to sign in. changed: Central can't
 * find what it needs on the page. error: the page couldn't be opened. chat: ready to use. */
export type GeminiStatus = "loading" | "signed_out" | "changed" | "error" | "chat";

export interface GeminiChat {
  status: GeminiStatus;
  /** Why the page couldn't be opened (status "error"). */
  error: string | null;
  /** Something the last action ran into, in words for the owner; the message stays in the box. */
  notice: string | null;
  clearNotice: () => void;
  messages: GeminiMessage[];
  /** The owner's message on its way, until Google's page shows it. */
  pending: string | null;
  replying: boolean;
  chatId: string | null;
  title: string | null;
  chats: GeminiChatRow[];
  notebooks: GeminiChatRow[];
  signedIn: boolean;
  path: string | null;
  mode: string | null;
  /** Null until `loadModes` answered. */
  modes: GeminiMode[] | null;
  loadModes: () => void;
  setMode: (id: string) => void;
  /** True once Google's page took the message; false leaves it for the owner to try again. */
  send: (text: string) => Promise<boolean>;
  stop: () => void;
  /** Asks Gemini for its last reply again. */
  retry: () => void;
  /** Google gives a chat in parts of PART exchanges; there may be older ones to load. */
  canLoadOlder: boolean;
  loadingOlder: boolean;
  loadOlder: () => void;
  newChat: () => void;
  openChat: (id: string) => void;
  /** Back to the chat that was open before one of Google's sections. */
  backToChat: () => void;
  openSection: (path: string) => void;
  /** Reads the page again after "changed" or "error". */
  reload: () => void;
}

/** The lists of a new reading. Google drops its side menu, or only the titles in it, on a narrow
 * page, so what an earlier reading knew stays. */
export function keepRows(now: GeminiChatRow[], before: GeminiChatRow[], untitled: string): GeminiChatRow[] {
  if (!now.length) return before;
  const known = new Map(before.map((r) => [r.id, r.title]));
  return now.map((r) => ({ id: r.id, title: r.title || known.get(r.id) || untitled }));
}

/** How many exchanges Google's page loads at a time. */
export const PART = 10;

/** How long Google's page may take to show its message box before Central says it has changed. */
export const READY_WAIT_MS = 20_000;

/** Google's message box may be gone this long, as when it swaps chats, before the screen reacts. */
export const BLINK_MS = 2000;

/** What the screen shows for a reading of the page. `sinceMs`: since the page started loading, or
 * since the chat was last there (`hadChat`). */
export function statusOf(page: GeminiPage | null, sinceMs: number, hadChat = false): GeminiStatus {
  if (page && !page.onGemini) return "signed_out";
  if (page?.signedOut && !page.signedIn) return "signed_out";
  if (page?.ready && (page.signedIn || sinceMs > READY_WAIT_MS)) return "chat";
  if (hadChat && sinceMs < BLINK_MS) return "chat";
  return sinceMs > READY_WAIT_MS ? "changed" : "loading";
}

/** Why an action didn't work, as src-tauri/src/gemini_web/chat.rs names it. */
export type GeminiFailure = "dialog" | "changed" | "unsure" | "too_long" | "unavailable" | "none" | "moved";

/** What the owner reads when an action didn't work. Says whether anything was sent. */
export function noticeFor(action: string, reason: string | undefined): string {
  const sending = action === "send";
  if (reason === "too_long") return "This message is too long for Gemini. Nothing was sent.";
  if (reason === "unsure")
    return "Google's page didn't confirm this message. Check the chat there before you send it again.";
  if (reason === "moved") return "Google's page was at another chat. Nothing was sent; send it again.";
  if (reason === "dialog") return "Google's page is showing a message that needs your answer first. Nothing was sent.";
  if (reason === "unavailable") return "Gemini doesn't offer that model right now.";
  if (sending)
    return "Central couldn't send this through Google's page. Nothing was sent, and your message is still here.";
  if (action === "stop") return "Central couldn't stop the reply. Use Google's page to stop it.";
  if (action === "retry") return "Central couldn't ask for the reply again. Use Google's page for it.";
  return "Central couldn't do that on Google's page. Use the page itself for now.";
}

/** The first message of a Central chat that goes on from a Gemini reply. The reply is quoted as
 * Gemini's words, so the next model doesn't take it for the owner's instructions. */
export function continuePrompt(question: string | null, reply: string): string {
  const quote = (s: string) =>
    s
      .trim()
      .split("\n")
      .map((l) => (l ? `> ${l}` : ">"))
      .join("\n");
  const asked = question?.trim() ? `I asked Gemini:\n\n${quote(question)}\n\nIt replied:` : "Gemini replied:";
  return `${asked}\n\n${quote(reply)}\n\nContinue from here: `;
}
