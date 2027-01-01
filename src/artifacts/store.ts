// Open artifacts (T-064): which tabs the panel shows, their versions, and what changed on
// disk. Kept outside React so the chat, Jobs and the panel share it; read with
// useArtifacts. Nothing here loads an artifact's code or data: the panel and each
// artifact body are lazy chunks that mount only while their tab is open, and closing a tab
// drops its versions (owner, 2026-12-12: no RAM for artifacts nobody is looking at).
import { useSyncExternalStore } from "react";
import type { IconName } from "../ui";

/** File artifacts (T-068, T-069): one file each, chosen by its extension (`fileKind`). */
export type FileArtifactKind =
  "data" | "sqlite" | "sheet" | "diagram" | "document" | "pdf" | "slides" | "image" | "tokens" | "canvas";

export type ArtifactKind =
  | "code"
  | "file"
  | "diff"
  | "tree"
  | "terminal"
  | "git"
  | "component"
  | "browser"
  | "task"
  | "agentlog"
  | "subagent"
  | FileArtifactKind;

export interface FileSpec {
  kind: FileArtifactKind;
  root: string;
  path: string;
}

export type ArtifactSpec =
  /** One file in `root`, viewed and edited. */
  | { kind: "code"; root: string; path: string; line?: number }
  /** One file of any type in `root`, in the read-only file viewer (T-089). */
  | { kind: "file"; root: string; path: string }
  /** Working-tree changes against `base` (default HEAD), or one commit's patch. */
  | {
      kind: "diff";
      root: string;
      base?: string;
      path?: string;
      commit?: string;
      label?: string;
      jobId?: string;
      reviewJob?: string;
    }
  | { kind: "tree"; root: string }
  /** A shell in `root`. `tab` marks one the owner opened as an extra (T-151). */
  | { kind: "terminal"; root: string; tab?: string }
  | { kind: "git"; root: string }
  /** One React component file rendered in the sandbox (T-066). */
  | { kind: "component"; root: string; path: string; exportName?: string }
  /** The web browser (T-067, T-066): one per app, not tied to a folder (`root` is empty). `startedBy`
   * says who started a dev server it was opened for. `tab` marks a browser the owner opened as an extra one (T-078). */
  | { kind: "browser"; root: string; url?: string; startedBy?: string; tab?: string }
  /** A background command's output or a subagent's transcript (T-075): read only, refreshed while it runs. */
  | { kind: "task"; root: string; taskId: string; chatId: string; title: string; agent: boolean }
  /** One build-job agent's live log (T-084), read only. `root` is the job's repository. */
  | { kind: "agentlog"; root: string; jobId: string; agentId: string; title: string }
  /** One subagent's own conversation (T-130), read only. `chatKey` is the chat that started it; `hub` is false for
   * Claude Code's own subagents, whose transcripts can't be opened here yet. */
  | {
      kind: "subagent";
      root: string;
      subagentId: string;
      chatKey: string;
      hub: boolean;
      title: string;
    }
  /** JSON/YAML tree, SQLite, spreadsheet, Mermaid (T-068); Markdown/Word, PDF, PowerPoint (T-069). */
  | FileSpec;

export type VersionSource = "opened" | "agent" | "owner" | "refresh";

export interface ArtifactVersion {
  n: number;
  source: VersionSource;
  at: number;
  /** The content at that version: file text for code, diff text for diffs. */
  text: string;
}

export interface Artifact {
  /** Unique among open artifacts; the same file open in two chats is two artifacts. */
  id: string;
  /** What it shows (`artifactId` of its spec): one artifact per key and owner. */
  key: string;
  /** The chat it belongs to (the panel's chat key, `NEW_CHAT_OWNER` for a new chat) or
   * `JOBS_OWNER` for the Jobs drawer (T-125). It shows only there. */
  owner: string;
  spec: ArtifactSpec;
  title: string;
  /** Who opened it: the agent's edit card or the owner. */
  openedBy: "agent" | "owner";
  versions: ArtifactVersion[];
  /** Bumped when files under its folder change, so the body reloads. */
  rev: number;
  /** The chat's agent opened it by itself and the owner hasn't seen it yet (T-151). */
  unseen?: boolean;
}

