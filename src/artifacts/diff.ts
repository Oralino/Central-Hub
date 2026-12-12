// Unified diff parsing for the diff artifact (T-064). Reads git's output into files and
// hunks, and rebuilds a single hunk as a patch `git apply -R` accepts (the Reject button).

export type LineType = "context" | "add" | "del" | "note";

export interface DiffLine {
  type: LineType;
  text: string;
  oldNo: number | null;
  newNo: number | null;
}

export interface Hunk {
  header: string;
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  /** Text after the second @@ (often the enclosing function). */
  section: string;
  lines: DiffLine[];
  /** The hunk's own lines as git wrote them, for rebuilding a patch. */
  raw: string[];
}

export type FileStatus = "modified" | "added" | "deleted" | "renamed" | "copied";

export interface DiffFile {
  oldPath: string;
  newPath: string;
  /** The path to show and open: the new one unless the file was deleted. */
  path: string;
  status: FileStatus;
  binary: boolean;
  /** `diff --git`, mode, index, rename, `---` and `+++` lines. */
  headerLines: string[];
  hunks: Hunk[];
  added: number;
  removed: number;
}

const HUNK_RE = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@ ?(.*)$/;

function unquote(p: string): string {
  if (p.startsWith('"') && p.endsWith('"')) {
    try {
      return JSON.parse(p) as string;
    } catch {
      return p.slice(1, -1);
    }
  }
  return p;
}

function stripPrefix(p: string): string {
  const u = unquote(p.trim().split("\t")[0]);
  return u.replace(/^[ab]\//, "");
}

export function parseDiff(text: string): DiffFile[] {
  const files: DiffFile[] = [];
  let file: DiffFile | null = null;
  let hunk: Hunk | null = null;
  let oldNo = 0;
  let newNo = 0;
  const lines = text.split("\n");
  if (lines.length && lines[lines.length - 1] === "") lines.pop();

  for (const line of lines) {
    if (line.startsWith("diff --git ")) {
      const m = /^diff --git (?:"?a\/(.+?)"?) (?:"?b\/(.+?)"?)$/.exec(line);
      const a = m ? unquote(m[1]) : "";
      const b = m ? unquote(m[2]) : "";
      file = {
        oldPath: a,
        newPath: b,
        path: b || a,
        status: "modified",
        binary: false,
        headerLines: [line],
        hunks: [],
        added: 0,
        removed: 0,
      };
      files.push(file);
      hunk = null;
      continue;
    }
    if (!file) continue;
    // Some tools strip the space of an empty context line.
    if (hunk && line === "" && oldNo < hunk.oldStart + hunk.oldLines) {
      hunk.raw.push(" ");
      hunk.lines.push({ type: "context", text: "", oldNo: oldNo++, newNo: newNo++ });
      continue;
    }
    if (!hunk || !(line.startsWith(" ") || line.startsWith("+") || line.startsWith("-") || line.startsWith("\\"))) {
      const hm = HUNK_RE.exec(line);
      if (hm) {
        hunk = {
          header: line,
          oldStart: Number(hm[1]),
          oldLines: hm[2] === undefined ? 1 : Number(hm[2]),
          newStart: Number(hm[3]),
          newLines: hm[4] === undefined ? 1 : Number(hm[4]),
          section: hm[5] ?? "",
          lines: [],
          raw: [line],
        };
        oldNo = hunk.oldStart;
        newNo = hunk.newStart;
        file.hunks.push(hunk);
        continue;
      }
      if (hunk) hunk = null;
      file.headerLines.push(line);
      if (line.startsWith("new file mode")) file.status = "added";
      else if (line.startsWith("deleted file mode")) file.status = "deleted";
      else if (line.startsWith("rename from ")) {
        file.status = "renamed";
        file.oldPath = line.slice("rename from ".length);
      } else if (line.startsWith("rename to ")) {
        file.newPath = line.slice("rename to ".length);
        file.path = file.newPath;
      } else if (line.startsWith("copy from ")) file.status = "copied";
      else if (line.startsWith("Binary files ") || line === "GIT binary patch") file.binary = true;
      else if (line.startsWith("--- ")) {
        const p = line.slice(4);
        if (p.trim() !== "/dev/null") file.oldPath = stripPrefix(p);
      } else if (line.startsWith("+++ ")) {
        const p = line.slice(4);
        if (p.trim() !== "/dev/null") {
          file.newPath = stripPrefix(p);
          file.path = file.newPath;
        } else {
          file.path = file.oldPath;
        }
      }
      continue;
    }
    hunk.raw.push(line);
    const body = line.slice(1);
    if (line.startsWith("+")) {
      hunk.lines.push({ type: "add", text: body, oldNo: null, newNo: newNo++ });
      file.added++;
    } else if (line.startsWith("-")) {
      hunk.lines.push({ type: "del", text: body, oldNo: oldNo++, newNo: null });
      file.removed++;
    } else if (line.startsWith("\\")) {
      hunk.lines.push({ type: "note", text: line.slice(2), oldNo: null, newNo: null });
    } else {
      hunk.lines.push({ type: "context", text: body, oldNo: oldNo++, newNo: newNo++ });
    }
  }
  for (const f of files) if (f.status === "deleted") f.path = f.oldPath;
  return files;
}

/** A patch holding one hunk of `file`, for `git apply`. */
export function hunkPatch(file: DiffFile, hunk: Hunk): string {
  return [...file.headerLines, ...hunk.raw].join("\n") + "\n";
}

/** A patch holding every hunk of `file`. */
export function filePatch(file: DiffFile): string {
  return [...file.headerLines, ...file.hunks.flatMap((h) => h.raw)].join("\n") + "\n";
}

/** Split view rows: deletions and additions of one change block side by side. */
export interface SplitRow {
  left: DiffLine | null;
  right: DiffLine | null;
}

export function splitRows(hunk: Hunk): SplitRow[] {
  const rows: SplitRow[] = [];
  let dels: DiffLine[] = [];
  let adds: DiffLine[] = [];
  const flush = () => {
    const n = Math.max(dels.length, adds.length);
    for (let i = 0; i < n; i++) rows.push({ left: dels[i] ?? null, right: adds[i] ?? null });
    dels = [];
    adds = [];
  };
  for (const l of hunk.lines) {
    if (l.type === "del") dels.push(l);
    else if (l.type === "add") adds.push(l);
    else {
      flush();
      if (l.type === "context") rows.push({ left: l, right: l });
    }
  }
  flush();
  return rows;
}

/** A stable key for a hunk, so review marks survive a reload that didn't change it. */
export function hunkKey(file: DiffFile, hunk: Hunk): string {
  let h = 0;
  for (const s of hunk.raw) for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) | 0;
  return `${file.path}:${h}`;
}
