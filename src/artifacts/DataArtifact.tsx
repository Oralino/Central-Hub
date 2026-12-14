// JSON and YAML artifact (T-068): a collapsible tree with a path bar, a filter, a table view
// for arrays of objects, and a side column with validation and the selected value. Values
// the last change touched are tinted. YAML's parser loads only when a YAML file opens.
import { useEffect, useMemo, useRef, useState } from "react";
import { Button, Icon, ListRow, Segmented, inputClass, useToast } from "../ui";
import { api } from "./client";
import { BodyState, SubHeader, VersionPicker, useArtifactExport } from "./parts";
import type { BodyProps } from "./ArtifactPanel";
import { addVersion, baseName, openArtifact, refreshArtifact, takePendingSource, type FileSpec } from "./store";

type Json = null | boolean | number | string | Json[] | { [k: string]: Json };
type Path = (string | number)[];
type View = "tree" | "raw" | "table";

interface Parsed {
  value: Json;
  error: string | null;
}

const isYaml = (p: string) => /\.ya?ml$/i.test(p);

async function parse(text: string, yaml: boolean): Promise<Parsed> {
  if (!yaml) {
    try {
      return { value: JSON.parse(text) as Json, error: null };
    } catch (e) {
      return { value: null, error: jsonError(text, e) };
    }
  }
  const { parseDocument } = await import("yaml");
  const doc = parseDocument(text, { prettyErrors: true });
  if (doc.errors.length) {
    const e = doc.errors[0];
    const at = e.linePos?.[0];
    return { value: null, error: at ? `Line ${at.line}, column ${at.col}: ${firstLine(e.message)}` : e.message };
  }
  return { value: (doc.toJS({ maxAliasCount: 1000 }) ?? null) as Json, error: null };
}

const firstLine = (s: string) => s.split("\n")[0];

/** "Unexpected token } in JSON at position 120" → "Line 7, column 3: Unexpected token }". */
function jsonError(text: string, e: unknown): string {
  const msg = e instanceof Error ? e.message : String(e);
  const pos = /position (\d+)/.exec(msg)?.[1];
  if (pos === undefined) return msg;
  const before = text.slice(0, Number(pos)).split("\n");
  const clean = msg.replace(/\s*(in JSON )?at position \d+.*$/, "");
  return `Line ${before.length}, column ${before[before.length - 1].length + 1}: ${clean}`;
}

const typeOf = (v: Json) => (v === null ? "null" : Array.isArray(v) ? "array" : typeof v);
const isContainer = (v: Json): v is Json[] | { [k: string]: Json } => typeof v === "object" && v !== null;

/** `$.paths["/oauth/token"].post` */
function pathLabel(path: Path): string {
  return (
    "$" +
    path
      .map((k) =>
        typeof k === "number" ? `[${k}]` : /^[A-Za-z_$][\w$]*$/.test(k) ? `.${k}` : `[${JSON.stringify(k)}]`,
      )
      .join("")
  );
}

const keyOf = (path: Path) => JSON.stringify(path);

function at(root: Json, path: Path): Json | undefined {
  let v: Json | undefined = root;
  for (const k of path) {
    if (!isContainer(v)) return undefined;
    v = (v as Record<string | number, Json>)[k];
  }
  return v;
}

/** Every primitive's path → its JSON, to tell which values a version changed. */
function flatten(v: Json, path: Path = [], out = new Map<string, string>()): Map<string, string> {
  if (isContainer(v)) {
    out.set(keyOf(path), Array.isArray(v) ? `[${v.length}]` : `{${Object.keys(v).join(",")}}`);
    for (const [k, c] of entries(v)) flatten(c, [...path, k], out);
  } else out.set(keyOf(path), JSON.stringify(v));
  return out;
}

const entries = (v: Json[] | { [k: string]: Json }): [string | number, Json][] =>
  Array.isArray(v) ? v.map((c, i) => [i, c]) : Object.entries(v);

interface Warning {
  path: Path;
  text: string;
}

