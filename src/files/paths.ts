// Finding file paths in a reply and telling what kind of file each is (T-089). Pure text
// code with no imports, so `npm test` runs it with plain Node. Works on any model's output:
// Windows and POSIX paths, relative to the chat folder, in backticks, in links, with line
// numbers (`file.ts:12`, `file.ts:12:5`, `file.ts#L12`). Fenced code blocks are skipped.

export type CandidateSource = "code" | "link" | "bare";

export interface PathCandidate {
  /** The text exactly as written, without line numbers. */
  path: string;
  line?: number;
  col?: number;
  source: CandidateSource;
  /** Offsets of the whole match (including backticks, link and line number) in the text. */
  start: number;
  end: number;
  /** For a line that was only a path: the line as written, so it can stay as text when no file is there. */
  raw?: string;
}

/** Extensions of files people open. A name with one of these counts as a file even with no folder. */
const KNOWN_EXT = new Set(
  (
    "ts tsx js jsx mjs cjs json jsonc yaml yml toml ini cfg conf env lock md mdx txt rst log csv tsv xlsx xls ods " +
    "pdf doc docx ppt pptx odt rtf html htm css scss sass less svg png jpg jpeg gif webp bmp ico avif tiff " +
    "mp3 wav ogg flac m4a aac mp4 webm mov mkv avi m4v zip tar gz tgz 7z rar rs py rb go java kt swift c h cpp hpp cs " +
    "php sh bash zsh ps1 bat cmd sql graphql proto vue svelte astro xml xsd wasm exe dll msi bin db sqlite " +
    // Key and certificate files: named in a reply they get a "never opened" card, not plain text.
    "pem key crt cer pfx p12 ppk kdbx jks gpg p8 " +
    "gradle dockerfile makefile ipynb tex bib"
  ).split(" "),
);

const URL_RE = /\b[a-zA-Z][a-zA-Z0-9+.-]*:\/\/[^\s<>"'`)\]]*/g;
const WIN_ABS = /^[a-zA-Z]:[\\/]/;

/** Lowercase extension without the dot ("" when none). */
export function extOf(path: string): string {
  const name = baseName(path);
  const i = name.lastIndexOf(".");
  if (i <= 0 || i === name.length - 1) return name.startsWith(".") ? name.slice(1).toLowerCase() : "";
  return name.slice(i + 1).toLowerCase();
}

export function baseName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

export function dirName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  parts.pop();
  return parts.join("/");
}

const hasSeparator = (p: string) => /[\\/]/.test(p);

/** Splits `file.ts:12:5` or `file.ts#L12` into path and position. Windows drive colons are kept. */
export function splitPosition(raw: string): { path: string; line?: number; col?: number } {
  const hash = /^(.*?)#L(\d+)(?:-L?\d+)?$/.exec(raw);
  if (hash) return { path: hash[1], line: Number(hash[2]) };
  const m = /^(.*?[^\s:]):(\d+)(?::(\d+))?$/.exec(raw);
  if (m && !/^[a-zA-Z]$/.test(m[1])) {
    return { path: m[1], line: Number(m[2]), ...(m[3] ? { col: Number(m[3]) } : {}) };
  }
  return { path: raw };
}

