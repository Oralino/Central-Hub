// Viewers for tables, JSON/YAML/TOML, Markdown, documents and plain text (T-089).
import { useEffect, useMemo, useState } from "react";
import { api } from "../../artifacts/client";
import { Button, Callout, Markdown, Segmented, TableFrame, Td, Th, inputClass, useToast } from "../../ui";
import type { SheetData } from "../api";
import { files } from "../client";
import {
  columnCount,
  csvFileName,
  guessDelimiter,
  numericColumns,
  MAX_TABLE_COLUMNS,
  parseDelimited,
  toCsv,
  toNumber,
  toTsv,
} from "../tables";
import { PartialNote, PreText, ViewerBar, textBytes, useText, type ViewerProps } from "./common";

// ---------------------------------------------------------------------------------------
// Tables

const PAGE = 500;

export function TableViewer(p: ViewerProps) {
  const isSheet = /\.xlsx$/i.test(p.rel);
  return isSheet ? <SheetTable {...p} /> : <CsvTable {...p} />;
}

function CsvTable(p: ViewerProps) {
  const slice = useText(p);
  const parsed = useMemo(() => {
    if (!slice) return null;
    // One more than the cap, so a wider file can be told from one that is exactly full.
    const rows = parseDelimited(slice.text, guessDelimiter(slice.text, p.rel), MAX_TABLE_COLUMNS + 1);
    const wide = rows.some((r) => r.length > MAX_TABLE_COLUMNS);
    return { rows: wide ? rows.map((r) => r.slice(0, MAX_TABLE_COLUMNS)) : rows, wide };
  }, [slice, p.rel]);
  if (!slice || !parsed) return <ViewerBar probe={p.probe} />;
  const rows = parsed.rows;
  return (
    <>
      <ViewerBar probe={p.probe} />
      {slice.truncated && <PartialNote shown={textBytes(slice.text)} size={slice.size} />}
      {parsed.wide && (
        <Callout tone="warning">Only the first {MAX_TABLE_COLUMNS} columns are shown. This file has more.</Callout>
      )}
      <Grid rows={rows} title={p.rel} cut={slice.truncated} />
    </>
  );
}

function SheetTable(p: ViewerProps) {
  const { root, rel, rev, onFail } = p;
  const [sheet, setSheet] = useState(0);
  const [data, setData] = useState<SheetData | null>(null);
  useEffect(() => {
    let live = true;
    files
      .sheet(root, rel, sheet)
      .then((d) => live && setData(d))
      .catch((e) => live && onFail(String(e)));
    return () => {
      live = false;
    };
  }, [root, rel, rev, sheet, onFail]);
  return (
    <>
      <ViewerBar probe={p.probe}>
        {data && data.sheetNames.length > 1 && (
          <Segmented
            size="sm"
            aria-label="Sheet"
            value={String(data.sheet)}
            onChange={(v) => setSheet(Number(v))}
            options={data.sheetNames.slice(0, 5).map((n, i) => ({ value: String(i), label: n }))}
          />
        )}
      </ViewerBar>
      {data && (
        <Grid rows={data.rows} title={`${rel}-${data.sheetNames[data.sheet] ?? "sheet"}`} cut={data.truncated} />
      )}
    </>
  );
}

