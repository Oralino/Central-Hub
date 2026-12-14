// Block and word diffs for the document artifact (T-069): what the agent changed between two
// versions of a Markdown or Word document, as suggestions the owner can accept or reject.

/** One block (paragraph, heading, list, table, fenced code) and the blank lines after it. */
export interface Block {
  text: string;
  sep: string;
}

/** Splits Markdown into blocks at blank lines, never inside a fenced code block. */
export function splitBlocks(text: string): Block[] {
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  const out: Block[] = [];
  let cur: string[] = [];
  let fence: string | null = null;
  let blanks = 0;
  for (const line of lines) {
    const f = /^\s{0,3}(`{3,}|~{3,})/.exec(line)?.[1];
    if (!fence && line.trim() === "") {
      if (cur.length) {
        out.push({ text: cur.join("\n"), sep: "\n" });
        cur = [];
      }
      blanks++;
      continue;
    }
    // A new block after blank lines: record how many blank lines separated it.
    if (!cur.length && out.length) out[out.length - 1].sep = "\n" + "\n".repeat(blanks);
    blanks = 0;
    cur.push(line);
    if (fence) {
      if (f && f[0] === fence[0] && f.length >= fence.length) fence = null;
    } else if (f) fence = f;
  }
  if (cur.length) out.push({ text: cur.join("\n"), sep: "\n" });
  return out;
}

export function joinBlocks(blocks: Block[]): string {
  return blocks.map((b, i) => b.text + (i < blocks.length - 1 ? b.sep : "\n")).join("");
}

type Op<T> = { kind: "same" | "add" | "del"; a?: T; b?: T; ai: number; bi: number };

/** Longest common subsequence diff; `eq` compares items. Fine up to a few thousand items. */
export function diffSeq<T>(a: T[], b: T[], eq: (x: T, y: T) => boolean = (x, y) => x === y): Op<T>[] {
  // Trim the common head and tail first; most edits touch a small part.
  let head = 0;
  while (head < a.length && head < b.length && eq(a[head], b[head])) head++;
  let tail = 0;
  while (tail < a.length - head && tail < b.length - head && eq(a[a.length - 1 - tail], b[b.length - 1 - tail])) tail++;
  const A = a.slice(head, a.length - tail);
  const B = b.slice(head, b.length - tail);
  const n = A.length;
  const m = B.length;
  const ops: Op<T>[] = [];
  for (let i = 0; i < head; i++) ops.push({ kind: "same", a: a[i], b: b[i], ai: i, bi: i });
  if (n * m > 4_000_000) {
    // Too large to align: everything in the middle is replaced.
    A.forEach((x, i) => ops.push({ kind: "del", a: x, ai: head + i, bi: head }));
    B.forEach((y, j) => ops.push({ kind: "add", b: y, ai: head + n, bi: head + j }));
  } else {
    const L = Array.from({ length: n + 1 }, () => new Uint32Array(m + 1));
    for (let i = n - 1; i >= 0; i--)
      for (let j = m - 1; j >= 0; j--)
        L[i][j] = eq(A[i], B[j]) ? L[i + 1][j + 1] + 1 : Math.max(L[i + 1][j], L[i][j + 1]);
    let i = 0;
    let j = 0;
    while (i < n || j < m) {
      if (i < n && j < m && eq(A[i], B[j])) {
        ops.push({ kind: "same", a: A[i], b: B[j], ai: head + i, bi: head + j });
        i++;
        j++;
      } else if (j < m && (i === n || L[i][j + 1] > L[i + 1][j])) {
        ops.push({ kind: "add", b: B[j], ai: head + i, bi: head + j });
        j++;
      } else {
        ops.push({ kind: "del", a: A[i], ai: head + i, bi: head + j });
        i++;
      }
    }
  }
  for (let k = tail; k > 0; k--)
    ops.push({ kind: "same", a: a[a.length - k], b: b[b.length - k], ai: a.length - k, bi: b.length - k });
  return ops;
}

/** A run of changed blocks: old blocks `from[ai..]` became new blocks `to[bi..]`. */
export interface Hunk {
  /** From the hunk's content, so it survives the owner rejecting another hunk. */
  key: string;
  ai: number;
  bi: number;
  removed: string[];
  added: string[];
  title: string;
  detail: string;
}

export interface WordPart {
  kind: "same" | "add" | "del";
  text: string;
}

/** Word-level diff of two paragraphs, keeping spaces with the words. */
export function diffWords(a: string, b: string): WordPart[] {
  const tok = (s: string) => s.match(/\s+|[\p{L}\p{N}_'’.%$-]+|[^\s\p{L}\p{N}]/gu) ?? [];
  const out: WordPart[] = [];
  for (const op of diffSeq(tok(a), tok(b))) {
    const text = (op.kind === "del" ? op.a : op.b) ?? "";
    const last = out[out.length - 1];
    if (last && last.kind === op.kind) last.text += text;
    else out.push({ kind: op.kind, text });
  }
  return out;
}

const plain = (s: string) =>
  s
    .replace(/^#{1,6}\s+/, "")
    .replace(/^\s*\|?(\s*:?-{3,}:?\s*\|)+\s*$/gm, "")
    .replace(/\s*\|\s*/g, " · ")
    .replace(/^ · | · $/gm, "")
    .replace(/[*_`]/g, "")
    .replace(/\s+/g, " ")
    .trim();

/** The first line of `after` that `before` doesn't have, for a one-line summary. */
function changedLine(before: string, after: string): string {
  const old = new Set(before.split("\n"));
  return after.split("\n").find((l) => !old.has(l)) ?? after;
}

const clip = (s: string, n = 60) => (s.length > n ? s.slice(0, n - 1) + "…" : s);

function describe(removed: string[], added: string[]): { title: string; detail: string } {
  if (!removed.length) {
    if (added.length > 1 && /^#{1,6}\s/.test(added[0]))
      return { title: "Added a section", detail: clip(plain(added[0])) };
    const what = /^#{1,6}\s/.test(added[0])
      ? "a heading"
      : added.length > 1
        ? `${added.length} paragraphs`
        : "a paragraph";
    return { title: `Added ${what}`, detail: clip(plain(added.join(" "))) };
  }
  if (!added.length) {
    return {
      title: `Removed ${removed.length > 1 ? `${removed.length} paragraphs` : "a paragraph"}`,
      detail: clip(plain(removed.join(" "))),
    };
  }
  if (removed.length === 1 && added.length === 1) {
    const parts = diffWords(removed[0], added[0]);
    const dels = parts
      .filter((p) => p.kind === "del")
      .map((p) => p.text.trim())
      .filter(Boolean);
    const adds = parts
      .filter((p) => p.kind === "add")
      .map((p) => p.text.trim())
      .filter(Boolean);
    const words = (s: string[]) => s.join(" ").split(/\s+/).filter(Boolean).length;
    if (dels.length && adds.length && words(dels) <= 4 && words(adds) <= 4)
      return {
        title: `Changed ${clip(dels.join(" "), 24)} → ${clip(adds.join(" "), 24)}`,
        detail: clip(plain(changedLine(removed[0], added[0]))),
      };
    if (!dels.length && adds.length)
      return { title: words(adds) > 6 ? "Added a sentence" : "Added words", detail: clip(adds.join(" ")) };
    if (dels.length && !adds.length) return { title: "Removed words", detail: clip(dels.join(" ")) };
    return { title: "Rewrote a paragraph", detail: clip(plain(added[0])) };
  }
  return {
    title: `Changed ${Math.max(removed.length, added.length)} paragraphs`,
    detail: clip(plain(added.join(" "))),
  };
}

function hash(s: string): string {
  let h = 5381;
  for (let i = 0; i < s.length; i++) h = (h * 33) ^ s.charCodeAt(i);
  return (h >>> 0).toString(36);
}

/** Changes from `before` to `after`, grouped into hunks. */
export function blockHunks(before: Block[], after: Block[], version: number): Hunk[] {
  const ops = diffSeq(
    before.map((b) => b.text),
    after.map((b) => b.text),
  );
  const out: Hunk[] = [];
  let cur: { ai: number; bi: number; removed: string[]; added: string[] } | null = null;
  const close = () => {
    const c = cur as { ai: number; bi: number; removed: string[]; added: string[] } | null;
    if (c)
      out.push({
        ...c,
        key: `h${version}-${hash(c.removed.join("\u0001") + "\u0002" + c.added.join("\u0001"))}`,
        ...describe(c.removed, c.added),
      });
    cur = null;
  };
  const runs: { ai: number; bi: number; removed: string[]; added: string[] }[] = [];
  for (const op of ops) {
    if (op.kind === "same") {
      if (cur) runs.push(cur);
      cur = null;
      continue;
    }
    cur ??= { ai: op.ai, bi: op.bi, removed: [], added: [] };
    if (op.kind === "del") cur.removed.push(op.a ?? "");
    else cur.added.push(op.b ?? "");
  }
  if (cur) runs.push(cur);
  // Split a run into one suggestion per edited paragraph: an old paragraph pairs with the
  // new one it resembles; the rest are separate additions or removals.
  for (const r of runs) {
    let p = 0;
    let ai = r.ai;
    let bi = r.bi;
    const push = (removed: string[], added: string[]) => {
      cur = { ai, bi, removed, added };
      close();
      ai += removed.length;
      bi += added.length;
    };
    // New paragraphs in a row (a heading and its text) stay one suggestion.
    let fresh: string[] = [];
    const flush = () => {
      if (fresh.length) push([], fresh);
      fresh = [];
    };
    for (const add of r.added) {
      if (p < r.removed.length && (similar(r.removed[p], add) || r.added.length === r.removed.length)) {
        flush();
        push([r.removed[p]], [add]);
        p++;
      } else if (/^#{1,6}\s/.test(add)) {
        flush();
        fresh.push(add);
      } else fresh.push(add);
    }
    flush();
    if (p < r.removed.length) push(r.removed.slice(p), []);
  }
  return out;
}

/** Whether two paragraphs share most of their words. */
function similar(a: string, b: string): boolean {
  const wa = new Set(a.toLowerCase().split(/\W+/).filter(Boolean));
  const wb = b.toLowerCase().split(/\W+/).filter(Boolean);
  if (!wa.size || !wb.length) return false;
  const shared = wb.filter((w) => wa.has(w)).length;
  return shared / Math.max(wa.size, wb.length) >= 0.5;
}

/** The document with one hunk undone: its new blocks replaced by the old ones. */
export function rejectHunk(after: Block[], h: Hunk): string {
  const restored = h.removed.map((text) => ({ text, sep: "\n\n" }));
  const next = [...after.slice(0, h.bi), ...restored, ...after.slice(h.bi + h.added.length)];
  // Keep the separator that followed the replaced run on the last restored block.
  const lastOld = after[h.bi + h.added.length - 1];
  if (restored.length && lastOld) restored[restored.length - 1].sep = lastOld.sep;
  return joinBlocks(next);
}

/** "Refreshing tokens" → "refreshing-tokens", for heading anchors. */
export function slug(s: string): string {
  return (
    plain(s)
      .toLowerCase()
      .replace(/[^\p{L}\p{N}]+/gu, "-")
      .replace(/^-|-$/g, "") || "section"
  );
}