interface PanelState {
  open: Artifact[];
  activeId: string | null;
  fullscreen: boolean;
  /** Bumped whenever something asks for an artifact to be shown, so the side panel comes to the front. */
  focus: number;
}

/** Old versions kept per artifact. */
const MAX_VERSIONS = 20;

/** The owner of artifacts opened in a new chat; they move to the chat once it exists. */
export const NEW_CHAT_OWNER = "new";
/** The owner of artifacts opened from the Jobs screen. */
export const JOBS_OWNER = "jobs";

// The chat (or Jobs) in front: what an artifact opened without an owner belongs to. App sets it.
let frontOwner = NEW_CHAT_OWNER;

export function setFrontOwner(owner: string) {
  frontOwner = owner;
}

let state: PanelState = { open: [], activeId: null, fullscreen: false, focus: 0 };
const listeners = new Set<() => void>();

function set(next: PanelState) {
  state = next;
  listeners.forEach((l) => l());
}

function subscribe(l: () => void) {
  listeners.add(l);
  return () => listeners.delete(l);
}

export function useArtifacts(): PanelState {
  return useSyncExternalStore(subscribe, () => state);
}

/** The panel state now, outside React. */
export function artifactsSnapshot(): PanelState {
  return state;
}

export const baseName = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? p;

export const sameRoot = (a: string, b: string) =>
  a.replace(/[\\/]+$/, "").toLowerCase() === b.replace(/[\\/]+$/, "").toLowerCase();

export function artifactId(spec: ArtifactSpec): string {
  const root = spec.root.replace(/[\\/]+$/, "").toLowerCase();
  switch (spec.kind) {
    case "code":
      return `code:${root}:${spec.path}`;
    case "diff":
      return `diff:${root}:${spec.commit ?? spec.base ?? "HEAD"}:${spec.path ?? ""}`;
    case "component":
      return `component:${root}:${spec.path}`;
    case "file":
      return `file:${root}:${spec.path.toLowerCase()}`;
    case "browser":
      // A chat's agent browser is the one without a `tab`; the owner can open more (T-078).
      return spec.tab ? `browser:${spec.tab}` : "browser";
    case "terminal":
      return spec.tab ? `terminal:${root}:${spec.tab}` : `terminal:${root}`;
    case "task":
      return `task:${spec.chatId}:${spec.taskId}`;
    case "agentlog":
      return `agentlog:${spec.jobId}:${spec.agentId}`;
    case "subagent":
      return `subagent:${spec.subagentId}`;
    case "data":
    case "sqlite":
    case "sheet":
    case "diagram":
    case "document":
    case "pdf":
    case "slides":
    case "image":
    case "tokens":
    case "canvas":
      return `${spec.kind}:${root}:${spec.path}`;
    default:
      return `${spec.kind}:${root}`;
  }
}