/** Light OpenAPI checks: responses without a description, operations without responses. */
function openApiWarnings(doc: Json): Warning[] {
  if (!isContainer(doc) || Array.isArray(doc) || !("openapi" in doc || "swagger" in doc)) return [];
  const out: Warning[] = [];
  const paths = doc.paths;
  if (!isContainer(paths) || Array.isArray(paths)) return out;
  for (const [p, item] of Object.entries(paths)) {
    if (!isContainer(item) || Array.isArray(item)) continue;
    for (const [method, op] of Object.entries(item)) {
      if (!["get", "put", "post", "delete", "patch", "options", "head", "trace"].includes(method)) continue;
      if (!isContainer(op) || Array.isArray(op)) continue;
      const responses = op.responses;
      if (!isContainer(responses) || Array.isArray(responses)) {
        out.push({ path: ["paths", p, method], text: "no responses" });
        continue;
      }
      for (const [code, r] of Object.entries(responses)) {
        if (isContainer(r) && !Array.isArray(r) && !("$ref" in r) && typeof r.description !== "string")
          out.push({ path: ["paths", p, method, "responses", code], text: "missing description" });
      }
    }
  }
  return out;
}

function sizeOf(v: Json) {
  const n = new Blob([JSON.stringify(v) ?? ""]).size;
  return n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`;
}

/** Collapsed preview: `{ title, version }` or `3 items`. */
function hint(v: Json[] | { [k: string]: Json }) {
  if (Array.isArray(v)) return `${v.length} item${v.length === 1 ? "" : "s"}`;
  const keys = Object.keys(v);
  if (!keys.length) return "empty";
  return `{ ${keys.slice(0, 3).join(", ")}${keys.length > 3 ? `, … ${keys.length - 3} more` : ""} }`;
}

function Value({ v }: { v: Json }) {
  if (v === null) return <span className="text-syntax-keyword">null</span>;
  if (typeof v === "boolean") return <span className="text-syntax-keyword">{String(v)}</span>;
  if (typeof v === "number") return <span className="text-syntax-number">{v}</span>;
  if (typeof v === "string") return <span className="text-syntax-string">{JSON.stringify(v)}</span>;
  return null;
}

/** Paths to open so every match is visible, plus the matches themselves. */
function matches(root: Json, q: string): { open: Set<string>; hits: Set<string> } {
  const open = new Set<string>();
  const hits = new Set<string>();
  const walk = (v: Json, path: Path): boolean => {
    const k = path[path.length - 1];
    let hit = k !== undefined && String(k).toLowerCase().includes(q);
    if (!isContainer(v)) hit ||= String(v).toLowerCase().includes(q);
    let below = false;
    if (isContainer(v)) for (const [ck, c] of entries(v)) below = walk(c, [...path, ck]) || below;
    if (hit) hits.add(keyOf(path));
    if (below) open.add(keyOf(path));
    return hit || below;
  };
  walk(root, []);
  return { open, hits };
}

const MAX_ROWS = 4000;

export default function DataArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as FileSpec;
  const toast = useToast();
  const yaml = isYaml(spec.path);
  const [text, setText] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [parsed, setParsed] = useState<Parsed | null>(null);
  const [previous, setPrevious] = useState<Json | undefined>(undefined);
  const [view, setView] = useState<View>("tree");
  const [filter, setFilter] = useState("");
  const [open, setOpen] = useState<Set<string>>(() => new Set([keyOf([])]));
  const [selected, setSelected] = useState<Path>([]);
  const [viewing, setViewing] = useState<number | null>(null);
  const opened = useRef(false);

  const firstRev = useRef(true);
  useEffect(() => {
    let alive = true;
    const source = firstRev.current ? "opened" : takePendingSource(artifact.id);
    firstRev.current = false;
    api
      .readFile(spec.root, spec.path)
      .then((f) => {
        if (!alive) return;
        if (f.binary || f.tooLarge || f.text === null) {
          setLoadError(f.tooLarge ? "This file is too large to show here." : "This file isn't text.");
          return;
        }
        setLoadError(null);
        setText(f.text);
        addVersion(artifact.id, f.text, source);
      })
      .catch((e) => alive && setLoadError(String(e)));
    return () => {
      alive = false;
    };
  }, [artifact.rev, artifact.id, spec.root, spec.path]);

  const versions = artifact.versions;
  const shown = viewing !== null ? (versions.find((v) => v.n === viewing)?.text ?? null) : text;
  const shownN = viewing ?? versions[versions.length - 1]?.n ?? 0;
  const previousText = versions.find((v) => v.n === shownN - 1)?.text;

  useEffect(() => {
    if (shown === null) return;
    let alive = true;
    void parse(shown, yaml).then((p) => alive && setParsed(p));
    return () => {
      alive = false;
    };
  }, [shown, yaml]);

  useEffect(() => {
    if (previousText === undefined) return setPrevious(undefined);
    let alive = true;
    void parse(previousText, yaml).then((p) => alive && setPrevious(p.error ? undefined : p.value));
    return () => {
      alive = false;
    };
  }, [previousText, yaml]);

  // Open the first two levels once, so the shape of the file shows at a glance.
  useEffect(() => {
    if (!parsed || parsed.error || opened.current) return;
    opened.current = true;
    const next = new Set([keyOf([])]);
    if (isContainer(parsed.value)) for (const [k] of entries(parsed.value).slice(0, 50)) next.add(keyOf([k]));
    setOpen(next);
  }, [parsed]);

  const doc = parsed && !parsed.error ? parsed.value : undefined;
  const changed = useMemo(() => {
    if (doc === undefined || previous === undefined) return new Set<string>();
    const a = flatten(previous);
    const out = new Set<string>();
    for (const [k, v] of flatten(doc))
      if (a.get(k) !== v && !isContainer(at(doc, JSON.parse(k) as Path) ?? null)) out.add(k);
    return out;
  }, [doc, previous]);
  const warnings = useMemo(() => (doc === undefined ? [] : openApiWarnings(doc)), [doc]);
  const warnAt = useMemo(() => new Map(warnings.map((w) => [keyOf(w.path), w.text])), [warnings]);
  const q = filter.trim().toLowerCase();
  const found = useMemo(() => (doc !== undefined && q ? matches(doc, q) : null), [doc, q]);

  useArtifactExport(artifact.id, {
    text: () => text ?? "",
    fileName: baseName(spec.path),
    openPath: spec.path,
  });

  if (loadError && text === null) return <BodyState error={loadError} onRetry={() => refreshArtifact(artifact.id)} />;
  if (text === null || !parsed) return <BodyState loading />;

  const sel = doc === undefined ? undefined : at(doc, selected);
  const toggle = (k: string) =>
    setOpen((o) => {
      const n = new Set(o);
      if (n.has(k)) n.delete(k);
      else n.add(k);
      return n;
    });

  // Tree rows, only for open containers (and, while filtering, only what leads to a match).
  const rows: React.ReactNode[] = [];
  let cut = false;
  const render = (v: Json, path: Path, depth: number) => {
    if (rows.length >= MAX_ROWS) {
      cut = true;
      return;
    }
    const k = keyOf(path);
    if (found && path.length && !found.open.has(k) && !found.hits.has(k)) return;
    const name = path[path.length - 1];
    const container = isContainer(v);
    const isOpen = container && (found ? found.open.has(k) || open.has(k) : open.has(k));
    const warn = warnAt.get(k);
    rows.push(
      <div
        key={k}
        className={
          changed.has(k) ? "rounded-sm bg-success-tint" : found?.hits.has(k) ? "rounded-sm bg-warning-tint" : ""
        }
      >
        <ListRow
          mono
          indent={depth}
          selected={keyOf(selected) === k}
          aria-expanded={container ? isOpen : undefined}
          onClick={() => {
            setSelected(path);
            if (container && path.length) toggle(k);
          }}
          lead={
            <span className="w-[11px]">
              {container && path.length > 0 && <Icon name={isOpen ? "chev-d" : "chev-r"} size={11} />}
            </span>
          }
          trail={
            warn ? (
              <span className="flex items-center gap-1 rounded-sm bg-warning-tint px-1.5 font-sans text-[11px] text-warning">
                <Icon name="alert" size={11} /> {warn}
              </span>
            ) : undefined
          }
        >
          {name !== undefined && (
            <>
              <span className={typeof name === "number" ? "text-text-muted" : "text-text"}>{name}</span>
              <span className="text-text-muted"> : </span>
            </>
          )}
          {container ? (
            <span className="text-text-muted">
              {Array.isArray(v) ? "[" : "{"}
              {!isOpen && (
                <>
                  …{Array.isArray(v) ? "]" : "}"} <span className="text-text-tertiary">{hint(v)}</span>
                </>
              )}
            </span>
          ) : (
            <Value v={v} />
          )}
        </ListRow>
      </div>,
    );
    if (container && isOpen) for (const [ck, c] of entries(v)) render(c, [...path, ck], depth + 1);
  };
  if (doc !== undefined) render(doc, [], 0);

  const lines = text.split("\n").length;
  const copy = (s: string, what: string) =>
    navigator.clipboard.writeText(s).then(
      () => toast.show({ tone: "success", message: `${what} copied` }),
      () => toast.show({ tone: "danger", message: "Couldn't copy: Windows didn't allow the clipboard write." }),
    );

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            <Segmented
              size="sm"
              aria-label="View"
              value={view}
              onChange={setView}
              options={[
                { value: "tree", label: "Tree" },
                { value: "raw", label: "Raw" },
                { value: "table", label: "Table" },
              ]}
            />
            <input
              className={`${inputClass({ size: "sm" })} w-36`}
              placeholder="Filter keys or values"
              aria-label="Filter keys or values"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            />
            <VersionPicker versions={versions} viewing={viewing} onView={setViewing} />
          </>
        }
      >
        <span className="truncate font-mono text-text-secondary" title={pathLabel(selected)}>
          {pathLabel(selected)}
        </span>
      </SubHeader>
      <div className="flex min-h-0 flex-1">
        <div className="min-w-0 flex-1 overflow-auto">
          {parsed.error ? (
            <BodyState error={`This ${yaml ? "YAML" : "JSON"} doesn't parse. ${parsed.error}`} />
          ) : view === "tree" ? (
            <div role="tree" aria-label={baseName(spec.path)} className="px-1.5 py-2">
              {rows.length ? rows : <p className="px-2 py-3 text-[12px] text-text-muted">Nothing matches.</p>}
              {cut && (
                <p className="px-2 py-2 text-[12px] text-text-muted">
                  Only the first {MAX_ROWS.toLocaleString()} rows are shown. Close some branches or filter.
                </p>
              )}
            </div>
          ) : view === "raw" ? (
            <pre className="min-h-full bg-surface-sunk px-4 py-3 font-mono text-[12px] leading-[1.65] whitespace-pre-wrap text-text-secondary">
              {shown}
            </pre>
          ) : (
            <TableView value={sel ?? null} label={pathLabel(selected)} />
          )}
        </div>
        <aside className="flex w-64 shrink-0 flex-col gap-5 overflow-y-auto border-l border-line bg-surface-sunk p-4 text-[12px]">
          <section className="flex flex-col gap-1.5">
            <h3 className="text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">Validation</h3>
            <p className="flex items-center gap-2 text-text">
              <span
                className={`size-2 rounded-full ${parsed.error ? "bg-danger" : warnings.length ? "bg-warning" : "bg-success"}`}
              />
              {parsed.error
                ? `Invalid ${yaml ? "YAML" : "JSON"}`
                : `Valid ${yaml ? "YAML" : "JSON"}${warnings.length ? ` · ${warnings.length} schema warning${warnings.length === 1 ? "" : "s"}` : ""}`}
            </p>
            {doc !== undefined && warnings.length > 0 && (
              <p className="text-text-muted">Checked against the OpenAPI rules for responses.</p>
            )}
            {warnings.slice(0, 5).map((w) => (
              <Button
                key={keyOf(w.path)}
                size="sm"
                variant="ghost"
                icon="alert"
                title={w.text}
                onClick={() => {
                  setFilter("");
                  setSelected(w.path);
                  setOpen((o) => {
                    const n = new Set(o);
                    for (let i = 0; i < w.path.length; i++) n.add(keyOf(w.path.slice(0, i)));
                    return n;
                  });
                }}
              >
                <span className="truncate font-mono text-[11px]">{pathLabel(w.path)}</span>
              </Button>
            ))}
          </section>
          {doc !== undefined && sel !== undefined && (
            <section className="flex flex-col gap-2">
              <h3 className="text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">Selected</h3>
              <dl className="grid grid-cols-[64px_1fr] gap-x-3 gap-y-1.5">
                <dt className="text-text-muted">Type</dt>
                <dd className="text-text">{typeOf(sel)}</dd>
                {isContainer(sel) && (
                  <>
                    <dt className="text-text-muted">{Array.isArray(sel) ? "Items" : "Keys"}</dt>
                    <dd
                      className="truncate text-text"
                      title={Array.isArray(sel) ? undefined : Object.keys(sel).join(", ")}
                    >
                      {Array.isArray(sel) ? sel.length : Object.keys(sel).join(", ") || "none"}
                    </dd>
                  </>
                )}
                <dt className="text-text-muted">Size</dt>
                <dd className="text-text">{sizeOf(sel)}</dd>
              </dl>
              <div className="flex flex-wrap gap-2">
                <Button size="sm" icon="copy" onClick={() => void copy(pathLabel(selected), "Path")}>
                  Copy path
                </Button>
                <Button size="sm" icon="copy" onClick={() => void copy(JSON.stringify(sel, null, 2), "Value")}>
                  Copy value
                </Button>
              </div>
            </section>
          )}
          <p className="mt-auto font-mono text-[11px] text-text-muted">
            {baseName(spec.path)} · {lines.toLocaleString()} lines
            {changed.size > 0 && ` · ${changed.size} changed`}
          </p>
          <Button
            size="sm"
            variant="ghost"
            icon="code"
            onClick={() => openArtifact({ kind: "code", root: spec.root, path: spec.path })}
          >
            Edit as text
          </Button>
        </aside>
      </div>
    </div>
  );
}

