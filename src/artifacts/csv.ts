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

export function parseCsv(text: string, sep = ","): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let field = "";
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (quoted) {
      if (ch === '"') {
        if (text[i + 1] === '"') {
          field += '"';
          i++;
        } else quoted = false;
      } else field += ch;
    } else if (ch === '"' && field === "") quoted = true;
    else if (ch === sep) {
      row.push(field);
      field = "";
    } else if (ch === "\n" || ch === "\r") {
      if (ch === "\r" && text[i + 1] === "\n") i++;
      row.push(field);
      rows.push(row);
      row = [];
      field = "";
    } else field += ch;
  }
  if (field !== "" || row.length) {
    row.push(field);
    rows.push(row);
  }
  return rows;
}

function quote(v: Cell, sep: string): string {
  const s = v === null ? "" : String(v);
  return s.includes(sep) || /["\r\n]/.test(s) || /^\s|\s$/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
}

export function toCsv(rows: Cell[][], sep = ","): string {
  return rows.map((r) => r.map((v) => quote(v, sep)).join(sep)).join("\r\n") + "\r\n";
}