/** Whether `s` (no position) reads as a file path rather than a word, a URL or a code expression. */
export function looksLikePath(s: string): boolean {
  if (!s || s.length > 400) return false;
  if (/[*?<>|"]/.test(s.replace(/^[a-zA-Z]:/, ""))) return false;
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(s) && !/^file:\/\//i.test(s)) return false;
  if (/^(mailto|data|javascript):/i.test(s)) return false;
  if (/[(){};=]/.test(s)) return false;
  if (/^\d+(\.\d+)*$/.test(s)) return false;
  if (/^v?\d+\.\d+/.test(baseName(s)) && !KNOWN_EXT.has(extOf(s))) return false;
  const ext = extOf(s);
  if (!ext) return false;
  if (KNOWN_EXT.has(ext)) return true;
  // An unusual extension counts only with a folder in front and a short extension.
  return hasSeparator(s) && /^[a-z0-9]{1,5}$/.test(ext) && /[a-zA-Z]/.test(baseName(s));
}

/** Blanks out URLs so a path-looking tail of a web address is never taken for a file. */
function maskUrls(text: string): string {
  return text.replace(URL_RE, (m) => " ".repeat(m.length));
}

/** Character ranges of fenced code blocks (``` or ~~~). */
function fenceRanges(text: string): [number, number][] {
  const out: [number, number][] = [];
  const re = /^[ \t]*(```|~~~)[^\n]*\n[\s\S]*?(?:\n[ \t]*\1[ \t]*(?:\n|$)|$)/gm;
  let m: RegExpExecArray | null;
  while ((m = re.exec(text))) out.push([m.index, m.index + m[0].length]);
  return out;
}

const inRanges = (i: number, ranges: [number, number][]) => ranges.some(([a, b]) => i >= a && i < b);

/** Trailing sentence punctuation that is not part of a bare path. */
function trimBare(s: string): string {
  return s.replace(/[.,;:!?)\]}'"]+$/, "");
}

/** All file paths mentioned in `text`, in order, outside fenced code blocks. */
export function findPaths(text: string): PathCandidate[] {
  const fences = fenceRanges(text);
  const masked = maskUrls(text);
  const found: PathCandidate[] = [];
  const taken: [number, number][] = [];
  const free = (a: number, b: number) => !taken.some(([x, y]) => a < y && b > x);
  const add = (raw: string, source: CandidateSource, start: number, end: number) => {
    if (inRanges(start, fences) || !free(start, end)) return;
    const { path, line, col } = splitPosition(raw.trim());
    const clean = path.replace(/^file:\/\/\/?/i, (m) => (m.length === 8 ? "" : "/"));
    if (!looksLikePath(clean.replace(/^file:\/\/\/?/i, ""))) return;
    taken.push([start, end]);
    found.push({ path, ...(line ? { line } : {}), ...(col ? { col } : {}), source, start, end });
  };

  // Markdown links: [label](target). The target is the path; a web link is not.
  for (const m of text.matchAll(/\[([^\]\n]*)\]\(\s*<?([^)\s>]+(?:\s[^)>]*?)?)>?\s*\)/g)) {
    const target = decodeSafe(m[2].trim());
    if (target.startsWith("#")) continue;
    add(target, "link", m.index!, m.index! + m[0].length);
  }
  // Inline code: `path`, spaces allowed when it ends in a known extension.
  for (const m of text.matchAll(/(?<!`)`([^`\n]+)`(?!`)/g)) {
    const inner = m[1].trim();
    if (/\s/.test(inner) && !/\.[a-zA-Z0-9]{1,5}(?::\d+(?::\d+)?)?$/.test(inner)) continue;
    if (/\s/.test(inner) && !(WIN_ABS.test(inner) || hasSeparator(inner))) continue;
    add(inner, "code", m.index!, m.index! + m[0].length);
  }
  // Bare paths: absolute Windows or POSIX, or with at least one folder.
  const bare =
    /(?<![\w./\\:~-])((?:[a-zA-Z]:[\\/]|\.{1,2}[\\/]|\/)?(?:[\w@.-]+[\\/])+[\w@.-]+\.[A-Za-z0-9]{1,8}(?:(?::\d+(?::\d+)?)|(?:#L\d+(?:-L?\d+)?))?)/g;
  for (const m of masked.matchAll(bare)) {
    const raw = trimBare(m[1]);
    add(raw, "bare", m.index!, m.index! + raw.length);
  }
  return found.sort((a, b) => a.start - b.start);
}

function decodeSafe(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}

// ---------------------------------------------------------------------------------------
// Reply layout: text segments and card groups

export type Segment =
  | { type: "text"; text: string }
  /** Lines that were nothing but a path: shown as cards in place of the text. */
  | { type: "files"; paths: PathCandidate[] };

const LIST_MARK = /^\s*(?:[-*+]|\d+[.)])\s+/;

/** Whether a whole line is just one path (bullet, bold and backticks allowed around it). */
export function pathOnlyLine(line: string): PathCandidate | null {
  let s = line.replace(LIST_MARK, "").trim();
  s = s
    .replace(/^\*\*(.+)\*\*$/, "$1")
    .replace(/^__(.+)__$/, "$1")
    .trim();
  if (!s) return null;
  const quoted = /^`([^`]+)`$/.exec(s);
  const link = /^\[[^\]]*\]\(\s*<?([^)\s>]+)>?\s*\)$/.exec(s);
  const raw = quoted ? quoted[1].trim() : link ? decodeSafe(link[1]) : s;
  if (/\s/.test(raw) && !quoted && !WIN_ABS.test(raw)) return null;
  const { path, line: ln, col } = splitPosition(raw);
  const clean = path.replace(/^file:\/\/\/?/i, "");
  if (!looksLikePath(clean)) return null;
  // A bare unbacked name with no folder ("Notes.md") is ordinary prose, not a card.
  if (!quoted && !link && !hasSeparator(clean)) return null;
  return {
    path,
    ...(ln ? { line: ln } : {}),
    ...(col ? { col } : {}),
    source: quoted ? "code" : link ? "link" : "bare",
    start: 0,
    end: line.length,
    raw: line,
  };
}

/**
 * Cuts a reply into text and card groups: lines that hold only a path become cards; the
 * paths mentioned inside sentences are returned apart, to be listed after the text.
 */
export function layoutReply(text: string): { segments: Segment[]; mentioned: PathCandidate[] } {
  const lines = text.split("\n");
  const segments: Segment[] = [];
  let buf: string[] = [];
  let group: PathCandidate[] = [];
  let fence: string | null = null;
  const flushText = () => {
    if (buf.length) segments.push({ type: "text", text: buf.join("\n") });
    buf = [];
  };
  const flushFiles = () => {
    if (group.length) segments.push({ type: "files", paths: group });
    group = [];
  };
  for (const line of lines) {
    const f = /^\s*(```|~~~)/.exec(line);
    if (f) {
      if (!fence) fence = f[1];
      else if (fence === f[1]) fence = null;
    }
    const only = fence || f ? null : pathOnlyLine(line);
    if (only) {
      flushText();
      group.push(only);
    } else {
      // A blank line between two path-only lines keeps the group together.
      if (group.length && !line.trim()) continue;
      flushFiles();
      buf.push(line);
    }
  }
  flushFiles();
  flushText();
  const cardKeys = new Set(segments.flatMap((s) => (s.type === "files" ? s.paths.map((p) => normalKey(p.path)) : [])));
  const textOnly = segments.map((s) => (s.type === "text" ? s.text : "")).join("\n");
  const seen = new Set<string>();
  const mentioned: PathCandidate[] = [];
  for (const c of findPaths(textOnly)) {
    const k = normalKey(c.path);
    if (cardKeys.has(k) || seen.has(k)) continue;
    seen.add(k);
    mentioned.push(c);
  }
  return { segments, mentioned };
}

