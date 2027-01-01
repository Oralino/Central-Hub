// Find in chat (T-089, Ctrl+F): looks for text in what the chat shows and marks it with the
// browser's CSS Custom Highlight API, so the chat's own markup is never touched (React keeps
// owning it). The matches are recounted whenever the chat's text changes, so a reply that is
// still streaming stays searchable. Styles for the two highlights are in styles.css.
import { useCallback, useEffect, useRef, useState, type RefObject } from "react";

const ALL = "hub-find";
const CURRENT = "hub-find-current";
/** More matches than this are counted but not all marked, so a one-letter search stays quick. */
const MAX_MATCHES = 500;

type HighlightRegistry = { set(name: string, h: unknown): void; delete(name: string): void };

function registry(): HighlightRegistry | null {
  const css = (globalThis as { CSS?: { highlights?: HighlightRegistry } }).CSS;
  return css?.highlights ?? null;
}

function clearMarks() {
  registry()?.delete(ALL);
  registry()?.delete(CURRENT);
}

function mark(ranges: Range[], current: number) {
  const reg = registry();
  const Highlight = (globalThis as { Highlight?: new (...r: Range[]) => unknown }).Highlight;
  if (!reg || !Highlight) return;
  clearMarks();
  if (ranges.length === 0) return;
  reg.set(ALL, new Highlight(...ranges));
  if (ranges[current]) reg.set(CURRENT, new Highlight(ranges[current]));
}

/** Where `needle` (lower case) occurs in a run of texts read as one: the index of the text and the offset in
 * it where each match starts and ends. Used by findRanges; pure, so `npm test` covers it. */
export function findAcross(
  texts: string[],
  needle: string,
  max = Infinity,
): { start: [text: number, offset: number]; end: [text: number, offset: number] }[] {
  const out: ReturnType<typeof findAcross> = [];
  if (!needle) return out;
  const lower = texts.map((t) => t.toLowerCase());
  const all = lower.join("");
  let i = 0;
  let before = 0; // length of the texts before text i
  for (let at = all.indexOf(needle); at !== -1 && out.length < max; at = all.indexOf(needle, at + needle.length)) {
    while (at >= before + lower[i].length) before += lower[i++].length;
    const start: [number, number] = [i, at - before];
    const end = at + needle.length;
    while (end > before + lower[i].length) before += lower[i++].length;
    out.push({ start, end: [i, end - before] });
  }
  return out;
}

/** Every case-insensitive occurrence of `query` in the text under `root`, in reading order. A match stays
 * inside one text node, except in a `data-find-unit` (a code block or file name that colours split into
 * several nodes, T-220), which is searched as one text. */
export function findRanges(root: HTMLElement, query: string): Range[] {
  const needle = query.toLowerCase();
  if (!needle) return [];
  const out: Range[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode: (n) =>
      n.parentElement?.closest("script, style, [data-find-skip]") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT,
  });
  const unitOf = (n: Node) => n.parentElement?.closest("[data-find-unit]") ?? n;
  let n = walker.nextNode();
  while (n && out.length < MAX_MATCHES) {
    const unit = unitOf(n);
    const nodes: Node[] = [];
    for (; n && unitOf(n) === unit; n = walker.nextNode()) nodes.push(n);
    const texts = nodes.map((t) => t.nodeValue ?? "");
    for (const m of findAcross(texts, needle, MAX_MATCHES - out.length)) {
      const r = document.createRange();
      // A few letters grow in lower case ("İ"), which would put an offset past the end of its text.
      r.setStart(nodes[m.start[0]], Math.min(m.start[1], texts[m.start[0]].length));
      r.setEnd(nodes[m.end[0]], Math.min(m.end[1], texts[m.end[0]].length));
      out.push(r);
    }
  }
  return out;
}

export interface FindInChat {
  open: boolean;
  query: string;
  /** Zero-based index of the current match, -1 when there is none. */
  current: number;
  total: number;
  /** False in a browser without the highlight API: the count works, the marks don't show. */
  marksShown: boolean;
  show(): void;
  close(): void;
  setQuery(q: string): void;
  step(dir: 1 | -1): void;
}

/** `rootRef` is the element holding the chat's messages; `resetKey` closes the bar on a new chat. */
export function useFindInChat(rootRef: RefObject<HTMLElement | null>, resetKey: string | null): FindInChat {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [current, setCurrent] = useState(-1);
  const [total, setTotal] = useState(0);
  const ranges = useRef<Range[]>([]);
  const currentRef = useRef(-1);
  const queryRef = useRef("");
  queryRef.current = query;

  const apply = useCallback((index: number, scroll: boolean) => {
    currentRef.current = index;
    setCurrent(index);
    mark(ranges.current, index);
    if (scroll) ranges.current[index]?.startContainer.parentElement?.scrollIntoView({ block: "center" });
  }, []);

  // Recount: after the query changes and whenever the messages change.
  const recount = useCallback(
    (scroll: boolean) => {
      const root = rootRef.current;
      ranges.current = root && queryRef.current ? findRanges(root, queryRef.current) : [];
      setTotal(ranges.current.length);
      const keep = currentRef.current >= 0 && currentRef.current < ranges.current.length ? currentRef.current : 0;
      apply(ranges.current.length === 0 ? -1 : keep, scroll);
    },
    [apply, rootRef],
  );

  useEffect(() => {
    if (!open) {
      clearMarks();
      return;
    }
    currentRef.current = -1;
    recount(true);
    const root = rootRef.current;
    if (!root) return;
    let frame = 0;
    const observer = new MutationObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => recount(false));
    });
    observer.observe(root, { childList: true, subtree: true, characterData: true });
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
      clearMarks();
    };
  }, [open, query, recount, rootRef]);

  useEffect(() => {
    setOpen(false);
    setQuery("");
  }, [resetKey]);

  // Ctrl+F opens the bar when this chat's messages are on screen.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey || e.shiftKey || e.metaKey || e.key.toLowerCase() !== "f") return;
      if (!rootRef.current) return;
      e.preventDefault();
      setOpen(true);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [rootRef]);

  const step = useCallback(
    (dir: 1 | -1) => {
      const n = ranges.current.length;
      if (n === 0) return;
      apply((currentRef.current + dir + n) % n, true);
    },
    [apply],
  );

  return {
    open,
    query,
    current,
    total,
    marksShown: registry() !== null,
    show: () => setOpen(true),
    close: () => setOpen(false),
    setQuery,
    step,
  };
}
