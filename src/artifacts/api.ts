// Contract between the artifacts panel and the Rust `artifacts` module (T-064).
// Mirrors src-tauri/src/artifacts/mod.rs and terminal.rs. Every call names the folder the
// artifact was opened on (`root`); paths are relative to it, with `/` separators.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** Where the browser's body is, in CSS pixels from the window's top left. */
export interface BrowserRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** One thing the page's devtools script reported (src-tauri/src/browser/devtools.js). */
export type DevMessage =
  | { type: "ready" }
  | { type: "user-input" }
  | { type: "pick-ended" }
  | { type: "console"; level: "log" | "info" | "warn" | "error" | "debug"; text: string; source: string }
  | { type: "request"; method: string; url: string; status: number; ms: number; failed: boolean }
  | {
      type: "picked";
      label: string;
      selector: string;
      width: number;
      height: number;
      text: string;
      html: string;
      styles: Record<string, string>;
    };

/** An agent browser tool call, or the owner's pause being honoured (`browser://agent`). */
export interface BrowserAgentEvent {
  /** The browser (artifact id) the step or pause is about; other browsers ignore it. */
  id?: string;
  step?: number;
  tool: string;
  target?: string | null;
  paused: boolean;
}

/** What the browser toolbar shows (src-tauri/src/browser/mod.rs `StateEvent`). */
export interface BrowserState {
  id: string;
  url: string;
  title: string;
  loading: boolean;
}

export interface TreeFile {
  path: string;
  /** Two-letter `git status --porcelain` code (" M", "??", "A ", " D" ...); null when clean. */
  status: string | null;
}

export interface TreeListing {
  root: string;
  isRepo: boolean;
  branch: string | null;
  files: TreeFile[];
  truncated: boolean;
}

export interface FileContent {
  path: string;
  text: string | null;
  binary: boolean;
  tooLarge: boolean;
  size: number;
  modifiedMs: number;
}

export interface DiffResult {
  isRepo: boolean;
  baseLabel: string;
  baseCommit: string | null;
  diff: string;
  truncated: boolean;
}

export interface Commit {
  sha: string;
  parents: string[];
  author: string;
  timeMs: number;
  subject: string;
  refs: string[];
}

export interface GitLog {
  isRepo: boolean;
  head: string | null;
  branch: string | null;
  commits: Commit[];
  dirty: number;
}

export interface CommitFile {
  path: string;
  status: string;
  added: number | null;
  removed: number | null;
}

export interface CommitDetail {
  sha: string;
  author: string;
  timeMs: number;
  message: string;
  files: CommitFile[];
}

// Data artifacts (T-068, data.rs).
export interface SqliteColumn {
  name: string;
  declType: string;
  pk: boolean;
  notNull: boolean;
  references: string | null;
}

export interface SqliteTable {
  name: string;
  kind: "table" | "view";
  rows: number | null;
  columns: SqliteColumn[];
}

export interface SqliteSchema {
  sqliteVersion: string;
  size: number;
  tables: SqliteTable[];
}

export type Cell = string | number | boolean | null;

export interface QueryResult {
  columns: string[];
  rows: Cell[][];
  truncated: boolean;
  ms: number;
}

export interface Sheet {
  name: string;
  rows: Cell[][];
  /** `[row, col, "=SUM(B2:B3)"]`. */
  formulas: [number, number, string][];
  truncated: boolean;
}

export interface Workbook {
  sheets: Sheet[];
  size: number;
}

// Documents (T-069, slides.rs).
export interface SlideRun {
  text: string;
  size: number | null;
  bold: boolean;
  italic: boolean;
  color: string | null;
}

export interface SlideParagraph {
  level: number;
  align: string | null;
  bullet: boolean;
  runs: SlideRun[];
}

interface Frame {
  x: number;
  y: number;
  w: number;
  h: number;
}

export type SlideShape =
  | (Frame & {
      kind: "text";
      fill: string | null;
      placeholder: string | null;
      paragraphs: SlideParagraph[];
      anchor: string | null;
    })
  | (Frame & { kind: "picture"; media: string })
  | (Frame & { kind: "table"; rows: string[][] })
  | (Frame & { kind: "other"; label: string });

export interface Slide {
  index: number;
  title: string;
  background: string | null;
  shapes: SlideShape[];
  notes: string;
  hidden: boolean;
}

export interface Deck {
  width: number;
  height: number;
  slides: Slide[];
  textColor: string;
  size: number;
}

