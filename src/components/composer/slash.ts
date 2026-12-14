// Slash commands in the composer (T-089). Hub commands run in the Hub; skills and project
// commands are sent to Claude Code as the command; anything else is not sent.
import type { ComposerCommand } from "../../chats/composerApi";

export type SlashGroup = "hub" | "skill" | "command";

export interface SlashEntry {
  name: string;
  group: SlashGroup;
  description: string;
  scope?: "user" | "project";
}

/** Commands the Hub runs itself, and leaves a result card for. */
export const HUB_COMMANDS: SlashEntry[] = [
  { name: "compact", group: "hub", description: "Shrink this chat's context" },
  { name: "handoff", group: "hub", description: "Carry this chat into a new one" },
  { name: "clear", group: "hub", description: "Delete this chat's messages and start over" },
  { name: "context", group: "hub", description: "Show what fills this chat's context" },
];

export function toEntries(list: ComposerCommand[]): SlashEntry[] {
  return list.map((c) => ({ name: c.name, group: c.kind, description: c.description, scope: c.scope }));
}

/** What the owner has typed after a leading `/`, while the draft is still only a command name. */
export function slashQuery(draft: string): string | null {
  const m = /^\/([\w:.-]*)$/.exec(draft);
  return m ? m[1] : null;
}

/** A draft that starts with a command: `/name` then nothing or whitespace. A path such as
 * `/tmp/log.txt is huge` is not a command. */
export function parseSlash(draft: string): { name: string; args: string } | null {
  const m = /^\/([\w:.-]+)(?:\s+([\s\S]*))?$/.exec(draft.trimEnd());
  return m ? { name: m[1], args: (m[2] ?? "").trim() } : null;
}

function distance(a: string, b: string): number {
  const prev = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    let diag = prev[0];
    prev[0] = i;
    for (let j = 1; j <= b.length; j++) {
      const keep = prev[j];
      prev[j] = Math.min(prev[j] + 1, prev[j - 1] + 1, diag + (a[i - 1] === b[j - 1] ? 0 : 1));
      diag = keep;
    }
  }
  return prev[b.length];
}

/** The known name nearest to `name`, or null when nothing is close. */
export function closestCommand(name: string, entries: SlashEntry[]): string | null {
  const n = name.toLowerCase();
  let best: { name: string; score: number } | null = null;
  for (const e of entries) {
    const c = e.name.toLowerCase();
    // A prefix or substring match beats edit distance: "revi" is clearly "review".
    const score = c.startsWith(n) ? 0 : c.includes(n) || n.includes(c) ? 1 : distance(n, c);
    if (score <= Math.max(2, Math.floor(n.length / 3)) && (!best || score < best.score)) {
      best = { name: e.name, score };
    }
  }
  return best?.name ?? null;
}

/** The known command a mistyped name was most likely meant to be, or null. Edit distance only: a name
 * that merely contains or starts like a known one (`/code-review` next to `review`, `/api` next to
 * `claude-api`) is a different command, not a typo, and is never refused. */
export function likelyTypoOf(name: string, entries: SlashEntry[]): string | null {
  const n = name.toLowerCase();
  if (n.length < 4) return null;
  let best: { name: string; d: number } | null = null;
  for (const e of entries) {
    const c = e.name.toLowerCase();
    if (c === n || Math.abs(c.length - n.length) > 1) continue;
    const d = distance(n, c);
    const limit = n.length >= 6 ? 2 : 1;
    if (d <= limit && (!best || d < best.d)) best = { name: e.name, d };
  }
  return best?.name ?? null;
}

/** Entries matching what was typed: name prefix first, then names containing it. */
export function filterEntries(entries: SlashEntry[], query: string): SlashEntry[] {
  const q = query.toLowerCase();
  if (!q) return entries;
  const starts = entries.filter((e) => e.name.toLowerCase().startsWith(q));
  const has = entries.filter((e) => !e.name.toLowerCase().startsWith(q) && e.name.toLowerCase().includes(q));
  return [...starts, ...has];
}