/** An array of objects as a table; anything else explains what fits. */
function TableView({ value, label }: { value: Json; label: string }) {
  if (!Array.isArray(value) || !value.length || !value.every((r) => isContainer(r) && !Array.isArray(r)))
    return (
      <div className="flex h-full items-center justify-center px-6 text-center text-[12px] text-text-muted">
        Pick a list of objects in the tree to see it as a table. {label} isn't one.
      </div>
    );
  const rows = value as { [k: string]: Json }[];
  const cols = [...new Set(rows.flatMap((r) => Object.keys(r)))].slice(0, 40);
  return (
    <table className="w-full border-collapse font-mono text-[12px]">
      <thead className="sticky top-0 bg-surface-card">
        <tr>
          <th className="border-b border-line px-3 py-2 text-left font-medium text-text-muted">#</th>
          {cols.map((c) => (
            <th key={c} className="border-b border-line px-3 py-2 text-left font-medium text-text">
              {c}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {rows.slice(0, 1000).map((r, i) => (
          <tr key={i} className="border-b border-line">
            <td className="px-3 py-1.5 text-text-muted">{i}</td>
            {cols.map((c) => (
              <td key={c} className="max-w-60 truncate px-3 py-1.5 text-text-secondary">
                {r[c] === undefined ? (
                  ""
                ) : isContainer(r[c]) ? (
                  <span className="text-text-muted">{hint(r[c] as Json[])}</span>
                ) : (
                  <Value v={r[c]} />
                )}
              </td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}
