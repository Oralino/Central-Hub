// Table helpers (T-089): CSV and TSV parsing and writing, which columns hold numbers, and
// the text a "Copy table" button puts on the clipboard. Pure, no imports.

/** Columns a table view shows at most. A one-line file of millions of commas must not become millions of cells. */
export const MAX_TABLE_COLUMNS = 60;

/** Parses delimited text (RFC 4180 quoting, CRLF or LF). Blank trailing lines are dropped.
 * `maxCols` keeps at most that many cells per row (the rest are read and dropped). */
export function parseDelimited(text: string, delimiter = ",", maxCols = Infinity): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let cell = "";
  let quoted = false;
  const src = text.charCodeAt(0) === 0xfeff ? text.slice(1) : text;
  for (let i = 0; i < src.length; i++) {
    const c = src[i];
    if (quoted) {
      if (c === '"') {
        if (src[i + 1] === '"') {
          cell += '"';
          i++;
        } else quoted = false;
      } else cell += c;
    } else if (c === '"' && cell === "") quoted = true;
    else if (c === delimiter) {
      if (row.length < maxCols) row.push(cell);
      cell = "";
    } else if (c === "\n" || c === "\r") {
      if (c === "\r" && src[i + 1] === "\n") i++;
      if (row.length < maxCols) row.push(cell);
      rows.push(row);
      row = [];
      cell = "";
    } else cell += c;
  }
  if (cell !== "" || row.length) {
    if (row.length < maxCols) row.push(cell);
    rows.push(row);
  }
  while (rows.length && rows[rows.length - 1].every((c) => c === "")) rows.pop();
  return rows;
}

/** Comma, tab or semicolon: whichever splits the first lines into the most equal columns. */
export function guessDelimiter(text: string, fileName = ""): string {
  if (/\.tsv$/i.test(fileName)) return "\t";
  // Only the start decides: a one-line file of millions of cells must not be split whole.
  const head = text.slice(0, 8192).split(/\r?\n/).slice(0, 5).filter(Boolean);
  let best = ",";
  let bestScore = 0;
  for (const d of [",", "\t", ";", "|"]) {
    const counts = head.map((l) => parseDelimited(l, d, MAX_TABLE_COLUMNS + 1)[0]?.length ?? 1);
    const first = counts[0] ?? 1;
    if (first < 2) continue;
    const score = counts.every((n) => n === first) ? first * 2 : first;
    if (score > bestScore) {
      best = d;
      bestScore = score;
    }
  }
  return best;
}

export function csvCell(v: string): string {
  return /[",\r\n]/.test(v) || /^\s|\s$/.test(v) ? `"${v.replace(/"/g, '""')}"` : v;
}

export function toCsv(rows: string[][]): string {
  return rows.map((r) => r.map(csvCell).join(",")).join("\r\n") + "\r\n";
}

/** Tab-separated, which pastes into a spreadsheet as cells. Tabs and line breaks inside cells become spaces. */
export function toTsv(rows: string[][]): string {
  return rows.map((r) => r.map((c) => c.replace(/[\t\r\n]+/g, " ")).join("\t")).join("\n");
}

const NUM =
  /^[-+−]?(?:[$€£¥]\s?)?(?:\d{1,3}(?:[,\u202f ]\d{3})+|\d+)(?:\.\d+)?\s?(?:%|[kKmMbB]|ms|s|KB|MB|GB)?$|^[-+−]?\.\d+%?$/;

export function isNumeric(cell: string): boolean {
  const t = cell.trim();
  return t !== "" && NUM.test(t);
}

/** Numeric value of a cell for sorting; NaN when it is not a number. */
export function toNumber(cell: string): number {
  const t = cell
    .trim()
    .replace(/[,\u202f ]/g, "")
    .replace("−", "-")
    .replace(/^[-+]?[$€£¥]/, (m) => (m[0] === "-" ? "-" : ""));
  return t === "" ? NaN : Number.parseFloat(t);
}

/** True for each column where every non-empty body cell is a number (and at least one is). */
export function numericColumns(body: string[][], columns: number): boolean[] {
  const out: boolean[] = [];
  for (let c = 0; c < columns; c++) {
    let seen = 0;
    let ok = true;
    for (const r of body) {
      const v = r[c] ?? "";
      if (v.trim() === "") continue;
      seen++;
      if (!isNumeric(v)) {
        ok = false;
        break;
      }
    }
    out.push(ok && seen > 0);
  }
  return out;
}

/** Widest row; shorter rows are padded when shown. */
export function columnCount(rows: string[][]): number {
  return rows.reduce((n, r) => Math.max(n, r.length), 0);
}

/** A file name for a downloaded table, from a title or fallback. */
export function csvFileName(title: string | undefined): string {
  const base = (title ?? "table")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
  return `${base || "table"}.csv`;
}
