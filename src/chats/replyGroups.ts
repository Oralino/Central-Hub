// Groups a chat's messages into blocks for the transcript (T-097): the owner's messages, model
// switch markers, and one block per reply. A reply is everything between two user messages. Its
// thoughts and every assistant text but the last fold into one row; the last text is the answer.
// Pure, so tests can run it without the UI. Two sources feed it: the saved history and the live
// items of this session (which also carry the "worked" data the history doesn't hold, T-056).
import type { AnsweredBy, Message } from "./api";
import type { LiveItem } from "./liveRuns";
import { formatElapsed, formatMb } from "../lib/format.ts";
import { stripNextPrompt } from "./nextPrompt.ts";

export type FoldStep =
  | { kind: "thought"; text: string; seconds: number | null; live: boolean }
  | { kind: "update"; text: string }
  /** A tool step (T-116): `running` while it is the newest thing in the running reply. */
  | { kind: "step"; tool: string; detail: string; running: boolean; denied?: boolean };

export interface Worked {
  seconds: number;
  summary: string;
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
      /** Thoughts and progress texts, in order: what the fold holds. */
      steps: FoldStep[];
      /** The last text of the reply; null while the agent is still working before it. */
      answer: { text: string; modelLabel?: string; live: boolean } | null;
      worked: Worked | null;
      /** The reply is being written right now. */
      running: boolean;
      notes: ReplyNote[];
      /** Which model wrote it, on Central API (T-195). */
      answered: AnsweredBy | null;
    };

type Piece =
  | { kind: "thought"; text: string; seconds: number | null; live: boolean }
  | { kind: "text"; text: string; modelLabel?: string; live: boolean }
  | { kind: "tool"; tool: string; detail: string; denied?: boolean };

interface Turn {
  pieces: Piece[];
  worked: Worked | null;
  notes: ReplyNote[];
  answered: AnsweredBy | null;
  /** Whether any live item (not history) belongs to this turn. */
  live: boolean;
}

const emptyTurn = (): Turn => ({ pieces: [], worked: null, notes: [], answered: null, live: false });

/**
 * `messages` is the saved history, `items` the live items of this session, `running` whether a
 * reply is in progress. Live items that start with no user message of their own (the "worked"
 * item kept after a history reload) join the last reply of the history. `firstKey` numbers the
 * first block: it goes down when older messages are loaded above (T-185), so the blocks already
 * shown keep their keys and their folds.
 */
export function groupReplies(
  messages: readonly Message[],
  items: readonly LiveItem[],
  running: boolean,
  firstKey = 0,
): Block[] {
  const blocks: Block[] = [];
  let turn: Turn | null = null;
  const flush = (isLast: boolean) => {
    if (!turn) return;
    const t = turn;
    turn = null;
    if (!t.pieces.length && !t.worked && !t.notes.length && !(isLast && running)) return;
    blocks.push(replyBlock(`r${firstKey + blocks.length}`, t, isLast && running));
  };
  const cur = () => (turn ??= emptyTurn());

  for (const m of messages) {
    if (m.role === "user") {
      flush(false);
      blocks.push({ kind: "user", key: `u${firstKey + blocks.length}`, text: m.text, atMs: m.atMs });
    } else if (m.role === "switch") {
      flush(false);
      blocks.push({ kind: "switch", key: `s${firstKey + blocks.length}`, message: m });
    } else if (m.role === "thinking") {
      cur().pieces.push({ kind: "thought", text: m.text, seconds: m.thoughtSeconds ?? null, live: false });
    } else if (m.role === "assistant") {
      const t = cur();
      t.pieces.push({ kind: "text", text: m.text, modelLabel: m.modelLabel, live: false });
      t.answered = m.answered ?? t.answered;
    } else if (m.role === "tool") {
      cur().pieces.push({ kind: "tool", tool: m.text, detail: m.detail ?? "", ...(m.denied && { denied: true }) });
    }
  }

  for (const it of items) {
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
      case "text": {
        const t = cur();
        t.live = true;
        t.pieces.push({ kind: "text", text: it.text, live: true });
        break;
      }
      case "thinking": {
        const t = cur();
        t.live = true;
        const live = it.endedAt === null;
        t.pieces.push({
          kind: "thought",
          text: it.text,
          seconds: live ? null : Math.max(1, (it.endedAt! - it.startedAt) / 1000),
          live,
        });
        break;
      }
      case "tool":
        cur().pieces.push({ kind: "tool", tool: it.tool, detail: it.detail, ...(it.denied && { denied: true }) });
        break;
      case "worked":
        cur().worked = { seconds: it.seconds, summary: it.summary, peakMb: it.peakMb };
        break;
      case "answered":
        cur().answered = it.by;
        break;
      case "refused":
      case "stopped":
      case "failed":
      case "notice": // a cost limit warning or stop (T-073)
        cur().notes.push(it);
        break;
    }
  }
  // A reply that was just sent has no pieces yet: still show its (empty) running fold.
  if (running && !turn && blocks[blocks.length - 1]?.kind === "user") turn = emptyTurn();
  flush(true);
  return blocks;
}

