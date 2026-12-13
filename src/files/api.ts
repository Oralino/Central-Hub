// Contract between the file cards, the file viewer and the Rust `files` module (T-089).
// Mirrors src-tauri/src/files. Every call names the chat's folder (`root`); paths are as the
// agent wrote them (relative, Windows or POSIX) and the back end decides what is allowed.
import { invoke, convertFileSrc } from "@tauri-apps/api/core";

export type ProbeState = "file" | "dir" | "missing" | "outside" | "blocked" | "unreadable";

export interface FileProbe {
  input: string;
  state: ProbeState;
  /** Path inside the folder, with `/` separators; absent when outside or blocked. */
  rel: string | null;
  size: number;
  modifiedMs: number;
  /** Plain words for a card that can't open the file. */
  reason: string | null;
}

export interface TextSlice {
  text: string;
  size: number;
  truncated: boolean;
  binary: boolean;
}

export interface ArchiveListing {
  entries: { name: string; size: number; isDir: boolean }[];
  total: number;
  truncated: boolean;
}

export interface DocText {
  kind: string;
  parts: string[];
  truncated: boolean;
}

export interface SheetData {
  sheetNames: string[];
  sheet: number;
  rows: string[][];
  truncated: boolean;
}

export const filesApi = {
  probe: (root: string, paths: string[]) => invoke<FileProbe[]>("file_probe", { root, paths }),
  readText: (root: string, path: string, maxBytes?: number) =>
    invoke<TextSlice>("file_read_text", { root, path, maxBytes: maxBytes ?? null }),
  /** A URL the page can load (image, PDF, audio, video) through the asset protocol. */
  serveUrl: async (root: string, path: string) => convertFileSrc(await invoke<string>("file_serve", { root, path })),
  archiveList: (root: string, path: string) => invoke<ArchiveListing>("file_archive_list", { root, path }),
  docText: (root: string, path: string) => invoke<DocText>("file_doc_text", { root, path }),
  sheet: (root: string, path: string, sheet?: number) =>
    invoke<SheetData>("file_sheet", { root, path, sheet: sheet ?? null }),
  tomlJson: (root: string, path: string) => invoke<unknown>("file_toml_json", { root, path }),
  reveal: (root: string, path: string) => invoke<void>("file_reveal", { root, path }),
};
