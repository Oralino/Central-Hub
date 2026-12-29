// What Central's own Gemini chat shows and can do (T-210). `useGeminiChat` fills it from Google's
// hidden page; `GeminiChatScreen` draws it. Pure types and helpers, tested in tests/geminiweb/.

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
  newChat: () => void;
  openChat: (id: string) => void;
  /** Reads the page again after "changed" or "error". */
  reload: () => void;
}

/** How long Google's page may take to show its message box before Central says it has changed. */
export const READY_WAIT_MS = 20_000;

/** What the screen shows for a reading of the page, `sinceMs` after it started loading. */
export function statusOf(page: GeminiPage | null, sinceMs: number): GeminiStatus {
  if (page && !page.onGemini) return "signed_out";
  if (page?.signedOut && !page.signedIn) return "signed_out";
  if (page?.ready && (page.signedIn || sinceMs > READY_WAIT_MS)) return "chat";
  return sinceMs > READY_WAIT_MS ? "changed" : "loading";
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
