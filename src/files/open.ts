// Opening a file from a reply card or path chip (T-089, T-227): HTML pages open directly in
// the built-in browser unless a line number was given, code and text open in the editor tab,
// and everything else opens in the read-only file viewer tab.
import { openArtifact, openPageInBrowser } from "../artifacts/store";
import { fileKind } from "./paths";

/** Biggest file the editor tab opens whole; bigger text files open in the viewer, which reads the start. */
const EDITOR_MAX_BYTES = 1_500_000;

/** Opens a file from a chat reply (`ReplyFiles`, `PathChip`) in the view that fits it best. */
export function openFile(root: string, rel: string, line?: number, size = 0) {
  const kind = fileKind(rel);
  if (kind === "html" && !line) {
    openPageInBrowser(root, rel);
  } else if ((kind === "code" || kind === "text" || kind === "html") && size <= EDITOR_MAX_BYTES) {
    openArtifact({ kind: "code", root, path: rel, ...(line ? { line } : {}) }, "owner");
  } else {
    openArtifact({ kind: "file", root, path: rel }, "owner");
  }
}

/** Opens a file's source in the code editor (or read-only viewer when over the size cap); called by PathChip's "Edit source". */
export function openFileSource(root: string, rel: string, line?: number, size = 0) {
  if (size <= EDITOR_MAX_BYTES) {
    openArtifact({ kind: "code", root, path: rel, ...(line ? { line } : {}) }, "owner");
  } else {
    openArtifact({ kind: "file", root, path: rel }, "owner");
  }
}

/** Shows the chat folder's file list, where a missing file may be found again. */
export function openFolderTree(root: string) {
  openArtifact({ kind: "tree", root }, "owner");
}
