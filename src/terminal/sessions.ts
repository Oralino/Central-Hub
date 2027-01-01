// Terminal sessions, kept outside React (T-076). A terminal artifact's component can unmount (the
// panel goes away, the chat changes) while the tab stays open. The xterm `Terminal` (and the shell
// behind it in Rust) must live on: this registry owns one per artifact id, keeps writing the
// shell's output into it while hidden, and hands its DOM element back to whichever component
// shows it next. Closing the artifact's tab ends its shell. Nothing here starts by itself: a
// session exists after `openTerminal`.
import { useSyncExternalStore } from "react";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { Terminal, type ITheme } from "@xterm/xterm";
import { onArtifactClosed, openArtifact } from "../artifacts/store";
import { hasHiddenChars } from "../files/runnable";
import { api } from "./client";

/** Lines of scrollback kept per terminal (T-076). */
export const SCROLLBACK_LINES = 5000;

export type TerminalStatus = "starting" | "running" | "exited" | "failed";

export interface TerminalSnapshot {
  status: TerminalStatus;
  /** Shell name for the bar, once the shell has started. */
  shell: string | null;
  /** Folder the shell was started in, once it has started. */
  cwd: string | null;
  exitCode: number | null;
  error: string | null;
}

interface Entry {
  /** The artifact's id: what the page knows the terminal by. */
  id: string;
  /** The id the Rust side knows the shell by (artifact ids hold characters it does not accept). */
  shell: string;
  cwd: string | null;
  term: Terminal;
  fit: FitAddon;
  /** The element xterm draws into; moved between containers, never recreated. */
  el: HTMLDivElement;
  opened: boolean;
  startRequested: boolean;
  disposed: boolean;
  snapshot: TerminalSnapshot;
}

const entries = new Map<string, Entry>();
const byShell = new Map<string, Entry>();
// Subscribers are kept by id, apart from the entries, so a component can subscribe before its
// terminal is created.
const subscribers = new Map<string, Set<() => void>>();
let listenersReady: Promise<void> | null = null;
let themeWatcher: MutationObserver | null = null;
/** The code font the open terminals use, to notice when Settings changes it. */
let usedFont = "";

const NOT_OPEN: TerminalSnapshot = { status: "failed", shell: null, cwd: null, exitCode: null, error: "Closed" };

function readVar(style: CSSStyleDeclaration, name: string): string {
  return style.getPropertyValue(name).trim();
}

/** The xterm theme, built from the app's CSS variables so it follows light and dark. */
function buildTheme(): ITheme {
  const s = getComputedStyle(document.documentElement);
  const v = (name: string) => readVar(s, name);
  return {
    background: v("--surface-sunk"),
    foreground: v("--text-secondary"),
    cursor: v("--text"),
    cursorAccent: v("--surface-sunk"),
    selectionBackground: v("--accent-tint"),
    selectionInactiveBackground: v("--accent-tint"),
    black: v("--line-strong"),
    red: v("--danger"),
    green: v("--success"),
    yellow: v("--warning"),
    blue: v("--accent"),
    magenta: v("--provider-antigravity"),
    cyan: v("--provider-ollama"),
    white: v("--text-secondary"),
    brightBlack: v("--text-muted"),
    brightRed: v("--danger"),
    brightGreen: v("--success"),
    brightYellow: v("--warning"),
    brightBlue: v("--accent"),
    brightMagenta: v("--provider-antigravity"),
    brightCyan: v("--provider-ollama"),
    brightWhite: v("--text"),
  };
}

function monoFont(): string {
  return readVar(getComputedStyle(document.documentElement), "--font-mono");
}

function setSnapshot(entry: Entry, patch: Partial<TerminalSnapshot>) {
  entry.snapshot = { ...entry.snapshot, ...patch };
  notify(entry.id);
}

function notify(id: string) {
  for (const fn of subscribers.get(id) ?? []) fn();
}

