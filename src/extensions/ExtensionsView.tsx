// Extensions tab (T-005): inventory of MCP servers, plugins, skills, agents and connectors
// across the installed tools, with search, filters, details and previewed writes.
// Shown by App.tsx; all data goes through client.ts (real commands or the dev mock).
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Applied, Change, Extension, Inventory, Kind, Plan, Tool } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import BackupsDialog from "./BackupsDialog";
import DetailsPanel from "./DetailsPanel";
import ExtensionRow, { type RowAction } from "./ExtensionRow";
import McpFormDialog, { type FormMode } from "./McpFormDialog";
import PreviewDialog from "./PreviewDialog";
import { KIND_LABEL, TOOL_LABEL } from "./ui";
import { Icon, buttonClass } from "../ui";

const KIND_CHIPS: { id: Kind | "all"; label: string }[] = [
  { id: "all", label: "All" },
  { id: "mcp", label: "MCP servers" },
  { id: "plugin", label: "Plugins and mods" },
  { id: "skill", label: "Skills" },
  { id: "agent", label: "Agents" },
  { id: "connector", label: "Connectors" },
];
const TOOL_CHIPS: Tool[] = ["claudeCode", "antigravity", "claudeAi"];
const TOAST_MS = 12000;

// True when every word-less query string occurs in any searchable field of the row.
function matches(e: Extension, q: string): boolean {
  if (!q) return true;
  const fields = [e.name, e.description ?? "", KIND_LABEL[e.kind], TOOL_LABEL[e.tool], e.parent ?? "", ...e.provides];
  return fields.some((f) => f.toLowerCase().includes(q));
}