export const artifactsApi = {
  tree: (root: string) => invoke<TreeListing>("artifact_tree", { root }),
  readFile: (root: string, path: string) => invoke<FileContent>("artifact_read_file", { root, path }),
  writeFile: (root: string, path: string, text: string, expectedModifiedMs: number | null) =>
    invoke<number>("artifact_write_file", { root, path, text, expectedModifiedMs }),
  diff: (root: string, base: string | null, path: string | null) =>
    invoke<DiffResult>("artifact_diff", { root, base, path }),
  revertHunk: (root: string, patch: string) => invoke<{ backupId: string }>("artifact_revert_hunk", { root, patch }),
  reapplyHunk: (root: string, backupId: string) => invoke<void>("artifact_reapply_hunk", { root, backupId }),
  gitLog: (root: string, limit?: number) => invoke<GitLog>("artifact_git_log", { root, limit }),
  commit: (root: string, sha: string) => invoke<CommitDetail>("artifact_commit", { root, sha }),
  commitDiff: (root: string, sha: string) => invoke<DiffResult>("artifact_commit_diff", { root, sha }),
  /** Save dialog, then write; false when the owner cancelled. */
  download: (fileName: string, text: string) => invoke<boolean>("artifact_download", { fileName, text }),
  /** Save dialog for a binary export (PNG, ICO); false when the owner cancelled. */
  downloadBytes: (fileName: string, bytes: Uint8Array) =>
    invoke<boolean>("artifact_download_bytes", bytes, { headers: { "x-file-name": encodeURIComponent(fileName) } }),
  openExternal: (root: string, path: string | null) => invoke<void>("artifact_open_external", { root, path }),
  /** The folder's github.com page, or null when it has none. */
  repoUrl: (root: string) => invoke<string | null>("artifact_repo_url", { root }),
  openRepo: (root: string) => invoke<void>("artifact_open_repo", { root }),
  /** `owner` is the chat the browser belongs to: only that chat's agent drives it (T-125). `root` is that chat's
   * folder (empty: none), whose HTML files can be opened by path (T-170). */
  browserOpen: (id: string, url: string, r: BrowserRect, visible: boolean, owner: string, root: string) =>
    invoke<BrowserState>("browser_open", { id, url, x: r.x, y: r.y, w: r.w, h: r.h, visible, owner, root }),
  browserSetOwner: (id: string, owner: string) => invoke<void>("browser_set_owner", { id, owner }),
  browserBounds: (id: string, r: BrowserRect, visible: boolean) =>
    invoke<void>("browser_bounds", { id, x: r.x, y: r.y, w: r.w, h: r.h, visible }),
  browserGo: (id: string, action: "go" | "back" | "forward" | "reload" | "stop", url?: string, root?: string) =>
    invoke<void>("browser_go", { id, action, url: url ?? null, root: root ?? null }),
  browserClose: (id: string) => invoke<void>("browser_close", { id }),
  /** A PNG data URL of the page, shown while a hub overlay covers the native webview. */
  /** What the page's devtools script collected since the last call (console, requests, picks). */
  browserDevDrain: (id: string) => invoke<DevMessage[]>("browser_dev_drain", { id }),
  browserDevCmd: (id: string, cmd: "pick" | "unpick" | "unmark") => invoke<void>("browser_dev_cmd", { id, cmd }),
  /** Pauses or resumes the agent on one browser (T-125). */
  browserAgentPause: (id: string, paused: boolean) => invoke<void>("browser_agent_pause", { id, paused }),
  onBrowserAgent: (cb: (e: BrowserAgentEvent) => void): Promise<UnlistenFn> =>
    listen<BrowserAgentEvent>("browser://agent", (e) => cb(e.payload)),
  browserCapture: (id: string) => invoke<string>("browser_capture", { id }),
  onBrowserDownload: (cb: (e: { path: string | null; success: boolean }) => void): Promise<UnlistenFn> =>
    listen<{ path: string | null; success: boolean }>("browser://download", (e) => cb(e.payload)),
  onBrowserState: (cb: (e: BrowserState) => void): Promise<UnlistenFn> =>
    listen<BrowserState>("browser://state", (e) => cb(e.payload)),
  /** A chat's agent asked for its browser; `url` is set only when it has none open yet. `owner`
   * is that chat's key (T-125). */
  onBrowserOpen: (cb: (url: string | null, owner: string, root: string) => void): Promise<UnlistenFn> =>
    listen<{ url: string | null; owner: string; root: string | null }>("browser://open", (e) =>
      cb(e.payload.url, e.payload.owner, e.payload.root ?? ""),
    ),
  // Web artifacts (T-066, preview.rs).
  /** Dev servers answering on this PC now, as `http://localhost:<port>`. */
  previewPorts: () => invoke<string[]>("artifact_preview_ports"),
  sandboxUrl: () => invoke<string>("artifact_sandbox_url"),
  // Data artifacts (T-068, data.rs). The database is opened read-only for every call.
  sqliteSchema: (root: string, path: string) => invoke<SqliteSchema>("artifact_sqlite_schema", { root, path }),
  sqliteQuery: (root: string, path: string, sql: string) =>
    invoke<QueryResult>("artifact_sqlite_query", { root, path, sql }),
  readWorkbook: (root: string, path: string) => invoke<Workbook>("artifact_read_workbook", { root, path }),
  // Documents (T-069, slides.rs). Bytes come back as an ArrayBuffer.
  readBytes: (root: string, path: string) => invoke<ArrayBuffer>("artifact_read_bytes", { root, path }),
  readDeck: (root: string, path: string) => invoke<Deck>("artifact_read_deck", { root, path }),
  pptxMedia: (root: string, path: string, name: string) =>
    invoke<ArrayBuffer>("artifact_pptx_media", { root, path, name }),
};
