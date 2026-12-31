// Groups a chat's messages into blocks for the transcript (T-097): the owner's messages, model
// switch markers, and one block per reply. A reply is everything between two user messages, kept in the
// order it came: what the agent said, and one group of work (steps and thoughts) between two of its
// messages (T-207). A message is never reclassified later, so nothing the owner read moves.
// Pure, so tests can run it without the UI. Two sources feed it: the saved history and the live
// items of this session (which also carry the "worked" data the history doesn't hold, T-056).
import type { Message } from "./api";
import type { LiveItem } from "./liveRuns";
import { stripNextPrompt } from "./nextPrompt.ts";

export type WorkItem =
  | { kind: "thought"; text: string; seconds: number | null; live: boolean }
  /** `running` while it is the newest thing in the running reply (T-116); `failed`: its command's error (T-207). */
  | {
      kind: "step";
      tool: string;
      detail: string;
      /** What it is for in the agent's own words, when it said so. */
      summary?: string;
      running: boolean;
      denied?: boolean;
      failed?: string;
    };

export type ReplyPart =
  { kind: "text"; text: string; modelLabel?: string; live: boolean } | { kind: "work"; items: WorkItem[] };

export interface Worked {
  seconds: number;
  peakMb?: number;
}

/** Live items that stay visible in the chat after the answer: refusals, stops and failures. */
export type ReplyNote = Extract<LiveItem, { kind: "refused" | "stopped" | "failed" | "notice" }>;

export type Block =
  | {
      kind: "user";
      key: string;
      text: string;
      /** When it was sent, when known (T-149). */
      atMs?: number;
      /** Sent into a running reply, not read yet (T-110). */ steering?: boolean;
    }
  | { kind: "switch"; key: string; message: Message }
  | {
      kind: "reply";
      key: string;
      parts: ReplyPart[];
      worked: Worked | null;
      /** The reply is being written right now. */
      running: boolean;
      notes: ReplyNote[];
    };

type Piece = Extract<ReplyPart, { kind: "text" }> | WorkItem;

interface Turn {
  pieces: Piece[];
  worked: Worked | null;
  notes: ReplyNote[];
}

const emptyTurn = (): Turn => ({ pieces: [], worked: null, notes: [] });

/**
 * `messages` is the saved history, `items` the live items of this session, `running` whether a
 * reply is in progress. Live items that start with no user message of their own join the last reply
 * of the history, except the "worked" items kept after a history reload: `placeWorked` puts those
 * under the reply they timed (T-217). `firstKey` numbers the
 * first block: it goes down when older messages are loaded above (T-185), so the blocks already
 * shown keep their keys and their opened lines.
 */
export function groupReplies(
  messages: readonly Message[],
  items: readonly LiveItem[],
  running: boolean,
  firstKey = 0,
): Block[] {
  const blocks: Block[] = [];
  let turn: Turn | null = null;
  // The history's replies and when the message before each was sent, for the times kept from before.
  const saved: SavedReply[] = [];
  let sentAt: number | undefined;
  let inHistory = true;
  const flush = (isLast: boolean) => {
    if (!turn) return;
    const t = turn;
    turn = null;
    if (!t.pieces.length && !t.worked && !t.notes.length && !(isLast && running)) return;
    const block = replyBlock(`r${firstKey + blocks.length}`, t, isLast && running);
    blocks.push(block);
    const from = saved.find((s) => s.turn === t);
    if (from) from.block = block;
  };
  const cur = () => {
    if (!turn) {
      turn = emptyTurn();
      if (inHistory) saved.push({ atMs: sentAt, turn, block: null });
    }
    return turn;
  };
  const firstUser = items.findIndex((it) => it.kind === "user");
  const kept = (firstUser < 0 ? items : items.slice(0, firstUser)).filter((it) => it.kind === "worked");

  for (const m of messages) {
    if (m.role === "user") {
      flush(false);
      sentAt = m.atMs;
      blocks.push({ kind: "user", key: `u${firstKey + blocks.length}`, text: m.text, atMs: m.atMs });
    } else if (m.role === "switch") {
      flush(false);
      blocks.push({ kind: "switch", key: `s${firstKey + blocks.length}`, message: m });
    } else if (m.role === "thinking") {
      cur().pieces.push({ kind: "thought", text: m.text, seconds: m.thoughtSeconds ?? null, live: false });
    } else if (m.role === "assistant") {
      cur().pieces.push({ kind: "text", text: m.text, modelLabel: m.modelLabel, live: false });
    } else if (m.role === "tool") {
      cur().pieces.push(step(m.text, m.detail ?? "", m));
    }
  }
  inHistory = false;

  for (const it of items) {
    if (it.kind === "worked" && kept.includes(it)) continue;
    switch (it.kind) {
      case "user":
        flush(false);
        blocks.push({
          kind: "user",
          key: `u${firstKey + blocks.length}`,
          text: it.text,
          atMs: it.atMs,
          steering: !!it.steer,
        });
        break;
      case "text":
        cur().pieces.push({ kind: "text", text: it.text, live: true });
        break;
      case "thinking": {
        const live = it.endedAt === null;
        cur().pieces.push({
          kind: "thought",
          text: it.text,
          seconds: live ? null : Math.max(1, (it.endedAt! - it.startedAt) / 1000),
          live,
        });
        break;
      }
      case "tool":
        cur().pieces.push(step(it.tool, it.detail, it));
        break;
      case "worked":
        cur().worked = workedOf(it);
        break;
      case "refused":
      case "stopped":
      case "failed":
      case "notice": // a cost limit warning or stop (T-073)
        cur().notes.push(it);
        break;
    }
  }
  // A reply that was just sent has no pieces yet: still show the block, for its subagents and notes.
  if (running && !turn && blocks[blocks.length - 1]?.kind === "user") turn = emptyTurn();
  flush(true);
  placeWorked(saved, kept);
  return blocks;
}