export default function ExtensionsView() {
  const [inv, setInv] = useState<Inventory | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState<Kind | "all">("all");
  const [tool, setTool] = useState<Tool | "all">("all");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [backupsOpen, setBackupsOpen] = useState(false);
  const [form, setForm] = useState<FormMode | null>(null);
  const [toast, setToast] = useState<{ text: string; changeId: string | null } | null>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      setInv(await api.listExtensions());
    } catch (e) {
      setLoadError(errorText(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(null), TOAST_MS);
    return () => clearTimeout(t);
  }, [toast]);

  const q = query.trim().toLowerCase();
  const all = inv?.extensions ?? [];

  // Rows after search and the From filter; type chip counts come from this set.
  const base = useMemo(
    () => all.filter((e) => (tool === "all" || e.tool === tool) && matches(e, q)),
    [all, tool, q],
  );
  const shown = useMemo(() => base.filter((e) => kind === "all" || e.kind === kind), [base, kind]);
  const counts = useMemo(() => {
    const c: Record<string, number> = { all: base.length };
    for (const e of base) c[e.kind] = (c[e.kind] ?? 0) + 1;
    return c;
  }, [base]);

  const selected = all.find((e) => e.id === selectedId) ?? null;
  const filtering = q !== "" || kind !== "all" || tool !== "all";
  const missingTools = (inv?.tools ?? []).filter((t) => !t.installed);
  const codexInstalled = inv?.tools.find((t) => t.tool === "codex")?.installed ?? false;

  function clearFilters() {
    setQuery("");
    setKind("all");
    setTool("all");
  }

  // Asks the core for a preview of `change`; the dialog is the only way it gets applied.
  async function startChange(change: Change) {
    setActionError(null);
    try {
      setPlan(await api.planChange(change));
    } catch (e) {
      setActionError(errorText(e));
    }
  }

  function onAction(e: Extension, a: RowAction) {
    setSelectedId(e.id);
    if (a === "toggle") startChange({ op: "setEnabled", id: e.id, enabled: !e.enabled });
    else if (a === "remove") startChange(e.kind === "plugin" ? { op: "uninstallPlugin", id: e.id } : { op: "removeMcp", id: e.id });
    else if (a === "edit") setForm({ kind: "edit", ext: e });
    else {
      setActionError(null);
      api.revealExtension(e.id).catch((err) => setActionError(errorText(err)));
    }
  }

  function onApplied(a: Applied) {
    setPlan(null);
    setToast({ text: `${a.message} Backup kept.`, changeId: a.undoable ? a.changeId : null });
    load();
  }

  function onShared(id: string, tools: Tool[]) {
    setInv((cur) =>
      cur ? { ...cur, extensions: cur.extensions.map((e) => (e.id === id ? { ...e, sharedWith: tools } : e)) } : cur,
    );
  }

  function onListKey(ev: React.KeyboardEvent) {
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp") return;
    if (!(ev.target as HTMLElement).hasAttribute("data-row")) return;
    ev.preventDefault();
    const i = shown.findIndex((e) => e.id === selectedId);
    const next = Math.max(0, Math.min(shown.length - 1, i < 0 ? 0 : i + (ev.key === "ArrowDown" ? 1 : -1)));
    if (!shown[next]) return;
    setSelectedId(shown[next].id);
    listRef.current?.querySelectorAll<HTMLElement>("[data-row]")[next]?.focus();
  }

  const chip = (on: boolean) =>
    `rounded-md px-2 py-0.5 text-[12px] ${on ? "bg-surface-raised text-text" : "text-text-secondary hover:bg-surface-raised"}`;

  return (
    <main className="relative flex h-full min-h-0 min-w-0 flex-col overflow-hidden bg-bg">
      <header className="flex h-14 shrink-0 items-center gap-2 border-b border-line px-6">
        <h1 className="flex-1 text-[15px] font-semibold tracking-[-.01em] text-text">Extensions</h1>
        <button
          className="rounded-lg p-1.5 text-text-secondary hover:bg-surface-raised"
          aria-label="Backups"
          onClick={() => setBackupsOpen(true)}
        >
          <Icon name="clock" size={16} />
        </button>
        <button className="rounded-lg p-1.5 text-text-secondary hover:bg-surface-raised" aria-label="Rescan" onClick={load}>
          <Icon name="refresh" size={16} />
        </button>
        <button className={`${buttonClass({ size: "sm" })} flex items-center gap-1`} onClick={() => setForm({ kind: "add" })}>
          <Icon name="plus" size={16} />
          Add
        </button>
      </header>

      <div className="flex min-h-0 flex-1">
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          <div className="shrink-0 space-y-2 px-3 pt-3 pb-2">
            <div className="relative">
              <Icon name="search" size={16} className="absolute top-2 left-2 text-text-muted" />
              <input
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search by name, tool or what it does"
                aria-label="Search extensions"
                className="h-8 w-full rounded-lg border border-line-strong bg-bg pr-2 pl-8 text-text placeholder:text-text-muted"
              />
            </div>
            <div className="flex flex-wrap gap-1" role="group" aria-label="Type">
              {KIND_CHIPS.map((c) => (
                <button key={c.id} aria-pressed={kind === c.id} className={chip(kind === c.id)} onClick={() => setKind(c.id)}>
                  {c.label} <span className="text-text-muted">{counts[c.id] ?? 0}</span>
                </button>
              ))}
            </div>
            <div className="flex flex-wrap items-center gap-1" role="group" aria-label="From">
              <button aria-pressed={tool === "all"} className={chip(tool === "all")} onClick={() => setTool("all")}>
                All tools
              </button>
              {TOOL_CHIPS.map((t) => (
                <button key={t} aria-pressed={tool === t} className={chip(tool === t)} onClick={() => setTool(t)}>
                  {TOOL_LABEL[t]}
                </button>
              ))}
              {missingTools.map((t) => (
                <span key={t.tool} className="px-2 text-[12px] text-text-muted">
                  {TOOL_LABEL[t.tool]} not installed
                </span>
              ))}
            </div>
            <div className="text-[11px] text-text-muted" aria-live="polite">
              {inv && (filtering ? `${shown.length} of ${all.length} match` : `${all.length} extensions`)}
              {loading && inv ? " · Rescanning" : ""}
            </div>
          </div>

          {inv && inv.warnings.length > 0 && (
            <div className="mx-3 mb-2 shrink-0 rounded-lg bg-warning-tint p-2 text-[12px] text-warning">
              {inv.warnings.map((w, i) => (
                <p key={i}>{w}</p>
              ))}
            </div>
          )}
          {actionError && (
            <p role="alert" className="mx-3 mb-2 shrink-0 text-danger">
              {actionError}
            </p>
          )}

          <div ref={listRef} onKeyDown={onListKey} className="min-h-0 flex-1 overflow-y-auto border-t border-line">
            {loadError ? (
              <div className="p-4">
                <p role="alert" className="text-danger">
                  {loadError}
                </p>
                <button className={`${buttonClass({ size: "sm" })} mt-2`} onClick={load}>
                  Try again
                </button>
              </div>
            ) : !inv ? (
              <p className="p-4 text-text-muted">Scanning your tools</p>
            ) : shown.length === 0 ? (
              <div className="flex flex-col items-center gap-1 p-8 text-center">
                <p>{q ? `No extensions match "${query.trim()}"` : "No extensions found"}</p>
                <p className="text-text-muted">Try a tool name like Antigravity, or clear the filters.</p>
                {filtering && (
                  <button className={`${buttonClass({ size: "sm" })} mt-2`} onClick={clearFilters}>
                    Clear filters
                  </button>
                )}
              </div>
            ) : (
              shown.map((e) => (
                <ExtensionRow
                  key={e.id}
                  ext={e}
                  q={query}
                  selected={e.id === selectedId}
                  onSelect={() => setSelectedId(e.id)}
                  onAction={(a) => onAction(e, a)}
                />
              ))
            )}
          </div>
        </div>

        <DetailsPanel
          ext={selected}
          codexInstalled={codexInstalled}
          onAction={(a) => selected && onAction(selected, a)}
          onShared={onShared}
        />
      </div>

      {toast && (
        <div
          role="status"
          aria-live="polite"
          className="absolute bottom-4 left-1/2 z-10 flex -translate-x-1/2 items-center gap-2 rounded-lg border border-line-strong bg-surface-overlay px-3 py-2 shadow-overlay"
        >
          <span className="size-[7px] rounded-full bg-success" />
          <span>{toast.text}</span>
          {toast.changeId && (
            <button
              className="rounded-md px-2 py-0.5 text-accent hover:bg-surface-raised"
              onClick={() => {
                const id = toast.changeId!;
                setToast(null);
                startChange({ op: "undo", changeId: id });
              }}
            >
              Undo
            </button>
          )}
        </div>
      )}

      {plan && <PreviewDialog plan={plan} onCancel={() => setPlan(null)} onApplied={onApplied} />}
      {backupsOpen && (
        <BackupsDialog
          onClose={() => setBackupsOpen(false)}
          onPlan={(p) => {
            setBackupsOpen(false);
            setPlan(p);
          }}
        />
      )}
      {form && (
        <McpFormDialog
          mode={form}
          tools={inv?.tools ?? []}
          onClose={() => setForm(null)}
          onPlan={(p) => {
            setForm(null);
            setPlan(p);
          }}
        />
      )}
    </main>
  );
}