/** A table with a filter, sortable columns, Copy and Download CSV. The first row is the header. */
function Grid({ rows, title, cut }: { rows: string[][]; title: string; cut: boolean }) {
  const toast = useToast();
  const [filter, setFilter] = useState("");
  const [sort, setSort] = useState<{ col: number; dir: 1 | -1 } | null>(null);
  const [shown, setShown] = useState(PAGE);
  const cols = columnCount(rows);
  const header = rows[0] ?? [];
  const body = useMemo(() => rows.slice(1), [rows]);
  const numeric = useMemo(() => numericColumns(body, cols), [body, cols]);
  const view = useMemo(() => {
    const q = filter.trim().toLowerCase();
    let out = q ? body.filter((r) => r.some((c) => c.toLowerCase().includes(q))) : body;
    if (sort) {
      const { col, dir } = sort;
      const num = numeric[col];
      out = [...out].sort((a, b) => {
        const x = a[col] ?? "";
        const y = b[col] ?? "";
        if (num) return (toNumber(x) - toNumber(y) || 0) * dir;
        return x.localeCompare(y, undefined, { numeric: true, sensitivity: "base" }) * dir;
      });
    }
    return out;
  }, [body, filter, sort, numeric]);
  if (!rows.length) return <p className="px-4 py-6 text-[13px] text-text-muted">This file has no rows.</p>;
  const cycle = (col: number) =>
    setSort((s) => (s?.col !== col ? { col, dir: 1 } : s.dir === 1 ? { col, dir: -1 } : null));
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2 p-3">
      <div className="flex items-center gap-2">
        <input
          type="search"
          aria-label="Filter rows"
          placeholder="Filter rows"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          className={`${inputClass({ size: "sm" })} max-w-56`}
        />
        <span className="font-mono text-[12px] text-text-muted">
          {view.length.toLocaleString("en-US")} of {body.length.toLocaleString("en-US")} rows, {cols} columns
        </span>
      </div>
      {cut && (
        <Callout tone="warning">Only the first part of this file is shown, so the last rows may be missing.</Callout>
      )}
      <div className="min-h-0 flex-1">
        <TableFrame
          tall
          className="flex max-h-full min-h-0 flex-col"
          onCopy={async () => {
            try {
              await navigator.clipboard.writeText(toTsv([header, ...view]));
              toast.show({ tone: "success", message: "Table copied" });
            } catch {
              toast.show({ tone: "danger", message: "Couldn't copy: Windows didn't allow the clipboard write." });
            }
          }}
          onDownload={async () => {
            try {
              if (await api.download(csvFileName(title.replace(/\.[a-z]+$/i, "")), toCsv([header, ...view])))
                toast.show({ tone: "success", message: "Saved the table as CSV" });
            } catch (e) {
              toast.show({ tone: "danger", message: `Couldn't save the file: ${String(e)}` });
            }
          }}
        >
          <thead>
            <tr>
              {Array.from({ length: cols }, (_, c) => (
                <Th
                  key={c}
                  numeric={numeric[c]}
                  aria-sort={sort?.col === c ? (sort.dir === 1 ? "ascending" : "descending") : undefined}
                >
                  <Button
                    size="sm"
                    variant="ghost"
                    className="-mx-2 max-w-full"
                    onClick={() => cycle(c)}
                    aria-label={`Sort by ${header[c] || `column ${c + 1}`}`}
                  >
                    <span className="truncate">{header[c] || `Column ${c + 1}`}</span>
                    {sort?.col === c && <span aria-hidden>{sort.dir === 1 ? "↑" : "↓"}</span>}
                  </Button>
                </Th>
              ))}
            </tr>
          </thead>
          <tbody>
            {view.slice(0, shown).map((r, ri) => (
              <tr key={ri}>
                {Array.from({ length: cols }, (_, c) => (
                  <Td key={c} numeric={numeric[c]}>
                    {r[c] ?? ""}
                  </Td>
                ))}
              </tr>
            ))}
          </tbody>
        </TableFrame>
      </div>
      {view.length > shown && (
        <Button size="sm" onClick={() => setShown((n) => n + PAGE)}>
          Show {Math.min(PAGE, view.length - shown)} more rows
        </Button>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------------------
// JSON, YAML, TOML

export function DataViewer(p: ViewerProps) {
  const ext = p.rel.split(".").pop()?.toLowerCase() ?? "";
  const slice = useText(p);
  const [tomlTree, setTomlTree] = useState<unknown>(undefined);
  const [mode, setMode] = useState<"tree" | "raw">("tree");
  const [filter, setFilter] = useState("");
  const [parsed, setParsed] = useState<{ value: unknown } | { error: string } | null>(null);

  useEffect(() => {
    if (ext !== "toml") return;
    let live = true;
    files
      .tomlJson(p.root, p.rel)
      .then((v) => live && setTomlTree(v))
      .catch((e) => live && setParsed({ error: String(e) }));
    return () => {
      live = false;
    };
  }, [ext, p.root, p.rel, p.rev]);

  useEffect(() => {
    if (!slice || ext === "toml") return;
    if (slice.truncated) {
      setParsed({ error: "This file is too large to show as a tree, so only its text is shown." });
      return;
    }
    let live = true;
    (async () => {
      try {
        if (ext === "yaml" || ext === "yml") {
          const { parse } = await import("yaml");
          if (live) setParsed({ value: parse(slice.text) });
        } else {
          // jsonc: comments and trailing commas are stripped before parsing.
          const text =
            ext === "jsonc" ? slice.text.replace(/^\s*\/\/.*$/gm, "").replace(/,(\s*[}\]])/g, "$1") : slice.text;
          if (live) setParsed({ value: JSON.parse(text) });
        }
      } catch (e) {
        if (live)
          setParsed({ error: `Not valid ${ext.toUpperCase()}: ${String((e as Error).message ?? e).split("\n")[0]}` });
      }
    })();
    return () => {
      live = false;
    };
  }, [slice, ext]);

  const value = ext === "toml" ? tomlTree : parsed && "value" in parsed ? parsed.value : undefined;
  const error = parsed && "error" in parsed ? parsed.error : null;
  const raw = mode === "raw" || !!error;
  return (
    <>
      <ViewerBar probe={p.probe}>
        {!error && (
          <input
            type="search"
            aria-label="Search keys and values"
            placeholder="Search"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            className={`${inputClass({ size: "sm" })} w-40`}
          />
        )}
        {ext !== "toml" && (
          <Segmented
            size="sm"
            aria-label="View"
            value={raw ? "raw" : "tree"}
            onChange={setMode}
            options={[
              { value: "tree", label: "Tree" },
              { value: "raw", label: "Raw" },
            ]}
          />
        )}
      </ViewerBar>
      {error && (
        <Callout tone="warning" className="mx-3 mt-3">
          {error}
        </Callout>
      )}
      {raw && slice && <PreText text={slice.text} />}
      {!raw && value !== undefined && (
        <div className="min-h-0 flex-1 overflow-auto bg-surface-sunk px-3 py-3 font-mono text-[12.5px] leading-[1.7]">
          <Node name={null} value={value} depth={0} filter={filter.trim().toLowerCase()} />
        </div>
      )}
    </>
  );
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** Whether this value, or anything under it, matches the search text. */
function matches(name: string | null, value: unknown, q: string, budget = { n: 5000 }): boolean {
  if (!q) return true;
  if (name && name.toLowerCase().includes(q)) return true;
  if (value !== null && typeof value === "object") {
    for (const [k, v] of Object.entries(value)) {
      if (--budget.n < 0) return true;
      if (matches(k, v, q, budget)) return true;
    }
    return false;
  }
  return String(value).toLowerCase().includes(q);
}

function Leaf({ value }: { value: unknown }) {
  if (typeof value === "string") return <span className="wrap-anywhere text-syntax-string">"{value}"</span>;
  if (typeof value === "number") return <span className="text-syntax-number">{String(value)}</span>;
  return <span className="text-syntax-keyword">{String(value)}</span>;
}

function Node({ name, value, depth, filter }: { name: string | null; value: unknown; depth: number; filter: string }) {
  const [open, setOpen] = useState(depth < 1);
  if (!matches(name, value, filter)) return null;
  const label = name !== null && <span className="text-text-secondary">{name}: </span>;
  if (value === null || typeof value !== "object") {
    return (
      <div className="pl-4">
        {label}
        <Leaf value={value} />
      </div>
    );
  }
  const entries: [string, unknown][] = Array.isArray(value)
    ? value.map((v, i) => [String(i), v])
    : Object.entries(value);
  const forced = filter !== "";
  const isOpen = open || forced;
  const brackets = isObj(value) ? ["{", "}"] : ["[", "]"];
  return (
    <details open={isOpen} onToggle={(e) => setOpen(e.currentTarget.open)} className="group">
      <summary className="cursor-pointer list-none marker:hidden hover:text-text">
        <span aria-hidden className="inline-block w-4 text-text-muted group-open:rotate-90">
          ›
        </span>
        {label}
        <span className="text-text-muted">
          {brackets[0]}
          {!isOpen && ` ${entries.length} ${entries.length === 1 ? "item" : "items"} ${brackets[1]}`}
        </span>
      </summary>
      {isOpen && (
        <div className="ml-4 border-l border-line pl-1">
          {entries.slice(0, 500).map(([k, v]) => (
            <Node key={k} name={k} value={v} depth={depth + 1} filter={filter} />
          ))}
          {entries.length > 500 && <div className="pl-4 text-text-muted">… {entries.length - 500} more</div>}
        </div>
      )}
      {isOpen && <div className="pl-4 text-text-muted">{brackets[1]}</div>}
    </details>
  );
}

// ---------------------------------------------------------------------------------------
// Markdown, documents, text

export function MarkdownViewer(p: ViewerProps) {
  const slice = useText(p);
  const [mode, setMode] = useState<"rendered" | "raw">("rendered");
  return (
    <>
      <ViewerBar probe={p.probe}>
        <Segmented
          size="sm"
          aria-label="View"
          value={mode}
          onChange={setMode}
          options={[
            { value: "rendered", label: "Rendered" },
            { value: "raw", label: "Raw" },
          ]}
        />
      </ViewerBar>
      {slice?.truncated && <PartialNote shown={textBytes(slice.text)} size={slice.size} />}
      {slice &&
        (mode === "raw" ? (
          <PreText text={slice.text} />
        ) : (
          <div className="hub-doc-text min-h-0 flex-1 overflow-auto px-6 py-5">
            <Markdown text={slice.text} className="hub-leading font-sans text-[14px] text-text" />
          </div>
        ))}
    </>
  );
}

export function DocViewer(p: ViewerProps) {
  const { root, rel, rev, onFail } = p;
  const [doc, setDoc] = useState<Awaited<ReturnType<typeof files.docText>> | null>(null);
  useEffect(() => {
    let live = true;
    files
      .docText(root, rel)
      .then((d) => live && setDoc(d))
      .catch((e) => live && onFail(String(e)));
    return () => {
      live = false;
    };
  }, [root, rel, rev, onFail]);
  return (
    <>
      <ViewerBar probe={p.probe} />
      <Callout tone="info" className="mx-3 mt-3">
        This is the text of the document only. Layout, pictures and tables aren't shown; use Open to see the real thing.
      </Callout>
      {doc && (
        <div className="hub-doc-text min-h-0 flex-1 overflow-auto px-6 py-4">
          {doc.truncated && (
            <p className="mb-3 text-[12px] text-text-muted">Only the first part of the text is shown.</p>
          )}
          {doc.parts.length === 0 && <p className="text-[13px] text-text-muted">No text was found in this document.</p>}
          {doc.parts.map((part, i) => (
            <p
              key={i}
              className={`hub-leading my-2 font-sans text-[14px] whitespace-pre-wrap text-text ${doc.kind === "pptx" ? "rounded-lg border border-line bg-surface-card p-3" : ""}`}
            >
              {part}
            </p>
          ))}
        </div>
      )}
    </>
  );
}

export function TextViewer(p: ViewerProps) {
  const slice = useText(p);
  return (
    <>
      <ViewerBar probe={p.probe} />
      {slice?.truncated && <PartialNote shown={textBytes(slice.text)} size={slice.size} />}
      {slice && <PreText text={slice.text} />}
    </>
  );
}