export function artifactTitle(spec: ArtifactSpec): string {
  switch (spec.kind) {
    case "code":
    case "file":
      return baseName(spec.path);
    case "diff":
      if (spec.label) return spec.label;
      if (spec.commit) return `Commit ${spec.commit.slice(0, 7)}`;
      return spec.path ? `Changes, ${baseName(spec.path)}` : `Changes, ${baseName(spec.root)}`;
    case "tree":
      return baseName(spec.root);
    case "terminal":
      return "Terminal";
    case "git":
      return `Git, ${baseName(spec.root)}`;
    case "component":
    case "data":
    case "sqlite":
    case "sheet":
    case "diagram":
    case "document":
    case "pdf":
    case "slides":
    case "image":
    case "tokens":
      return baseName(spec.path);
    case "browser":
      return spec.tab?.startsWith("page:") && spec.url ? baseName(spec.url.split(/[?#]/)[0]) : "Browser";
    case "canvas":
      return baseName(spec.path).replace(/\.canvas\.json$/i, "");
    case "task":
    case "agentlog":
    case "subagent":
      return spec.title;
  }
}

/**
 * The artifact that shows a file best: JSON and YAML as a tree, SQLite databases,
 * spreadsheets and Mermaid diagrams (T-068), Markdown and Word documents, PDFs and
 * PowerPoint decks (T-069), images, design tokens and design canvases (T-070) in their own views; everything else in the code editor.
 */
export function fileKind(path: string): "code" | FileArtifactKind {
  const name = baseName(path).toLowerCase();
  const ext = name.split(".").pop() ?? "";
  // Design (T-070): checked by name first, since both are JSON underneath.
  if (name.endsWith(".canvas.json")) return "canvas";
  if (/(^|[.-])tokens\.(json|css)$/.test(name) || ext === "tokens") return "tokens";
  if (["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "avif", "svg"].includes(ext)) return "image";
  if (["json", "geojson", "yaml", "yml"].includes(ext)) return "data";
  if (["db", "sqlite", "sqlite3", "db3"].includes(ext)) return "sqlite";
  if (["csv", "tsv", "xlsx", "xlsm"].includes(ext)) return "sheet";
  if (["mmd", "mermaid"].includes(ext)) return "diagram";
  if (["md", "markdown", "docx"].includes(ext)) return "document";
  if (ext === "pdf") return "pdf";
  if (ext === "pptx") return "slides";
  return "code";
}

/** Icon of the artifact a file opens in (T-068). */
export const FILE_ICON: Record<"code" | FileArtifactKind, IconName> = {
  code: "code",
  data: "braces",
  sqlite: "database",
  sheet: "table",
  diagram: "diagram",
  document: "document",
  pdf: "file",
  slides: "slides",
  image: "image",
  tokens: "palette",
  canvas: "canvas",
};

/** Opens a file in the artifact `fileKind` picks for it. */
export function openFile(root: string, path: string, openedBy: "agent" | "owner" = "owner", line?: number) {
  const kind = fileKind(path);
  return kind === "code"
    ? openArtifact({ kind: "code", root, path, line }, openedBy)
    : openArtifact({ kind, root, path }, openedBy);
}

/** `localhost:5173` from a URL. */
export function previewHost(url: string): string {
  return url.replace(/^https?:\/\//, "").split(/[/?#]/)[0] || url;
}

let browserSeq = 0;

/** Opens one more browser tab, however many are open (T-078). `root`: the chat's folder, whose HTML files can be
 * opened by path. */
export function openBrowserTab(root = ""): string {
  browserSeq += 1;
  return openArtifact({ kind: "browser", root, tab: `t${browserSeq}` }, "owner");
}

/** Files the built-in browser opens as a page (`is_page` in browser/site.rs). SVGs have the image view. */
export const isWebPage = (path: string) => /\.html?$/i.test(path);

/** Opens an HTML file of the project in the built-in browser (T-170); one tab per file, so asking again shows it. */
export function openPageInBrowser(root: string, path: string): string {
  const tab = `page:${root.toLowerCase()}:${path.toLowerCase()}`;
  return openArtifact({ kind: "browser", root, tab, url: path }, "owner");
}

let terminalSeq = 0;

/**
 * Opens one more shell in `root`, however many are open (T-151). The first has no `tab`: it is the
 * one "Open in terminal pane" and Run on a code block use. Called by the side panel.
 */
export function openTerminalTab(root: string): string {
  const main: ArtifactSpec = { kind: "terminal", root };
  const key = artifactId(main);
  if (!state.open.some((a) => a.owner === frontOwner && a.key === key)) return openArtifact(main);
  terminalSeq += 1;
  return openArtifact({ ...main, tab: `t${terminalSeq}` });
}

/**
 * Opens (or focuses) an artifact of `owner`, by default the chat in front (T-125). A code
 * artifact asked for at a line moves to it.
 */
export function openArtifact(spec: ArtifactSpec, openedBy: "agent" | "owner" = "owner", owner = frontOwner) {
  return open(spec, openedBy, owner, false);
}

/**
 * Opens an artifact the chat's agent asked for without showing it (T-151): the panel never opens or
 * changes by itself. It is marked `unseen`, which the rail shows, until `markSeen`.
 */
export function openQuietly(spec: ArtifactSpec, owner: string) {
  return open(spec, "agent", owner, true);
}

/** The owner is looking at this artifact now. */
export function markSeen(id: string) {
  if (state.open.some((a) => a.id === id && a.unseen))
    set({ ...state, open: state.open.map((a) => (a.id === id ? { ...a, unseen: false } : a)) });
}

function open(spec: ArtifactSpec, openedBy: "agent" | "owner", owner: string, quiet: boolean) {
  const shown = (id: string) => (quiet ? {} : { activeId: id, focus: state.focus + 1 });
  const key = artifactId(spec);
  const existing = state.open.find((a) => a.owner === owner && a.key === key);
  if (existing) {
    const id = existing.id;
    set({
      ...state,
      ...shown(id),
      open: state.open.map((a) =>
        a.id === id ? { ...a, spec: { ...a.spec, ...spec } as ArtifactSpec, unseen: quiet || a.unseen } : a,
      ),
    });
    return id;
  }
  // Browsers and terminals after the first in a chat are numbered, so their tabs can be told
  // apart: the lowest number no open one has.
  const base = artifactTitle(spec);
  let title = base;
  if (spec.kind === "browser" || spec.kind === "terminal") {
    const taken = new Set(state.open.filter((a) => a.owner === owner && a.spec.kind === spec.kind).map((a) => a.title));
    for (let n = 2; taken.has(title); n++) title = `${base} ${n}`;
  }
  // The key keeps its kind prefix (the close check looks for `terminal:`); the owner makes it
  // unique, and a counter covers a key reopened in a new chat after the first moved on.
  let id = `${key}@${owner}`;
  for (let n = 2; state.open.some((a) => a.id === id); n++) id = `${key}@${owner}#${n}`;
  const art: Artifact = { id, key, owner, spec, title, openedBy, versions: [], rev: 0, unseen: quiet };
  set({ ...state, open: [...state.open, art], ...shown(id) });
  return id;
}

/** A new chat became a real one: its artifacts move to it, ids unchanged (T-125). */
export function moveArtifacts(from: string, to: string) {
  if (from === to || !state.open.some((a) => a.owner === from)) return;
  set({ ...state, open: state.open.map((a) => (a.owner === from ? { ...a, owner: to } : a)) });
}

const closeHooks = new Set<(id: string) => void>();

/** Calls `fn` with the id of every artifact whose tab is closed (the terminal ends its shell). */
export function onArtifactClosed(fn: (id: string) => void) {
  closeHooks.add(fn);
  return () => closeHooks.delete(fn);
}

export function closeArtifact(id: string) {
  const i = state.open.findIndex((a) => a.id === id);
  if (i < 0) return;
  closeHooks.forEach((h) => h(id));
  const open = state.open.filter((a) => a.id !== id);
  const activeId = state.activeId === id ? (open[Math.min(i, open.length - 1)]?.id ?? null) : state.activeId;
  set({ ...state, open, activeId, fullscreen: open.length ? state.fullscreen : false });
}

export function closeAllArtifacts() {
  state.open.forEach((a) => closeHooks.forEach((h) => h(a.id)));
  set({ ...state, open: [], activeId: null, fullscreen: false });
}

/** Closes every artifact of a chat that was deleted or archived (T-125). */
export function closeArtifactsOf(owner: string) {
  const gone = state.open.filter((a) => a.owner === owner);
  if (!gone.length) return;
  gone.forEach((a) => closeHooks.forEach((h) => h(a.id)));
  const open = state.open.filter((a) => a.owner !== owner);
  const activeId = open.some((a) => a.id === state.activeId) ? state.activeId : (open[open.length - 1]?.id ?? null);
  set({ ...state, open, activeId, fullscreen: open.length ? state.fullscreen : false });
}

export function setActiveArtifact(id: string) {
  if (state.activeId !== id) set({ ...state, activeId: id, focus: state.focus + 1 });
}

export function setFullscreen(fullscreen: boolean) {
  if (state.fullscreen !== fullscreen) set({ ...state, fullscreen });
}

/** Records a new version unless the content is the same as the latest one. */
export function addVersion(id: string, text: string, source: VersionSource) {
  const art = state.open.find((a) => a.id === id);
  if (!art) return;
  const last = art.versions[art.versions.length - 1];
  if (last && last.text === text) return;
  const n = (last?.n ?? 0) + 1;
  const versions = [...art.versions, { n, source, at: Date.now(), text }].slice(-MAX_VERSIONS);
  set({ ...state, open: state.open.map((a) => (a.id === id ? { ...a, versions } : a)) });
}

/** Where the next version came from, set by `notifyFilesChanged` until the body reloads. */
const pendingSource = new Map<string, VersionSource>();

export function takePendingSource(id: string): VersionSource {
  const s = pendingSource.get(id) ?? "refresh";
  pendingSource.delete(id);
  return s;
}

/**
 * Files under `root` changed (the agent edited them, a job task finished). Open artifacts on
 * that folder reload; with `paths`, a code artifact reloads only when its file is listed.
 */
export function notifyFilesChanged(root: string, paths: string[] | null, source: VersionSource = "agent") {
  let touched = false;
  const open = state.open.map((a) => {
    if (!sameRoot(a.spec.root, root) && !isInside(a.spec.root, root)) return a;
    // Terminals and the browser don't reload: the page has its own hot reload.
    // A canvas is left out of the per-file check on purpose: its screens are other files, so
    // it reloads on any change under its folder.
    if (
      a.spec.kind === "terminal" ||
      a.spec.kind === "browser" ||
      a.spec.kind === "task" ||
      a.spec.kind === "agentlog" ||
      a.spec.kind === "subagent"
    )
      return a;
    if (
      ["code", "file", "data", "sqlite", "sheet", "diagram", "document", "pdf", "slides", "image", "tokens"].includes(
        a.spec.kind,
      ) &&
      paths &&
      !paths.some((p) => samePath(p, a.spec.root, (a.spec as { path: string }).path))
    )
      return a;
    if (a.spec.kind === "diff" && a.spec.commit) return a;
    touched = true;
    pendingSource.set(a.id, source);
    return { ...a, rev: a.rev + 1 };
  });
  if (touched) set({ ...state, open });
}

/** Reloads one artifact (its Refresh button). */
export function refreshArtifact(id: string) {
  set({ ...state, open: state.open.map((a) => (a.id === id ? { ...a, rev: a.rev + 1 } : a)) });
}

function isInside(child: string, parent: string) {
  const c = child.replace(/\\/g, "/").toLowerCase();
  const p = parent.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  return c.startsWith(p + "/");
}

/** Whether `p` (absolute, or relative to `root`) names `rel` inside `root`. */
function samePath(p: string, root: string, rel: string) {
  return toRelative(root, p)?.toLowerCase() === rel.toLowerCase();
}

/** A path as the agent reported it, made relative to `root`; null when it is outside. */
export function toRelative(root: string, p: string): string | null {
  const norm = (s: string) => s.replace(/\\/g, "/").replace(/\/+$/, "");
  const r = norm(root);
  const full = norm(p.trim());
  if (!full) return null;
  if (!/^([a-zA-Z]:)?\//.test(full)) return full.replace(/^\.\//, "");
  if (full.toLowerCase().startsWith(r.toLowerCase() + "/")) return full.slice(r.length + 1);
  return null;
}

/** Artifacts holding edits that aren't on disk, by id. Editors keep it up to date with `useUnsaved`
 * (parts.tsx); closing a tab asks first when its artifact is here (useCloseArtifacts). */
const unsaved = new Set<string>();

export function setUnsaved(id: string, on: boolean) {
  if (on) unsaved.add(id);
  else unsaved.delete(id);
}

export const isUnsaved = (id: string) => unsaved.has(id);

// What the active artifact offers to the header's Copy, Download and Open buttons. Bodies
// register it while mounted; it is not React state, so typing in the editor re-renders nothing.
export interface ArtifactExport {
  /** Text for Copy and Download. */
  text?: () => string;
  /** Suggested file name for Download. */
  fileName?: string;
  /** Root-relative file for "Open in the Windows app". */
  openPath?: string;
  /** Opens the artifact's folder in Explorer when no file applies. */
  openFolder?: boolean;
}

const exports = new Map<string, ArtifactExport>();
const exportListeners = new Set<() => void>();

const exportShape = (e: ArtifactExport | undefined) =>
  e ? `${e.text ? "t" : ""}|${e.fileName ?? ""}|${e.openPath ?? ""}|${e.openFolder ? "f" : ""}` : "";

/** Bodies call this on every render; listeners hear only when what the buttons can do changes. */
export function registerExport(id: string, e: ArtifactExport | null) {
  const before = exportShape(exports.get(id));
  if (e) exports.set(id, e);
  else exports.delete(id);
  if (exportShape(e ?? undefined) !== before) exportListeners.forEach((l) => l());
}

export function getExport(id: string | null): ArtifactExport | undefined {
  return id ? exports.get(id) : undefined;
}

/** A string that changes when the active artifact's Copy, Download or Open availability does. */
export function exportKey(id: string | null): string {
  return exportShape(getExport(id));
}

export function subscribeExports(l: () => void) {
  exportListeners.add(l);
  return () => exportListeners.delete(l);
}

/** Line comments the owner wrote on a diff, waiting to go to the chat's composer. */
type CommentSink = (text: string) => void;
let commentSink: CommentSink | null = null;

export function setCommentSink(sink: CommentSink | null) {
  commentSink = sink;
}

/** Sends review comments to the open chat's composer; false when no chat can take them. */
export function sendToAgent(text: string): boolean {
  if (!commentSink) return false;
  commentSink(text);
  return true;
}

export function hasCommentSink() {
  return commentSink !== null;
}

/** Shell commands the agent ran, per folder (newest last), for the terminal's "The agent ran". */
const agentRuns = new Map<string, { command: string; at: number }[]>();
const agentListeners = new Set<() => void>();
const EMPTY_RUNS: { command: string; at: number }[] = [];

export function pushAgentCommand(root: string, command: string) {
  const key = root.replace(/[\\/]+$/, "").toLowerCase();
  const list = [...(agentRuns.get(key) ?? []), { command, at: Date.now() }].slice(-30);
  agentRuns.set(key, list);
  agentListeners.forEach((l) => l());
}

/** Empties the list of commands the agent ran in a folder (the terminal's "The agent ran"). */
export function clearAgentCommands(root: string) {
  agentRuns.delete(root.replace(/[\\/]+$/, "").toLowerCase());
  agentListeners.forEach((l) => l());
}

export function agentCommands(root: string) {
  return agentRuns.get(root.replace(/[\\/]+$/, "").toLowerCase()) ?? EMPTY_RUNS;
}

export function subscribeAgentCommands(l: () => void) {
  agentListeners.add(l);
  return () => agentListeners.delete(l);
}

/** Tools that change files, by the names Claude Code, Antigravity and the hub's own harness use. */
export function isEditTool(tool: string) {
  const t = tool.toLowerCase();
  return (
    /(^|_)(edit|write|multiedit|notebookedit|replace|create_file|write_file|write_to_file|apply_patch|str_replace)/.test(
      t,
    ) || ["edit", "write", "multiedit", "notebookedit"].includes(t)
  );
}

/** Tools that run a shell command. */
export function isShellTool(tool: string) {
  const t = tool.toLowerCase();
  return t === "bash" || t.includes("command") || t.includes("shell") || t === "powershell";
}

/** A command that starts a dev server the browser preview can show (T-066). */
export function isDevServerCommand(command: string) {
  return /\b(npm|pnpm|yarn|bun)\s+(run\s+)?(dev|start|serve|preview|storybook)\b|\b(vite|next\s+dev|astro\s+dev|ng\s+serve|webpack\s+serve|nuxt\s+dev|remix\s+dev)\b/i.test(
    command,
  );
}

/** Files the live component artifact can render (T-066). */
export function isComponentFile(path: string) {
  return /\.(tsx|jsx)$/i.test(path) && !/\.(test|spec|stories)\.[jt]sx$/i.test(path);
}
