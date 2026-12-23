// Spreadsheet artifact (T-068): .csv/.tsv read and parsed here, .xlsx/.xlsm read by the
// core (calamine). A grid with column letters and row numbers, a formula bar for the
// selected cell, sort and filter, sheet tabs, Sum/Avg/Count of the selection, a bar chart of
// a numeric column, and cells the last change touched tinted. CSV cells can be edited and
// saved (Ctrl+S), with the same "changed on disk" check as the code editor; workbooks are
// read-only here and open in Excel from the header.
//
// CSV cells keep their text as written ("007", "1,234", "1.50", long ids): numbers are
// derived only to sort, sum and chart, the grid shows the original text, and saving
// rewrites only the edited records, so every other byte and the line endings stay.
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Button, Callout, Icon, TabStrip, inputClass, useToast } from "../ui";
import { api } from "./client";
import { csvLine, guessSeparator, parseCsv, parseCsvRows, spliceCsv, toCsv, type CsvRow } from "./csv";
import { BodyState, SubHeader, VersionPicker, useArtifactExport, useUnsaved } from "./parts";
import { CellText, formatBytes } from "./SqliteArtifact";
import type { BodyProps } from "./ArtifactPanel";
import type { Cell, Sheet } from "./api";
import { addVersion, baseName, refreshArtifact, takePendingSource, type FileSpec } from "./store";

const isCsv = (p: string) => /\.(csv|tsv)$/i.test(p);

