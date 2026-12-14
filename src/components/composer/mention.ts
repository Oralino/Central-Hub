// `@` file mentions in the composer (T-089).
import type { ChatFile } from "../../chats/composerApi";

/** The `@word` the caret is in, if any: where it starts and what follows the `@`. */
export function mentionAt(text: string, caret: number): { start: number; query: string } | null {
  const before = text.slice(0, caret);
  const m = /(^|\s)@([^\s@]*)$/.exec(before);
  if (!m) return null;
  return { start: before.length - m[2].length - 1, query: m[2] };
}

/** Lower is better; -1 when the query does not match at all. */
function score(path: string, q: string): number {
  const p = path.toLowerCase();
  const base = p.slice(p.lastIndexOf("/") + 1);
  if (base.startsWith(q)) return 0;
  if (base.includes(q)) return 1;
  if (p.includes(q)) return 2;
  let at = 0;
  for (const ch of q) {
    at = p.indexOf(ch, at);
    if (at < 0) return -1;
    at += 1;
  }
  return 3;
}

/** Fuzzy match: name prefix, name part, path part, then letters in order. With no query, the
 * most recently changed files. */
export function fuzzyFiles(files: ChatFile[], query: string, limit = 8): ChatFile[] {
  const q = query.toLowerCase();
  if (!q) return files.slice(0, limit);
  return files
    .map((f) => ({ f, s: score(f.path, q) }))
    .filter((x) => x.s >= 0)
    .sort((a, b) => a.s - b.s || a.f.path.length - b.f.path.length || b.f.modifiedMs - a.f.modifiedMs)
    .slice(0, limit)
    .map((x) => x.f);
}

/** The text that goes into the message for a picked file: `@path`, or the path in backticks
 * when it holds a space. */
export function mentionText(path: string): string {
  return /\s/.test(path) ? `\`${path}\`` : `@${path}`;
}
