// SQLite artifact (T-068): the database's tables with their row counts and columns, a SQL
// editor (Ctrl+Enter runs) and the result as a table with CSV export. The core opens the
// file read-only for every call and refuses statements that would write, so nothing here
// can change the owner's data.
import { useCallback, useEffect, useRef, useState } from "react";
import { EditorState, StateEffect } from "@codemirror/state";
import { EditorView, keymap, lineNumbers, placeholder } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { Badge, Button, Icon, Kbd, ListRow, useToast } from "../ui";
import { api } from "./client";
import { hubHighlight, hubTheme, languageFor } from "./codemirror";
import { toCsv } from "./csv";
import { BodyState, SubHeader, useArtifactExport } from "./parts";
import type { BodyProps } from "./ArtifactPanel";
import type { Cell, QueryResult, SqliteSchema, SqliteTable } from "./api";
import { baseName, type FileSpec } from "./store";

const quoteIdent = (name: string) => (/^[A-Za-z_][\w]*$/.test(name) ? name : `"${name.replace(/"/g, '""')}"`);

export function formatBytes(n: number) {
  return n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`;
}

export function CellText({ v }: { v: Cell }) {
  if (v === null) return <span className="text-text-muted italic">null</span>;
  if (typeof v === "boolean") return <span className="text-syntax-keyword">{String(v)}</span>;
  return <>{typeof v === "number" ? v.toLocaleString(undefined, { maximumFractionDigits: 10 }) : v}</>;
}

export default function SqliteArtifact({ artifact, active }: BodyProps) {
  const spec = artifact.spec as FileSpec;
  const toast = useToast();
  const [schema, setSchema] = useState<SqliteSchema | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [table, setTable] = useState<string | null>(null);
  const [result, setResult] = useState<QueryResult | null>(null);
  const [queryError, setQueryError] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const lastSql = useRef<string | null>(null);

  const run = useCallback(
    async (sql?: string) => {
      const text = sql ?? view.current?.state.doc.toString() ?? "";
      if (!text.trim()) return;
      lastSql.current = text;
      setRunning(true);
      try {
        setResult(await api.sqliteQuery(spec.root, spec.path, text));
        setQueryError(null);
      } catch (e) {
        setQueryError(String(e));
        setResult(null);
      } finally {
        setRunning(false);
      }
    },
    [spec.root, spec.path],
  );
  const runRef = useRef(run);
  runRef.current = run;

  const setSql = (sql: string) => {
    const v = view.current;
    if (v) v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: sql } });
  };

  const showTable = (t: SqliteTable) => {
    setTable(t.name);
    const sql = `SELECT * FROM ${quoteIdent(t.name)} LIMIT 100;`;
    setSql(sql);
    void run(sql);
  };

  // Schema, and again when the agent changes the file (the last query runs again too).
  useEffect(() => {
    let alive = true;
    api
      .sqliteSchema(spec.root, spec.path)
      .then((s) => {
        if (!alive) return;
        setSchema(s);
        setError(null);
        const first = s.tables.find((t) => t.kind === "table") ?? s.tables[0];
        if (lastSql.current) void runRef.current(lastSql.current);
        else if (first) {
          setTable(first.name);
          const sql = `SELECT * FROM ${quoteIdent(first.name)} LIMIT 100;`;
          setSql(sql);
          void runRef.current(sql);
        }
      })
      .catch((e) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
  }, [artifact.rev, spec.root, spec.path]);

  useEffect(() => {
    if (!host.current) return;
    const v = new EditorView({
      parent: host.current,
      state: EditorState.create({
        doc: "",
        extensions: [
          lineNumbers(),
          history(),
          placeholder("SELECT … (Ctrl+Enter runs it)"),
          keymap.of([
            {
              key: "Mod-Enter",
              preventDefault: true,
              run: () => {
                void runRef.current();
                return true;
              },
            },
            ...defaultKeymap,
            ...historyKeymap,
          ]),
          hubTheme,
          hubHighlight,
          EditorView.lineWrapping,
        ],
      }),
    });
    view.current = v;
    void languageFor("query.sql")
      ?.load()
      .then((ext) => v.dispatch({ effects: StateEffect.appendConfig.of(ext) }))
      .catch(() => {});
    return () => {
      v.destroy();
      view.current = null;
    };
  }, [!!schema]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (active) view.current?.requestMeasure();
  }, [active]);

  const csv = () => (result ? toCsv([result.columns, ...result.rows]) : "");
  const csvName = `${baseName(spec.path).replace(/\.[^.]+$/, "")}-${table ?? "query"}.csv`;
  useArtifactExport(artifact.id, { text: result ? csv : undefined, fileName: csvName, openPath: spec.path });

  if (error && !schema) return <BodyState error={error} onRetry={() => setError(null)} />;
  if (!schema) return <BodyState loading />;

  const current = schema.tables.find((t) => t.name === table);
  const numeric = result?.columns.map((_, i) => result.rows.some((r) => typeof r[i] === "number")) ?? [];

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            <Badge icon="shield" title="Opened read-only: queries can't change the database.">
              Read only
            </Badge>
            <Button size="sm" variant="primary" icon="play" disabled={running} onClick={() => void run()}>
              Run <Kbd>Ctrl ↵</Kbd>
            </Button>
          </>
        }
      >
        <span className="truncate font-mono text-text-secondary" title={spec.path}>
          {spec.path}
        </span>
        <span className="shrink-0 font-mono">
          SQLite {schema.sqliteVersion} · {formatBytes(schema.size)}
        </span>
      </SubHeader>
      <div className="flex min-h-0 flex-1">
        <aside className="flex w-56 shrink-0 flex-col overflow-y-auto border-r border-line bg-surface-sunk py-2">
          <h3 className="px-3 pb-1 text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">Tables</h3>
          <div className="px-1.5">
            {schema.tables.length === 0 && <p className="px-2 py-2 text-[12px] text-text-muted">No tables yet.</p>}
            {schema.tables.map((t) => (
              <ListRow
                key={t.name}
                mono
                selected={t.name === table}
                onClick={() => showTable(t)}
                lead={<Icon name={t.kind === "view" ? "eye" : "table"} size={13} />}
                trail={
                  <span className="font-mono text-[11px] text-text-muted">
                    {t.kind === "view" ? "view" : t.rows === null ? "…" : t.rows.toLocaleString()}
                  </span>
                }
              >
                {t.name}
              </ListRow>
            ))}
          </div>
          {current && (
            <>
              <h3 className="mt-4 truncate px-3 pb-1 text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">
                {current.name}
              </h3>
              <dl className="flex flex-col px-3 font-mono text-[12px]">
                {current.columns.map((c) => (
                  <div
                    key={c.name}
                    className="flex h-7 items-center justify-between gap-2"
                    title={c.references ? `References ${c.references}` : undefined}
                  >
                    <dt className="truncate text-text-secondary">{c.name}</dt>
                    <dd className="shrink-0 text-[11px] text-text-muted">
                      {c.declType || "ANY"}
                      {c.pk && <span className="ml-1 text-syntax-number">PK</span>}
                      {c.references && <span className="ml-1 text-syntax-type">FK</span>}
                    </dd>
                  </div>
                ))}
              </dl>
            </>
          )}
        </aside>
        <div className="flex min-w-0 flex-1 flex-col">
          <div ref={host} className="h-36 shrink-0 overflow-hidden border-b border-line" />
          <div className="flex h-9 shrink-0 items-center gap-3 border-b border-line px-3 text-[12px]">
            {running ? (
              <span className="text-text-muted">Running…</span>
            ) : queryError ? (
              <span className="flex min-w-0 items-center gap-1.5 text-danger">
                <Icon name="alert" size={13} />
                <span className="truncate" title={queryError}>
                  {queryError}
                </span>
              </span>
            ) : result ? (
              <span className="flex items-center gap-1.5 text-success">
                <Icon name="check" size={13} />
                {result.rows.length.toLocaleString()} row{result.rows.length === 1 ? "" : "s"}
                {result.truncated ? " shown (more were cut)" : ""} · {result.ms} ms
              </span>
            ) : null}
            <span className="flex-1" />
            {result && result.columns.length > 0 && (
              <Button
                size="sm"
                variant="ghost"
                icon="download"
                onClick={() =>
                  void api.download(csvName, csv()).then(
                    (ok) => ok && toast.show({ tone: "success", message: "Saved the CSV" }),
                    (e) => toast.show({ tone: "danger", message: String(e) }),
                  )
                }
              >
                Export .csv
              </Button>
            )}
          </div>
          <div className="min-h-0 flex-1 overflow-auto">
            {result && result.columns.length > 0 && (
              <table className="w-full border-collapse font-mono text-[12px]">
                <thead className="sticky top-0 bg-surface-card">
                  <tr>
                    {result.columns.map((c, i) => (
                      <th
                        key={i}
                        className={`border-b border-line px-3 py-2 font-sans font-medium whitespace-nowrap text-text ${numeric[i] ? "text-right" : "text-left"}`}
                      >
                        {c}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {result.rows.map((r, i) => (
                    <tr key={i} className="border-b border-line hover:bg-surface-card">
                      {r.map((v, j) => (
                        <td
                          key={j}
                          className={`max-w-80 truncate px-3 py-1.5 text-text-secondary ${numeric[j] ? "text-right tabular-nums" : ""}`}
                          title={v === null ? undefined : String(v)}
                        >
                          <CellText v={v} />
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
            {result && result.columns.length > 0 && result.rows.length === 0 && (
              <p className="px-3 py-3 text-[12px] text-text-muted">The query returned no rows.</p>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