/** 0 → A, 25 → Z, 26 → AA. */
export function colName(i: number): string {
  let s = "";
  for (let n = i + 1; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(65 + ((n - 1) % 26)) + s;
  return s;
}

/** The value used to sort, sum and chart a CSV cell; the cell still shows its text. */
function csvCell(s: string): Cell {
  const t = s.trim();
  if (t !== "" && /^-?(\d{1,3}(,\d{3})+|\d+)(\.\d+)?$/.test(t)) return Number(t.replace(/,/g, ""));
  return s === "" ? null : s;
}

function csvSheets(text: string, path: string): { sheets: Sheet[]; sep: string; records: CsvRow[] } {
  const sep = guessSeparator(text, path);
  const records = parseCsvRows(text, sep);
  const rows = records.map((r) => r.fields.map(csvCell));
  return { sheets: [{ name: baseName(path), rows, formulas: [], truncated: false }], sep, records };
}

/** The CSV file as loaded, plus the owner's unsaved edits (record index → its fields). */
interface CsvSource {
  modifiedMs: number;
  sep: string;
  text: string;
  records: CsvRow[];
  edits: Map<number, string[]>;
}

/** A version's sheets: CSV text as is, workbooks as their JSON. */
function sheetsOf(text: string, path: string): Sheet[] | null {
  try {
    return isCsv(path) ? csvSheets(text, path).sheets : (JSON.parse(text) as Sheet[]);
  } catch {
    return null;
  }
}

interface Pos {
  r: number;
  c: number;
}

const fmt = (n: number) => n.toLocaleString(undefined, { maximumFractionDigits: 2 });

export default function SheetArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as FileSpec;
  const toast = useToast();
  const csv = isCsv(spec.path);
  const [sheets, setSheets] = useState<Sheet[] | null>(null);
  const [size, setSize] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [sheetIx, setSheetIx] = useState(0);
  const [sel, setSel] = useState<{ a: Pos; b: Pos }>({ a: { r: 1, c: 0 }, b: { r: 1, c: 0 } });
  const [sort, setSort] = useState<{ c: number; dir: 1 | -1 } | null>(null);
  const [filter, setFilter] = useState("");
  const [chart, setChart] = useState(false);
  const [viewing, setViewing] = useState<number | null>(null);
  const [editing, setEditing] = useState<{ pos: Pos; text: string } | null>(null);
  const [dirty, setDirty] = useState(false);
  useUnsaved(artifact.id, dirty);
  const [source, setSource] = useState<CsvSource | null>(null);
  const grid = useRef<HTMLDivElement>(null);

  const firstRev = useRef(true);
  useEffect(() => {
    if (dirty) return; // the owner's unsaved edits win until saved or discarded
    let alive = true;
    const origin = firstRev.current ? "opened" : takePendingSource(artifact.id);
    firstRev.current = false;
    (async () => {
      try {
        if (csv) {
          const f = await api.readFile(spec.root, spec.path);
          if (f.binary || f.tooLarge || f.text === null)
            throw new Error(f.tooLarge ? "This file is too large to show here." : "This file isn't text.");
          const { sheets: s, sep, records } = csvSheets(f.text, spec.path);
          if (!alive) return;
          setSource({ modifiedMs: f.modifiedMs, sep, text: f.text, records, edits: new Map() });
          setSize(f.size);
          setSheets(s);
          addVersion(artifact.id, f.text, origin);
        } else {
          const wb = await api.readWorkbook(spec.root, spec.path);
          if (!alive) return;
          setSize(wb.size);
          setSheets(wb.sheets);
          addVersion(artifact.id, JSON.stringify(wb.sheets), origin);
        }
        setError(null);
      } catch (e) {
        if (alive) setError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      alive = false;
    };
  }, [artifact.rev, artifact.id, spec.root, spec.path, csv]); // eslint-disable-line react-hooks/exhaustive-deps

  const versions = artifact.versions;
  const shownN = viewing ?? versions[versions.length - 1]?.n ?? 0;
  const viewed = useMemo(
    () => (viewing === null ? sheets : sheetsOf(versions.find((v) => v.n === viewing)?.text ?? "", spec.path)),
    [viewing, sheets, versions, spec.path],
  );
  const previous = useMemo(() => {
    const t = versions.find((v) => v.n === shownN - 1)?.text;
    return t === undefined ? null : sheetsOf(t, spec.path);
  }, [versions, shownN, spec.path]);

  // The text of each CSV cell in the version shown, as written in the file.
  const viewedText = useMemo((): string[][] | null => {
    if (!csv) return null;
    if (viewing === null) return source ? source.records.map((r, i) => source.edits.get(i) ?? r.fields) : null;
    const t = versions.find((v) => v.n === viewing)?.text;
    return t === undefined ? null : parseCsv(t, guessSeparator(t, spec.path));
  }, [csv, viewing, source, versions, spec.path]);

  const sheet = viewed?.[Math.min(sheetIx, (viewed?.length ?? 1) - 1)];
  const prevSheet = previous?.find((s) => s.name === sheet?.name) ?? null;
  const rows = useMemo(() => sheet?.rows ?? [], [sheet]);
  const width = Math.max(1, ...rows.map((r) => r.length));
  // The first row is a header when every filled cell in it is text.
  const header =
    rows.length > 1 && rows[0].some((v) => v !== null) && rows[0].every((v) => v === null || typeof v === "string");
  const formulas = useMemo(() => new Map((sheet?.formulas ?? []).map(([r, c, f]) => [`${r}:${c}`, f])), [sheet]);

  const changed = useMemo(() => {
    const out = new Set<string>();
    if (!prevSheet || !sheet) return out;
    sheet.rows.forEach((r, i) =>
      r.forEach((v, j) => {
        if ((prevSheet.rows[i]?.[j] ?? null) !== v) out.add(`${i}:${j}`);
      }),
    );
    return out;
  }, [sheet, prevSheet]);

  // Row order on screen: the header stays first; sort and filter apply to the rest.
  const order = useMemo(() => {
    const body = rows.map((_, i) => i).slice(header ? 1 : 0);
    const q = filter.trim().toLowerCase();
    let shown = q ? body.filter((i) => rows[i].some((v) => v !== null && String(v).toLowerCase().includes(q))) : body;
    if (sort) {
      shown = [...shown].sort((x, y) => {
        const a = rows[x][sort.c] ?? null;
        const b = rows[y][sort.c] ?? null;
        if (a === b) return 0;
        if (a === null) return 1;
        if (b === null) return -1;
        return (
          (typeof a === "number" && typeof b === "number"
            ? a - b
            : String(a).localeCompare(String(b), undefined, { numeric: true })) * sort.dir
        );
      });
    }
    return header ? [0, ...shown] : shown;
  }, [rows, header, filter, sort]);

  const r0 = Math.min(sel.a.r, sel.b.r);
  const r1 = Math.max(sel.a.r, sel.b.r);
  const c0 = Math.min(sel.a.c, sel.b.c);
  const c1 = Math.max(sel.a.c, sel.b.c);
  const stats = useMemo(() => {
    let sum = 0;
    let count = 0;
    let filled = 0;
    for (let i = r0; i <= r1; i++)
      for (let j = c0; j <= c1; j++) {
        const v = rows[order[i]]?.[j] ?? null;
        if (v !== null) filled++;
        if (typeof v === "number") {
          sum += v;
          count++;
        }
      }
    return { sum, count, filled };
  }, [rows, order, r0, r1, c0, c1]);

  /** What a cell says: its CSV text as written, or the workbook value. */
  const textAt = (ri: number, j: number): string => {
    const t = viewedText?.[ri]?.[j];
    if (t !== undefined) return t;
    const v = rows[ri]?.[j] ?? null;
    return v === null ? "" : String(v);
  };
  const ref = `${colName(sel.b.c)}${(order[sel.b.r] ?? 0) + 1}`;
  const formula = formulas.get(`${order[sel.b.r]}:${sel.b.c}`);

  const commitEdit = useCallback(() => {
    if (!editing || !sheets || !source) return;
    const real = order[editing.pos.r];
    const fields = [...(source.edits.get(real) ?? source.records[real]?.fields ?? [])];
    while (fields.length <= editing.pos.c) fields.push("");
    fields[editing.pos.c] = editing.text;
    setSource({ ...source, edits: new Map(source.edits).set(real, fields) });
    const next = sheets.map((s, i) => {
      if (i !== 0) return s;
      const rs = s.rows.map((r) => [...r]);
      while (rs.length <= real) rs.push([]);
      while (rs[real].length <= editing.pos.c) rs[real].push(null);
      rs[real][editing.pos.c] = csvCell(editing.text);
      return { ...s, rows: rs };
    });
    setSheets(next);
    setDirty(true);
    setEditing(null);
    grid.current?.focus();
  }, [editing, sheets, order, source]);

  const save = useCallback(async () => {
    if (!sheets || !dirty || !source) return;
    const text = spliceCsv(source.text, source.records, source.edits, source.sep);
    try {
      const ms = await api.writeFile(spec.root, spec.path, text, source.modifiedMs);
      setSource({
        modifiedMs: ms,
        sep: source.sep,
        text,
        records: parseCsvRows(text, source.sep),
        edits: new Map(),
      });
      setDirty(false);
      addVersion(artifact.id, text, "owner");
      toast.show({ tone: "success", message: `Saved ${baseName(spec.path)}` });
    } catch (e) {
      toast.show({ tone: "danger", message: String(e) });
    }
  }, [sheets, dirty, source, spec.root, spec.path, artifact.id, toast]);

  const move = (dr: number, dc: number, extend: boolean) => {
    const b = {
      r: Math.max(0, Math.min(order.length - 1, sel.b.r + dr)),
      c: Math.max(0, Math.min(width - 1, sel.b.c + dc)),
    };
    setSel((s) => ({ a: extend ? s.a : b, b }));
  };

  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (editing) return;
    const k: Record<string, [number, number]> = {
      ArrowUp: [-1, 0],
      ArrowDown: [1, 0],
      ArrowLeft: [0, -1],
      ArrowRight: [0, 1],
      Tab: [0, e.shiftKey ? -1 : 1],
    };
    if (k[e.key]) {
      e.preventDefault();
      move(k[e.key][0], k[e.key][1], e.shiftKey && e.key !== "Tab");
    } else if ((e.key === "Enter" || e.key === "F2") && csv && viewing === null) {
      e.preventDefault();
      setEditing({ pos: sel.b, text: textAt(order[sel.b.r], sel.b.c) });
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
      e.preventDefault();
      void save();
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "c") {
      const text = Array.from({ length: r1 - r0 + 1 }, (_, i) =>
        csvLine(
          Array.from({ length: c1 - c0 + 1 }, (_, j) => textAt(order[r0 + i], c0 + j)),
          "\t",
        ),
      ).join("\r\n");
      void navigator.clipboard.writeText(text);
    }
  };

  useArtifactExport(artifact.id, {
    text: sheet
      ? () =>
          csv && source && viewing === null
            ? spliceCsv(source.text, source.records, source.edits, source.sep)
            : csv && viewedText
              ? viewedText.map((r) => csvLine(r, ",")).join("\r\n") + "\r\n"
              : toCsv(sheet.rows, ",")
      : undefined,
    fileName: csv
      ? baseName(spec.path)
      : `${baseName(spec.path).replace(/\.[^.]+$/, "")}-${sheet?.name ?? "sheet"}.csv`,
    openPath: spec.path,
  });

  if (error && !sheets) return <BodyState error={error} onRetry={() => refreshArtifact(artifact.id)} />;
  if (!sheets || !viewed) return <BodyState loading />;

  // Chart: the selected column against the first text column, one bar per shown row.
  const labelCol = header ? (rows[1]?.findIndex((v) => typeof v === "string") ?? 0) : 0;
  const bars = order
    .slice(header ? 1 : 0)
    .map((i) => ({ label: String(rows[i][Math.max(0, labelCol)] ?? i + 1), v: rows[i][sel.b.c] }))
    .filter((b): b is { label: string; v: number } => typeof b.v === "number")
    .slice(0, 60);
  const maxBar = Math.max(...bars.map((b) => Math.abs(b.v)), 1);
  const colTitle = header ? String(rows[0][sel.b.c] ?? colName(sel.b.c)) : colName(sel.b.c);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            <input
              className={`${inputClass({ size: "sm" })} w-36`}
              placeholder="Filter rows"
              aria-label="Filter rows"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            />
            <Button
              size="sm"
              variant="ghost"
              iconOnly
              icon="filter"
              aria-label={sort?.c === sel.b.c && sort.dir === 1 ? "Sort descending" : "Sort ascending"}
              title={`Sort by ${colTitle}${sort?.c === sel.b.c && sort.dir === 1 ? ", descending" : ""}`}
              onClick={() =>
                setSort((s) =>
                  s?.c === sel.b.c && s.dir === 1
                    ? { c: sel.b.c, dir: -1 }
                    : s?.c === sel.b.c
                      ? null
                      : { c: sel.b.c, dir: 1 },
                )
              }
            />
            <Button
              size="sm"
              variant={chart ? "secondary" : "ghost"}
              iconOnly
              icon="usage"
              aria-label="Chart the selected column"
              aria-pressed={chart}
              title="Chart the selected column"
              onClick={() => setChart((c) => !c)}
            />
            {csv && dirty && (
              <Button size="sm" variant="primary" icon="save" onClick={() => void save()}>
                Save
              </Button>
            )}
            <VersionPicker versions={versions} viewing={viewing} onView={setViewing} />
          </>
        }
      >
        <span className="truncate font-mono text-text-secondary" title={spec.path}>
          {spec.path}
        </span>
        <span className="shrink-0 font-mono">
          {formatBytes(size)}
          {csv ? (dirty ? " · edited" : " · double-click a cell to edit") : " · read-only"}
        </span>
      </SubHeader>
      <div className="flex h-9 shrink-0 items-center gap-3 border-b border-line bg-surface-sunk px-3 font-mono text-[12px]">
        <span className="w-14 shrink-0 rounded-sm border border-line bg-surface-card px-2 py-0.5 text-center text-text">
          {ref}
        </span>
        <span className="text-syntax-comment italic">fx</span>
        <span className="min-w-0 truncate text-text-secondary">
          {formula ? <span className="text-syntax-function">{formula}</span> : textAt(order[sel.b.r] ?? -1, sel.b.c)}
        </span>
      </div>
      {sheet?.truncated && (
        <Callout tone="warning" className="m-2 mb-0">
          This sheet is larger than 5,000 rows or 200 columns; only that part is shown. Open it in Excel for the rest.
        </Callout>
      )}
      <div
        ref={grid}
        tabIndex={0}
        role="grid"
        aria-label={sheet?.name}
        aria-rowcount={order.length}
        onKeyDown={onKey}
        className="relative min-h-0 flex-1 overflow-auto outline-none"
      >
        <table className="border-collapse font-mono text-[12px]">
          <thead className="sticky top-0 z-10 bg-surface-card">
            <tr>
              <th className="sticky left-0 z-20 w-12 min-w-12 border-r border-b border-line bg-surface-card" />
              {Array.from({ length: width }, (_, j) => (
                <th
                  key={j}
                  className={`min-w-24 border-r border-b border-line px-2 py-1 font-sans text-[11px] font-medium ${j >= c0 && j <= c1 ? "bg-accent-tint text-accent" : "text-text-muted"}`}
                >
                  {colName(j)}
                  {sort?.c === j && <span className="ml-1">{sort.dir === 1 ? "↑" : "↓"}</span>}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {order.map((ri, vi) => {
              const r = rows[ri];
              const isHead = header && ri === 0;
              return (
                <tr key={ri} className={isHead ? "sticky top-[25px] z-10 bg-surface-card" : ""}>
                  <th
                    className={`sticky left-0 z-[5] border-r border-b border-line px-2 text-right font-sans text-[11px] font-normal ${vi >= r0 && vi <= r1 ? "bg-accent-tint text-accent" : "bg-surface-card text-text-muted"}`}
                  >
                    {ri + 1}
                  </th>
                  {Array.from({ length: width }, (_, j) => {
                    const v = r[j] ?? null;
                    const inSel = vi >= r0 && vi <= r1 && j >= c0 && j <= c1;
                    const isCursor = vi === sel.b.r && j === sel.b.c;
                    const key = `${ri}:${j}`;
                    const isEditing = editing?.pos.r === vi && editing.pos.c === j;
                    return (
                      <td
                        key={j}
                        role="gridcell"
                        aria-selected={inSel}
                        title={changed.has(key) ? "Changed in this version" : formulas.get(key)}
                        onMouseDown={(e) => {
                          const p = { r: vi, c: j };
                          setSel((s) => (e.shiftKey ? { a: s.a, b: p } : { a: p, b: p }));
                        }}
                        onDoubleClick={() =>
                          csv && viewing === null && setEditing({ pos: { r: vi, c: j }, text: textAt(ri, j) })
                        }
                        className={`h-7 max-w-72 truncate border-r border-b border-line px-2 ${typeof v === "number" ? "text-right tabular-nums" : ""} ${
                          isHead ? "font-sans font-medium text-text" : "text-text-secondary"
                        } ${changed.has(key) ? "bg-success-tint" : inSel ? "bg-accent-tint" : ""} ${isCursor ? "outline-2 -outline-offset-2 outline-accent" : ""}`}
                      >
                        {isEditing ? (
                          <input
                            autoFocus
                            aria-label={`Edit ${colName(j)}${ri + 1}`}
                            className="w-full bg-transparent font-mono text-text outline-none"
                            value={editing.text}
                            onChange={(e) => setEditing({ ...editing, text: e.target.value })}
                            onBlur={commitEdit}
                            onKeyDown={(e) => {
                              if (e.key === "Enter") commitEdit();
                              else if (e.key === "Escape") {
                                setEditing(null);
                                grid.current?.focus();
                              }
                            }}
                          />
                        ) : csv ? (
                          textAt(ri, j)
                        ) : typeof v === "number" && !isHead ? (
                          fmt(v)
                        ) : v === null ? null : (
                          <CellText v={v} />
                        )}
                      </td>
                    );
                  })}
                </tr>
              );
            })}
          </tbody>
        </table>
        {order.length === (header ? 1 : 0) && <p className="px-3 py-3 text-[12px] text-text-muted">No rows match.</p>}
        {chart && (
          <figure className="sticky bottom-4 left-4 z-30 m-4 w-[min(420px,80%)] rounded-lg border border-line bg-surface-card p-3 shadow-overlay">
            <figcaption className="mb-2 flex items-center justify-between text-[12px] text-text">
              <span className="truncate">{colTitle}</span>
              <Button
                size="sm"
                variant="ghost"
                iconOnly
                icon="x"
                aria-label="Close the chart"
                onClick={() => setChart(false)}
              />
            </figcaption>
            {bars.length ? (
              <div className="flex h-32 items-end gap-1" role="img" aria-label={`Bar chart of ${colTitle}`}>
                {bars.map((b, i) => (
                  <div
                    key={i}
                    title={`${b.label}: ${fmt(b.v)}`}
                    className={`min-w-1 flex-1 rounded-t-sm ${b.v < 0 ? "bg-danger" : "bg-accent"}`}
                    style={{ height: `${Math.max(2, (Math.abs(b.v) / maxBar) * 100)}%` }}
                  />
                ))}
              </div>
            ) : (
              <p className="text-[12px] text-text-muted">Select a column with numbers to chart it.</p>
            )}
          </figure>
        )}
      </div>
      <div className="flex h-9 shrink-0 items-center gap-3 border-t border-line bg-surface-sunk pr-3">
        <div className="min-w-0 flex-1">
          <TabStrip
            aria-label="Sheets"
            tabs={viewed.map((s, i) => ({ id: String(i), label: s.name, icon: "table" }))}
            activeId={String(Math.min(sheetIx, viewed.length - 1))}
            onSelect={(id) => {
              setSheetIx(Number(id));
              setSort(null);
              setSel({ a: { r: 1, c: 0 }, b: { r: 1, c: 0 } });
            }}
          />
        </div>
        <span className="shrink-0 font-mono text-[11px] text-text-muted">
          {stats.count > 0 ? `Sum ${fmt(stats.sum)} · Avg ${fmt(stats.sum / stats.count)} · ` : ""}Count {stats.filled}
          {changed.size > 0 && (
            <span className="ml-2 text-success">
              <Icon name="check" size={11} /> {changed.size} changed
            </span>
          )}
        </span>
      </div>
    </div>
  );
}
