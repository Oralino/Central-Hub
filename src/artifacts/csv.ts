// CSV for the data artifacts (T-068): RFC 4180 parsing (quoted fields, doubled quotes,
// line breaks inside quotes) and writing. The separator is guessed from the first line.
import type { Cell } from "./api";

/** Comma, semicolon or tab: whichever the first line uses most outside quotes. */
export function guessSeparator(text: string, path = ""): string {
  if (/\.tsv$/i.test(path)) return "\t";
  const first = text.split(/\r?\n/, 1)[0] ?? "";
  let best = ",";
  let bestN = 0;
  for (const sep of [",", ";", "\t"]) {
    let n = 0;
    let quoted = false;
    for (const ch of first) {
      if (ch === '"') quoted = !quoted;
      else if (ch === sep && !quoted) n++;
    }
    if (n > bestN) [best, bestN] = [sep, n];
  }
  return best;
}

/** One parsed record and where it sits in the text (`end` is where its line break starts). */
export interface CsvRow {
  fields: string[];
  start: number;
  end: number;
}

export function parseCsvRows(text: string, sep = ","): CsvRow[] {
  const rows: CsvRow[] = [];
  let row: string[] = [];
  let field = "";
  // A field that was quoted counts even when empty, so a last line of `""` is kept.
  let touched = false;
  let quoted = false;
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (quoted) {
      if (ch === '"') {
        if (text[i + 1] === '"') {
          field += '"';
          i++;
        } else quoted = false;
      } else field += ch;
    } else if (ch === '"' && field === "") {
      quoted = true;
      touched = true;
    } else if (ch === sep) {
      row.push(field);
      field = "";
      touched = false;
    } else if (ch === "\n" || ch === "\r") {
      const end = i;
      if (ch === "\r" && text[i + 1] === "\n") i++;
      row.push(field);
      rows.push({ fields: row, start, end });
      row = [];
      field = "";
      touched = false;
      start = i + 1;
    } else field += ch;
  }
  if (field !== "" || touched || row.length) {
    row.push(field);
    rows.push({ fields: row, start, end: text.length });
  }
  return rows;
}

export function parseCsv(text: string, sep = ","): string[][] {
  return parseCsvRows(text, sep).map((r) => r.fields);
}

/** One record written back, quoting only the fields that need it. */
export function csvLine(fields: string[], sep: string): string {
  return fields.map((f) => quote(f, sep)).join(sep);
}

/**
 * The file with only the edited records rewritten (`edits`: record index → its fields).
 * Every other byte, quoting and line endings included, stays as it was.
 */
export function spliceCsv(text: string, rows: CsvRow[], edits: Map<number, string[]>, sep: string): string {
  let out = "";
  let at = 0;
  for (const i of [...edits.keys()].sort((a, b) => a - b)) {
    const row = rows[i];
    if (!row) continue;
    out += text.slice(at, row.start) + csvLine(edits.get(i) ?? row.fields, sep);
    at = row.end;
  }
  return out + text.slice(at);
}

function quote(v: Cell, sep: string): string {
  const s = v === null ? "" : String(v);
  return s.includes(sep) || /["\r\n]/.test(s) || /^\s|\s$/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
}

export function toCsv(rows: Cell[][], sep = ","): string {
  return rows.map((r) => r.map((v) => quote(v, sep)).join(sep)).join("\r\n") + "\r\n";
}