type WorkedItem = Extract<LiveItem, { kind: "worked" }>;
type ReplyBlock = Extract<Block, { kind: "reply" }>;

/** A reply read from the history: its turn, the block made of it, and when its message was sent. */
interface SavedReply {
  atMs: number | undefined;
  turn: Turn;
  block: ReplyBlock | null;
}

/** What a reply shows of its time; nothing for a quick one. */
const workedOf = (it: WorkedItem): Worked | null => (it.quick ? null : { seconds: it.seconds, peakMb: it.peakMb });

/** Puts the times kept after history reloads under the replies they belong to (T-217): the last reply
 * whose message was sent before that time ended. In a history without send times (Antigravity) only
 * the newest can be told, which is the last reply's. Called by `groupReplies`. */
function placeWorked(saved: readonly SavedReply[], kept: readonly WorkedItem[]) {
  const timed = saved.some((s) => s.atMs !== undefined);
  for (const it of timed ? kept : kept.slice(-1)) {
    const at = it.at;
    const home =
      timed && at !== undefined
        ? saved.filter((s) => s.atMs !== undefined && s.atMs <= at).pop()
        : saved[saved.length - 1];
    if (home?.block) home.block.worked = workedOf(it);
  }
}

const step = (tool: string, detail: string, from: { summary?: string; denied?: boolean; failed?: string }): Piece => ({
  kind: "step",
  tool,
  detail,
  running: false,
  ...(from.summary && { summary: from.summary }),
  ...(from.denied && { denied: true }),
  ...(from.failed && { failed: from.failed }),
});

/** Joins a turn's pieces into its parts. Left out: a text that is only a hidden title or suggestion line
 * (T-186), and an ended thought with no text, which the saved history doesn't have either. */
function replyBlock(key: string, t: Turn, running: boolean): ReplyBlock {
  const parts: ReplyPart[] = [];
  t.pieces.forEach((p, i) => {
    const newest = running && i === t.pieces.length - 1;
    if (p.kind === "text") {
      if (!stripNextPrompt(p.text, p.live && running).trim()) return;
      const text = { ...p, live: p.live && newest };
      const before = parts[parts.length - 1];
      // Two texts in a row are one message, as the saved history has them (T-208).
      if (before?.kind === "text") {
        parts[parts.length - 1] = { ...before, ...text, text: `${before.text.trimEnd()}\n\n${p.text.trimStart()}` };
      } else parts.push(text);
      return;
    }
    if (p.kind === "thought" && !p.live && !p.text.trim()) return;
    const item = p.kind === "step" && newest ? { ...p, running: true } : p;
    const last = parts[parts.length - 1];
    if (last?.kind === "work") last.items.push(item);
    else parts.push({ kind: "work", items: [item] });
  });
  return { kind: "reply", key, parts, worked: t.worked, running, notes: t.notes };
}

/** The part that is the reply's answer: its last text, once the reply is done and ended on it. -1 while
 * it runs, and for a reply that stopped in the middle of its work. */
export function answerIndex(b: Extract<Block, { kind: "reply" }>): number {
  return !b.running && b.parts[b.parts.length - 1]?.kind === "text" ? b.parts.length - 1 : -1;
}

/**
 * Which reply each thing started at `startedMs` belongs to (T-149): the reply to the last message
 * sent before it. Histories that keep no send times (Antigravity) can't say, so those go to the
 * last reply before the first timed message, or to the newest reply when none is timed.
 * Called by ChatView for subagent cards and finished task lists.
 */
export function placeInReplies<T>(
  blocks: readonly Block[],
  things: readonly T[],
  startedMs: (t: T) => number,
): Map<string, T[]> {
  const replies: { key: string; atMs: number | undefined }[] = [];
  let atMs: number | undefined;
  for (const b of blocks) {
    if (b.kind === "user") atMs = b.atMs;
    else if (b.kind === "reply") replies.push({ key: b.key, atMs });
  }
  const placed = new Map<string, T[]>();
  if (replies.length === 0) return placed;
  const firstTimed = replies.findIndex((r) => r.atMs !== undefined);
  const untimed = firstTimed < 0 ? replies[replies.length - 1] : replies[Math.max(0, firstTimed - 1)];
  for (const thing of things) {
    const at = startedMs(thing);
    let home = untimed;
    if (at > 0) for (const r of replies) if (r.atMs !== undefined && r.atMs <= at) home = r;
    placed.set(home.key, [...(placed.get(home.key) ?? []), thing]);
  }
  return placed;
}
