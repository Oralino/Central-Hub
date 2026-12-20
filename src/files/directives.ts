// Reply text helpers (T-121): cleaning Codex `name{json}` embed lines into file cards,
// fencing bare question JSON lines so they render as question cards, and resolving local picture
// paths without truncating percent-encoded `#` or `?` characters. Pure, so `npm test` covers it.

const EMBED = /([\w-]+)(\{[^]*\})/g;

/** The reply text with Codex embed lines turned into file paths or left out. */
export function cleanEmbeds(text: string): string {
  if (!text.includes("")) return text;
  return text.replace(EMBED, (_all, _name: string, json: string) => {
    try {
      const v = JSON.parse(json) as { path?: unknown };
      if (typeof v.path === "string" && v.path.trim() && !/[`\n]/.test(v.path)) return `\`${v.path.trim()}\``;
    } catch {
      // Not JSON: nothing to show.
    }
    return "";
  });
}

/**
 * A question a small model wrote as bare JSON on a line of its own, without the ```question fence
 * (T-121, seen with a local model): fenced, so it becomes the same question card. Only a line that is
 * nothing but a question object counts, and never inside a code block.
 */
export function fenceBareQuestions(text: string, isQuestion: (json: string) => boolean): string {
  if (!text.includes('"question') || !text.includes('"options"')) return text;
  let inFence = false;
  return text
    .split("\n")
    .map((line) => {
      if (/^\s*(```|~~~)/.test(line)) inFence = !inFence;
      const t = line.trim();
      if (inFence || !t.startsWith("{") || !t.endsWith("}") || !t.includes('"question') || !t.includes('"options"'))
        return line;
      return isQuestion(t) ? `\`\`\`question\n${t}\n\`\`\`` : line;
    })
    .join("\n");
}

/**
 * A local picture path from Markdown (`./out/a.png`, `file:///D:/w/chart%231.png?v=2#top`).
 * Strips real query/fragment suffixes before decoding so encoded `%23` (`#`) and `%3F` (`?`)
 * inside filenames stay intact.
 */
export function localImagePath(src: string): string {
  let path = src.replace(/^file:\/\/\/?/i, (m) => (m.length === 8 ? "" : "/"));
  path = path.replace(/[?#].*$/, "");
  try {
    return decodeURIComponent(path);
  } catch {
    // Not percent-encoded: keep it.
    return path;
  }
}