function ensureListeners(): Promise<void> {
  if (!listenersReady) {
    listenersReady = (async () => {
      await api.onTerminalOutput((id, data) => byShell.get(id)?.term.write(data));
      await api.onTerminalExit((id, code) => {
        const entry = byShell.get(id);
        if (!entry || entry.snapshot.status === "exited") return;
        entry.term.write(`\r\n\x1b[90mProcess exited (code ${code}). Press Enter to restart\x1b[0m\r\n`);
        setSnapshot(entry, { status: "exited", exitCode: code });
      });
    })();
  }
  return listenersReady;
}

/** Gives a terminal the code font once its file has loaded, and measures its rows and columns again.
 * Called for a new terminal and by `watchLook` when the font changes. */
function applyFont(entry: Entry) {
  void document.fonts?.load(`12px ${monoFont()}`).then(() => {
    if (entry.disposed) return;
    entry.term.options.fontFamily = monoFont();
    refit(entry);
  });
}

/** Keeps open terminals on the app's theme (a class on <html>) and code font (a variable in its style,
 * set by `applyTextSettings`; T-218). The style also changes for other settings, hence `usedFont`. */
function watchLook() {
  if (themeWatcher) return;
  usedFont = monoFont();
  themeWatcher = new MutationObserver((changes) => {
    if (changes.some((c) => c.attributeName === "class")) {
      const theme = buildTheme();
      for (const entry of entries.values()) entry.term.options.theme = theme;
    }
    const font = monoFont();
    if (font === usedFont) return;
    usedFont = font;
    for (const entry of entries.values()) applyFont(entry);
  });
  themeWatcher.observe(document.documentElement, { attributes: true, attributeFilter: ["class", "style"] });
}

async function startShell(entry: Entry) {
  setSnapshot(entry, { status: "starting", exitCode: null, error: null });
  try {
    await ensureListeners();
    if (entry.disposed) return;
    const info = await api.terminalOpen(entry.shell, entry.cwd, entry.term.cols, entry.term.rows);
    if (entry.disposed) {
      void api.terminalClose(entry.shell).catch(() => {});
      return;
    }
    setSnapshot(entry, { status: "running", shell: info.shell, cwd: info.cwd });
  } catch (e) {
    if (entry.disposed) return;
    const message = e instanceof Error ? e.message : String(e);
    entry.term.write(`\x1b[31mCould not start the terminal: ${message}\x1b[0m\r\n`);
    setSnapshot(entry, { status: "failed", error: message });
  }
}

/** Starts again after the shell ended: a fresh shell in the same folder, same scrollback. */
async function restart(entry: Entry) {
  try {
    await api.terminalClose(entry.shell);
  } catch {
    // The old session may already be gone.
  }
  if (entry.disposed) return;
  entry.term.write("\r\n");
  await startShell(entry);
}

/** A short, plain id for the Rust side, the same every time for one artifact id. */
export function shellId(artifactId: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < artifactId.length; i++) {
    h ^= artifactId.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return `term-${h.toString(16).padStart(8, "0")}`;
}

const inputFilters = new Map<string, (data: string) => string>();

/** Changes what is typed into an artifact's terminal before the shell gets it, or stops doing so
 * (null). The phone's key row uses it for its sticky Ctrl. */
export function setTerminalInputFilter(tabId: string, filter: ((data: string) => string) | null): void {
  if (filter) inputFilters.set(tabId, filter);
  else inputFilters.delete(tabId);
}

