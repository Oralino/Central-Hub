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

export type TerminalEvent =
  | { kind: "line"; runId: string; text: string }
  | { kind: "exit"; runId: string; code: number }
  | { kind: "failed"; runId: string; error: string }
  | { kind: "stopped"; runId: string };

/** Where the browser preview loads a dev server (T-066): `proxy + path` is the iframe's src. */
export interface PreviewTarget {
  /** The loopback proxy's origin, `http://127.0.0.1:<port>`. */
  proxy: string;
  path: string;
  /** The dev server, `http://localhost:5173`. */
  target: string;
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
  openExternal: (root: string, path: string | null) => invoke<void>("artifact_open_external", { root, path }),
  terminalRun: (root: string, command: string) => invoke<string>("artifact_terminal_run", { root, command }),
  terminalStop: (runId: string) => invoke<void>("artifact_terminal_stop", { runId }),
  browserOpen: (id: string, url: string, r: BrowserRect, visible: boolean) =>
    invoke<void>("browser_open", { id, url, x: r.x, y: r.y, w: r.w, h: r.h, visible }),
  browserBounds: (id: string, r: BrowserRect, visible: boolean) =>
    invoke<void>("browser_bounds", { id, x: r.x, y: r.y, w: r.w, h: r.h, visible }),
  browserGo: (id: string, action: "go" | "back" | "forward" | "reload" | "stop", url?: string) =>
    invoke<void>("browser_go", { id, action, url: url ?? null }),
  browserClose: (id: string) => invoke<void>("browser_close", { id }),
  /** A PNG data URL of the page, shown while a hub overlay covers the native webview. */
  browserCapture: (id: string) => invoke<string>("browser_capture", { id }),
  onBrowserDownload: (cb: (e: { path: string | null; success: boolean }) => void): Promise<UnlistenFn> =>
    listen<{ path: string | null; success: boolean }>("browser://download", (e) => cb(e.payload)),
  onBrowserState: (cb: (e: BrowserState) => void): Promise<UnlistenFn> =>
    listen<BrowserState>("browser://state", (e) => cb(e.payload)),
  /** The agent asked for the browser; `url` is set only when none is open yet. */
  onBrowserOpen: (cb: (url: string | null) => void): Promise<UnlistenFn> =>
    listen<{ url: string | null }>("browser://open", (e) => cb(e.payload.url)),
  onTerminal: (cb: (e: TerminalEvent) => void): Promise<UnlistenFn> =>
    listen<TerminalEvent>("artifact-terminal", (e) => cb(e.payload)),
  // Web artifacts (T-066, preview.rs).
  previewOpen: (url: string) => invoke<PreviewTarget>("artifact_preview_open", { url }),
  /** Dev servers answering on this PC now, as `http://localhost:<port>`. */
  previewPorts: () => invoke<string[]>("artifact_preview_ports"),
  sandboxUrl: () => invoke<string>("artifact_sandbox_url"),
};
