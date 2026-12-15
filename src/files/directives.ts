// Codex embed lines (T-121): Codex writes `name{json}` for things its own app
// draws inline, such as `visualize{"path":".../chart.html"}` for an HTML chart. The hub has no such
// embeds, so a line that names a file becomes that path on a line of its own (a file card, like
// any other model's file), and any other embed is dropped. Pure, so `npm test` covers it.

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
  if (!text.includes('"question')) return text;
  let inFence = false;
  return text
    .split("\n")
    .map((line) => {
      if (/^\s*(```|~~~)/.test(line)) inFence = !inFence;
      const t = line.trim();
      if (inFence || !t.startsWith("{") || !t.endsWith("}") || !t.includes('"question')) return line;
      return isQuestion(t) ? `\`\`\`question\n${t}\n\`\`\`` : line;
    })
    .join("\n");
}