function replyBlock(key: string, t: Turn, running: boolean): Block {
  const pieces = t.pieces;
  // The last text is the answer once the reply is done; while it runs, a text that a tool step or
  // more thinking followed was a progress message, not the answer.
  let answerAt = -1;
  for (let i = pieces.length - 1; i >= 0; i--) {
    if (pieces[i].kind === "text") {
      answerAt = i;
      break;
    }
  }
  // While the reply runs, a text followed by something else is still progress.
  if (running && answerAt !== pieces.length - 1) answerAt = -1;
  const steps: FoldStep[] = [];
  // A text with a chart, a question or a picture is never just progress (T-121): it joins the
  // answer, in order, so it shows whichever model wrote it before another step.
  const parts: Extract<Piece, { kind: "text" }>[] = [];
  pieces.forEach((p, i) => {
    if (p.kind === "thought") steps.push({ kind: "thought", text: p.text, seconds: p.seconds, live: p.live });
    else if (p.kind === "tool")
      steps.push({
        kind: "step",
        tool: p.tool,
        detail: p.detail,
        running: running && i === pieces.length - 1,
        ...(p.denied && { denied: true }),
      });
    else if (p.kind === "text") {
      if (i === answerAt || hasRichContent(p.text)) parts.push(p);
      else {
        // The first text of a new chat may be only its hidden title line (T-186).
        const text = stripNextPrompt(p.text, p.live && running);
        if (text.trim()) steps.push({ kind: "update", text });
      }
    }
  });
  const last = parts[parts.length - 1];
  const answer: Extract<Block, { kind: "reply" }>["answer"] = last
    ? {
        text: parts.map((p) => (p === last ? p.text : stripNextPrompt(p.text))).join("\n\n"),
        modelLabel: last.modelLabel,
        live: last.live,
      }
    : null;
  return { kind: "reply", key, steps, answer, worked: t.worked, running, notes: t.notes, answered: t.answered };
}

/** A chart, question or Mermaid fence, a bare question line, or a Markdown picture: content the
 * owner must see. */
export function hasRichContent(text: string): boolean {
  const clean = stripNextPrompt(text);
  return (
    /^[ \t]*(?:>[ \t]*)*(?:(?:[-*+]|\d+[.)])[ \t]+)?(?:```|~~~)(chart|question|mermaid)\b/m.test(clean) ||
    /^[ \t]*\{(?=[^\n]*"questions?"\s*:)(?=[^\n]*"options"\s*:\s*\[[^\]]*\S[^\]]*\])[^\n]*\}[ \t]*$/m.test(clean) ||
    /!\[[^\]]*\]\([^)\s]+\)/.test(clean)
  );
}

/** Whether a reply has a fold row at all: something to fold, a worked line, or live work. */
export function hasFold(b: Extract<Block, { kind: "reply" }>, decided = 0): boolean {
  return b.steps.length > 0 || b.worked !== null || decided > 0 || (b.running && b.answer === null);
}

/**
 * The fold's header, built only from what is known: "Worked for 3m 12s · Thought 11s · Ran 12
 * commands · 3 updates" for a reply that has its worked data, "Thought 11s · 3 updates" for one
 * loaded from history.
 */
export function foldTitle(b: Extract<Block, { kind: "reply" }>): string {
  const parts: string[] = [];
  if (b.worked) parts.push(`Worked for ${formatElapsed(b.worked.seconds)}`);
  const thoughts = b.steps.filter((s) => s.kind === "thought");
  if (thoughts.length) {
    const secs = thoughts.reduce((n, s) => n + (s.kind === "thought" ? (s.seconds ?? 0) : 0), 0);
    parts.push(secs > 0 ? `Thought ${formatElapsed(secs)}` : "Thought");
  }
  if (b.worked?.summary) parts.push(b.worked.summary);
  // A saved reply has no worked line: say how many steps it took (T-116).
  const stepCount = b.steps.filter((s) => s.kind === "step").length;
  if (!b.worked && stepCount) parts.push(`${stepCount} ${stepCount === 1 ? "step" : "steps"}`);
  const updates = b.steps.filter((s) => s.kind === "update").length;
  if (updates) parts.push(`${updates} ${updates === 1 ? "update" : "updates"}`);
  if (b.worked?.peakMb) parts.push(`peak ${formatMb(b.worked.peakMb)} RAM`);
  return parts.join(" · ");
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
