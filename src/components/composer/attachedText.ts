// The file list the hub adds under a message for Claude Code, and reading it back (T-089). Pure text
// helpers, kept apart from `attachments.ts` so they carry no Tauri or browser imports.
import type { Attachment } from "./attachments";

/** The line that introduces the file list the hub adds under a message (see `withAttachments`). */
const ATTACHED_HEADER = "Attached files (saved in this chat's folder, open them with your file tools):";

/** The message with the saved files listed under it. Read back by `splitAttached`. */
export function withAttachments(text: string, list: Attachment[]): string {
  const paths = list.filter((a) => a.state === "ready" && a.path).map((a) => `- ${a.path}`);
  if (paths.length === 0) return text;
  return `${text}\n\n${ATTACHED_HEADER}\n${paths.join("\n")}`;
}

const ATTACHED_TAIL = new RegExp(
  `(?:^|\\n\\n)${ATTACHED_HEADER.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\n((?:- \\.hub-attachments/[^\\n]+\\n?)+)$`,
);

/** A saved file's name as the owner knew it: the path without its folder and time stamp. */
export function attachmentDisplayName(path: string): string {
  return (path.split("/").pop() ?? path).replace(/^\d{13}-/, "");
}

/** Splits a message into what the owner typed and the files the hub listed under it, so a sent
 * message (live or read back from history) shows file chips instead of the instruction text. */
export function splitAttached(text: string): { text: string; files: { path: string; name: string }[] } {
  const m = ATTACHED_TAIL.exec(text);
  if (!m) return { text, files: [] };
  const files = m[1]
    .split("\n")
    .filter(Boolean)
    .map((l) => l.slice(2))
    .map((path) => ({ path, name: attachmentDisplayName(path) }));
  return { text: text.slice(0, m.index), files };
}
