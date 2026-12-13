// Output terminals of the Jobs Terminals dock (T-094), kept outside React like `terminal/sessions.ts`:
// one read-only xterm per worker that shows its parsed log lines, so the screen and the scrollback
// survive collapsing the dock or leaving the Jobs screen. The real shell a held worker's owner types in
// is a normal `sessions.ts` terminal; only its id is made here.
import type { FitAddon } from "@xterm/addon-fit";
import type { Terminal } from "@xterm/xterm";
import { buildTheme, newXterm, terminalFont } from "../terminal/sessions";
import { formatLogEntry } from "./dockFormat";
import type { LogEntry } from "./LiveLog";

interface Output {
  term: Terminal;
  fit: FitAddon;
  /** The element xterm draws into; moved between containers, never recreated. */
  el: HTMLDivElement;
  opened: boolean;
  /** The last entry written, and what was written for it (a streamed entry grows). */
  lastId: string | null;
  lastText: string;
  /** Entries written so far; 0 means the screen is empty. */
  count: number;
}

const outputs = new Map<string, Output>();
let themeWatcher: MutationObserver | null = null;

/** The id of the sessions.ts terminal that is the owner's shell in a held task's folder. */
export const dockShellKey = (jobId: string, taskId: string) => `dock:${jobId}:${taskId}`;

/** The id of a worker's output terminal. */
export const dockOutputKey = (jobId: string, agentId: string) => `${jobId}:${agentId}`;

function watchTheme() {
  if (themeWatcher) return;
  themeWatcher = new MutationObserver(() => {
    const theme = buildTheme();
    for (const o of outputs.values()) o.term.options.theme = theme;
  });
  themeWatcher.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
}

function refit(o: Output) {
  if (!o.opened || !o.el.isConnected || o.el.clientWidth === 0 || o.el.clientHeight === 0) return;
  try {
    o.fit.fit();
  } catch {
    // Fitting can fail while the element is being moved; the next resize fits it.
  }
}

function create(key: string): Output {
  const existing = outputs.get(key);
  if (existing) return existing;
  const { term, fit } = newXterm({ cursorBlink: false, disableStdin: true });
  const el = document.createElement("div");
  el.style.width = "100%";
  el.style.height = "100%";
  const o: Output = { term, fit, el, opened: false, lastId: null, lastText: "", count: 0 };
  term.write("\x1b[?25l");
  watchTheme();
  void document.fonts?.load(`12px ${terminalFont()}`).then(() => {
    term.options.fontFamily = terminalFont();
    refit(o);
  });
  outputs.set(key, o);
  return o;
}

function rewrite(o: Output, entries: LogEntry[]) {
  o.term.reset();
  o.term.write("\x1b[?25l");
  o.count = 0;
  o.lastId = null;
  o.lastText = "";
  for (const entry of entries) append(o, entry);
}

function append(o: Output, entry: LogEntry) {
  const text = formatLogEntry(entry);
  o.term.write((o.count > 0 ? "\r\n" : "") + text);
  o.count += 1;
  o.lastId = entry.id;
  o.lastText = text;
}

/**
 * Brings a worker's output terminal up to date with its log entries. Entries are written without a
 * trailing newline, so a streamed entry that grew only needs its new tail; anything else that does
 * not line up (the log was replaced) redraws the whole screen.
 */
export function syncOutput(key: string, entries: LogEntry[]): void {
  const o = create(key);
  if (entries.length === 0) {
    if (o.count > 0) rewrite(o, entries);
    return;
  }
  if (o.count === 0) {
    for (const entry of entries) append(o, entry);
    return;
  }
  const at = entries.findIndex((e) => e.id === o.lastId);
  if (at === -1) {
    rewrite(o, entries);
    return;
  }
  const last = entries[at];
  const text = formatLogEntry(last);
  if (text !== o.lastText) {
    if (!text.startsWith(o.lastText)) {
      rewrite(o, entries);
      return;
    }
    o.term.write(text.slice(o.lastText.length));
    o.lastText = text;
  }
  for (const entry of entries.slice(at + 1)) append(o, entry);
}

/**
 * Shows a worker's output terminal inside `container` and keeps it fitted while the container
 * changes size. The cleanup only detaches; the terminal and its text stay.
 */
export function attachOutput(key: string, container: HTMLElement): () => void {
  const o = create(key);
  container.appendChild(o.el);
  if (!o.opened) {
    o.term.open(o.el);
    o.opened = true;
  }
  refit(o);
  o.term.scrollToBottom();
  let frame = 0;
  const observer = new ResizeObserver(() => {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => refit(o));
  });
  observer.observe(container);
  return () => {
    cancelAnimationFrame(frame);
    observer.disconnect();
    if (o.el.parentElement === container) container.removeChild(o.el);
  };
}

/** Frees a worker's output terminal. */
export function disposeOutput(key: string): void {
  const o = outputs.get(key);
  if (!o) return;
  outputs.delete(key);
  o.el.remove();
  o.term.dispose();
}
