// Contract between the artifacts panel and the Rust `artifacts` module (T-064).
// Mirrors src-tauri/src/artifacts/mod.rs and terminal.rs. Every call names the folder the
// artifact was opened on (`root`); paths are relative to it, with `/` separators.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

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
  onTerminal: (cb: (e: TerminalEvent) => void): Promise<UnlistenFn> =>
    listen<TerminalEvent>("artifact-terminal", (e) => cb(e.payload)),
  // Web artifacts (T-066, preview.rs).
  previewOpen: (url: string) => invoke<PreviewTarget>("artifact_preview_open", { url }),
  /** Dev servers answering on this PC now, as `http://localhost:<port>`. */
  previewPorts: () => invoke<string[]>("artifact_preview_ports"),
  sandboxUrl: () => invoke<string>("artifact_sandbox_url"),
};