/** An xterm with the hub's theme, font and addons (fit, web links). */
function newXterm(options: { cursorBlink?: boolean; disableStdin?: boolean } = {}): {
  term: Terminal;
  fit: FitAddon;
} {
  const term = new Terminal({
    scrollback: SCROLLBACK_LINES,
    fontFamily: monoFont(),
    fontSize: 12,
    lineHeight: 1.55,
    cursorBlink: options.cursorBlink ?? true,
    disableStdin: options.disableStdin ?? false,
    allowProposedApi: false,
    theme: buildTheme(),
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.loadAddon(
    new WebLinksAddon((event, uri) => {
      event.preventDefault();
      void api.openExternal(uri).catch((e) => console.error("Couldn't open a terminal link", e));
    }),
  );
  return { term, fit };
}

function createEntry(id: string, cwd: string | null): Entry {
  const { term, fit } = newXterm();
  const el = document.createElement("div");
  el.style.width = "100%";
  el.style.height = "100%";
  const entry: Entry = {
    id,
    shell: shellId(id),
    cwd,
    term,
    fit,
    el,
    opened: false,
    startRequested: false,
    disposed: false,
    snapshot: { status: "starting", shell: null, cwd: null, exitCode: null, error: null },
  };

  term.onData((typed) => {
    const data = inputFilters.get(id)?.(typed) ?? typed;
    const status = entry.snapshot.status;
    if (status === "running") {
      void api.terminalWrite(entry.shell, data).catch(() => {});
    } else if (status === "exited" && data === "\r") {
      void restart(entry);
    }
  });
  term.onResize(({ cols, rows }) => {
    if (entry.snapshot.status === "running") void api.terminalResize(entry.shell, cols, rows).catch(() => {});
  });
  term.attachCustomKeyEventHandler((e) => keyHandler(term, e));
  watchLook();
  // The font file loads on first use; measure again once it is there.
  applyFont(entry);
  return entry;
}

/** The app's own shortcuts must reach the app; xterm would otherwise swallow them as input. */
const APP_SHORTCUTS: { key: string; ctrl: boolean; shift: boolean }[] = [
  { key: "b", ctrl: true, shift: true },
  { key: "`", ctrl: true, shift: false },
  { key: "n", ctrl: true, shift: false },
  { key: ",", ctrl: true, shift: false },
];

/** Returns false when xterm must leave the key alone (the app or the browser handles it). */
function keyHandler(term: Terminal, e: KeyboardEvent): boolean {
  const ctrl = e.ctrlKey || e.metaKey;
  if (!ctrl || e.altKey) return true;
  const key = e.key.toLowerCase();
  if (APP_SHORTCUTS.some((s) => s.key === key && s.ctrl === ctrl && s.shift === e.shiftKey)) return false;
  if (key === "c" && (term.hasSelection() || e.shiftKey)) {
    if (e.type === "keydown" && term.hasSelection()) {
      void navigator.clipboard?.writeText(term.getSelection()).catch(() => {});
      e.preventDefault();
    }
    return false;
  }
  // Paste: the browser's paste event reaches xterm, which sends it to the shell.
  if (key === "v") return false;
  return true;
}

function refit(entry: Entry) {
  if (!entry.opened || !entry.el.isConnected) return;
  if (entry.el.clientWidth === 0 || entry.el.clientHeight === 0) return;
  try {
    entry.fit.fit();
  } catch {
    // Fitting can fail while the element is being moved; the next resize fits it.
  }
}

/**
 * Creates the terminal for an artifact (once). It draws and starts its shell when a component first
 * attaches it (`attachTerminal`), so the shell is started at the real size. Calling it again for
 * the same id changes nothing.
 */
export function openTerminal(tabId: string, cwd: string | null): void {
  if (entries.has(tabId)) return;
  const entry = createEntry(tabId, cwd);
  entries.set(tabId, entry);
  byShell.set(entry.shell, entry);
  notify(tabId);
}

/**
 * Shows the artifact's terminal inside `container`: moves its element in, fits it, starts the shell the
 * first time, and keeps it fitted while the container changes size. Returns the cleanup, which
 * only detaches (the terminal and its shell keep running).
 */
export function attachTerminal(tabId: string, container: HTMLElement): () => void {
  const entry = entries.get(tabId);
  if (!entry || entry.disposed) return () => {};
  container.appendChild(entry.el);
  if (!entry.opened) {
    entry.term.open(entry.el);
    entry.opened = true;
  }
  refit(entry);
  if (!entry.startRequested) {
    entry.startRequested = true;
    void startShell(entry);
  }
  entry.term.refresh(0, Math.max(0, entry.term.rows - 1));
  entry.term.focus();
  let frame = 0;
  const observer = new ResizeObserver(() => {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => refit(entry));
  });
  observer.observe(container);
  return () => {
    cancelAnimationFrame(frame);
    observer.disconnect();
    if (entry.el.parentElement === container) container.removeChild(entry.el);
  };
}

/** Kills the artifact's shell and frees its terminal. Runs when its tab is closed. */
export function closeTerminal(tabId: string): void {
  const entry = entries.get(tabId);
  if (!entry) return;
  entries.delete(tabId);
  byShell.delete(entry.shell);
  entry.disposed = true;
  entry.el.remove();
  entry.term.dispose();
  void api.terminalClose(entry.shell).catch(() => {});
  notify(tabId);
}

/** True when a command is running in the artifact's shell, so closing it needs a confirm. Best effort. */
export async function terminalBusy(tabId: string): Promise<boolean> {
  const entry = entries.get(tabId);
  if (!entry || entry.snapshot.status !== "running") return false;
  try {
    return await api.terminalIsBusy(entry.shell);
  } catch {
    return false;
  }
}

/** The artifact's terminal object, for the component (selection, clear, focus). */
export function getTerminal(tabId: string): Terminal | null {
  return entries.get(tabId)?.term ?? null;
}

let focusRequest = 0;

/**
 * Gives an artifact's terminal the keyboard once it is on screen (T-151): a new one still loads and
 * draws when it is asked for. Gives up after two seconds, when another terminal is asked for, or when
 * the owner moves the focus elsewhere. Called by App when the owner opens or picks a terminal.
 */
export function focusTerminal(tabId: string): void {
  const request = ++focusRequest;
  const until = Date.now() + 2000;
  const from = document.activeElement;
  const tick = () => {
    if (request !== focusRequest) return;
    const now = document.activeElement;
    const entry = entries.get(tabId);
    const moved = now !== from && now !== document.body && !entry?.el.contains(now);
    if (moved) return;
    if (entry?.opened && entry.el.offsetParent) entry.term.focus();
    else if (Date.now() < until) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

/** Status of an artifact's terminal, live. */
export function useTerminalSession(tabId: string): TerminalSnapshot {
  return useSyncExternalStore(
    (onChange) => {
      const set = subscribers.get(tabId) ?? new Set<() => void>();
      subscribers.set(tabId, set);
      set.add(onChange);
      return () => {
        set.delete(onChange);
        if (set.size === 0 && subscribers.get(tabId) === set) subscribers.delete(tabId);
      };
    },
    () => entries.get(tabId)?.snapshot ?? NOT_OPEN,
  );
}

// Closing the terminal artifact's tab ends its shell and everything it started.
onArtifactClosed(closeTerminal);

export type RunResult = "ran" | "busy" | "failed" | "closed" | "refused";

/**
 * Runs code in the folder's terminal tab (T-089): opens or focuses the tab, waits for its shell
 * (starting it again if it had exited), refuses when a command is already running there, then
 * sends the code and Enter in ONE write so the Enter cannot overtake the text. Only called after
 * the owner pressed Run and confirmed.
 */
export async function runInTerminal(root: string, code: string): Promise<RunResult> {
  if (hasHiddenChars(code)) return "refused";
  const id = openArtifact({ kind: "terminal", root }, "owner");
  const deadline = Date.now() + 15_000;
  let existed = false;
  let restarted = false;
  while (Date.now() < deadline) {
    const entry = entries.get(id);
    if (!entry) {
      if (existed) return "closed";
    } else {
      existed = true;
      const status = entry.snapshot.status;
      if (status === "running") {
        if (await terminalBusy(id)) return "busy";
        const body = code.replace(/\r?\n$/, "").replace(/\r?\n/g, "\r");
        const text = entry.term.modes.bracketedPasteMode ? `\x1b[200~${body}\x1b[201~` : body;
        try {
          await api.terminalWrite(entry.shell, `${text}\r`);
        } catch {
          return "failed";
        }
        entry.term.focus();
        return "ran";
      }
      if (status === "failed") return "failed";
      if (status === "exited" && !restarted) {
        restarted = true;
        void restart(entry);
      } else if (status === "exited") return "failed";
    }
    await new Promise((r) => setTimeout(r, 100));
  }
  return "failed";
}
