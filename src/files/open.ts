// Opening a file from a card (T-089): text and code open in the editor tab, everything else in
// the read-only file viewer tab.
import { openArtifact } from "../artifacts/store";
import { fileKind } from "./paths";

/** Biggest file the editor tab opens whole; bigger text files open in the viewer, which reads the start. */
const EDITOR_MAX_BYTES = 1_500_000;

export function openFile(root: string, rel: string, line?: number, size = 0) {
  const kind = fileKind(rel);
  if ((kind === "code" || kind === "text") && size <= EDITOR_MAX_BYTES) {
    openArtifact({ kind: "code", root, path: rel, ...(line ? { line } : {}) }, "owner");
  } else {
    openArtifact({ kind: "file", root, path: rel }, "owner");
  }
}

/** Shows the chat folder's file list, where a missing file may be found again. */
export function openFolderTree(root: string) {
  openArtifact({ kind: "tree", root }, "owner");
}