export function normalKey(path: string): string {
  return path.replace(/\\/g, "/").replace(/^\.\//, "").toLowerCase();
}

// ---------------------------------------------------------------------------------------
// File kinds

export type FileKind =
  | "code"
  | "markdown"
  | "image"
  | "pdf"
  | "table"
  | "data"
  | "audio"
  | "video"
  | "html"
  | "doc"
  | "archive"
  | "text"
  | "other";

const KINDS: [FileKind, string][] = [
  ["markdown", "md mdx markdown"],
  ["image", "png jpg jpeg gif webp svg bmp ico avif"],
  ["pdf", "pdf"],
  ["table", "csv tsv xlsx"],
  ["data", "json jsonc yaml yml toml"],
  ["audio", "mp3 wav ogg flac m4a aac"],
  ["video", "mp4 webm mov mkv m4v"],
  ["html", "html htm"],
  ["doc", "docx pptx"],
  ["archive", "zip tar gz tgz 7z rar jar"],
  ["text", "txt log rst ini cfg conf env lock"],
  [
    "code",
    "ts tsx js jsx mjs cjs css scss sass less rs py rb go java kt swift c h cpp hpp cs php sh bash zsh ps1 bat cmd sql graphql proto vue svelte astro xml xsd sh gradle dockerfile makefile ipynb tex bib",
  ],
];

const KIND_BY_EXT = new Map<string, FileKind>(
  KINDS.flatMap(([k, exts]) => exts.split(" ").map((e) => [e, k] as const)),
);

export function fileKind(path: string): FileKind {
  return KIND_BY_EXT.get(extOf(path)) ?? "other";
}

/** The two to four letters on a card's tile. */
export function extLabel(path: string): string {
  const e = extOf(path);
  return e ? e.slice(0, 4).toUpperCase() : "FILE";
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb < 10 ? kb.toFixed(1) : Math.round(kb)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb < 10 ? mb.toFixed(1) : Math.round(mb)} MB`;
  return `${(mb / 1024).toFixed(1)} GB`;
}
