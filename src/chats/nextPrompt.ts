/** Next-message suggestion (T-101): with the Settings switch on, the chat's own model ends its final
 * reply with `<next-prompt>…</next-prompt>` (the instruction is in `chats/next_prompt.rs`). The chat
 * hides that line and the chat box shows it as the suggestion. No extra model call. */

const TAG = /<next-prompt>([\s\S]*?)<\/next-prompt>/g;
/** While a reply streams: a tag not closed yet, or its opening still arriving (`<next-pr`). */
const OPEN_TAG = "<next-prompt>";
const OPEN_TAIL = /<next-prompt>(?![\s\S]*<\/next-prompt>)[\s\S]*$/;
const MAX_CHARS = 160;
const NOTE_OPEN = "<hub-note>";
const NOTE_CLOSE = "</hub-note>";

/** The line a new chat's model names it with (T-186). `chats/names.rs` reads it and has the same rule. */
const TITLE_OPEN = "<chat-title>";
const TITLE_CLOSE = "</chat-title>";
/** How much a model may say before that line. */
const LEAD_CHARS = 200;

/** Where the title line is: it opens the reply, or follows a short lead-in on a line of its own. A tag
 * quoted in a sentence or in code is not one. While `live`, also one that is still arriving. */
function findTitle(text: string, live: boolean): [start: number, end: number] | null {
  let start = text.indexOf(TITLE_OPEN);
  if (start < 0 && live) {
    const lt = text.lastIndexOf("<");
    if (lt >= 0 && TITLE_OPEN.startsWith(text.slice(lt))) start = lt;
  }
  if (start < 0) return null;
  const close = text.indexOf(TITLE_CLOSE, start);
  if (close < 0 && !live) return null;
  const end = close < 0 ? text.length : close + TITLE_CLOSE.length;
  const lead = text.slice(0, start);
  if (lead.trim() !== "") {
    const ownLine = /\n[ \t]*$/.test(lead) && /^[ \t\r]*(\n|$)/.test(text.slice(end));
    if (!ownLine || [...lead].length > LEAD_CHARS || lead.includes("```")) return null;
  }
  return [start, end];
}

function stripTitle(text: string, live: boolean): string {
  const at = findTitle(text, live);
  if (!at) return text;
  return [text.slice(0, at[0]).trim(), text.slice(at[1]).trimStart()].filter(Boolean).join("\n\n");
}

/** Strips a partial `<next-prompt>` opening tag at the end of a streaming reply (e.g. `<next-pr`).
 * Called by `stripNextPrompt` only while `live` is true. */
function stripPartialOpen(text: string): string {
  const lt = text.lastIndexOf("<");
  if (lt === -1) return text;
  const tail = text.slice(lt);
  return tail.length < OPEN_TAG.length && OPEN_TAG.startsWith(tail) ? text.slice(0, lt) : text;
}

/** The reply as shown, without its title line and `<next-prompt>` lines. A finished reply loses only
 * complete tags, so a reply that merely mentions the tag keeps its text; a live one also hides a tag still arriving. */
export function stripNextPrompt(reply: string, live = false): string {
  if (!reply.includes("<")) return reply;
  const text = stripTitle(reply, live);
  let out = text.replace(TAG, "");
  if (live) out = stripPartialOpen(out.replace(OPEN_TAIL, ""));
  return out === text ? text : out.trimEnd();
}

/** The suggestion in a finished reply: the last complete `<next-prompt>` with text, cleaned. Null when
 * there is none, it says NONE, it echoes the instruction's placeholder, or it is too long. */
export function nextPromptOf(text: string): string | null {
  let found: string | null = null;
  for (const m of text.matchAll(TAG)) found = m[1];
  if (found === null) return null;
  const line = found
    .split("\n")
    .map((l) => l.trim())
    .find((l) => l !== "");
  if (!line) return null;
  const clean = line.replace(/^["'`“”]+|["'`“”]+$/g, "").trim();
  if (!clean || /^(none|message)\.?$/i.test(clean) || clean.length > MAX_CHARS) return null;
  return clean;
}

/** A user message as typed: the trailing `<hub-note>` the hub added for models without a system prompt
 * is removed (Antigravity keeps it in its own history). Same rule as `next_prompt::strip_note`. */
export function stripHubNote(text: string): string {
  const trimmed = text.trimEnd();
  const i = trimmed.lastIndexOf(NOTE_OPEN);
  return i >= 0 && trimmed.endsWith(NOTE_CLOSE) ? text.slice(0, i).trimEnd() : text;
}
