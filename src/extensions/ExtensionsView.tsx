// Extensions tab (T-005): inventory of MCP servers, plugins, skills, agents and connectors
// across the installed tools, with search, filters, details and previewed writes.
// Shown by App.tsx; all data goes through client.ts (real commands or the dev mock).
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import type { Applied, Change, Extension, Inventory, Kind, Plan, Tool } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import BackupsDialog from "./BackupsDialog";
import DetailsPanel from "./DetailsPanel";
import ExtensionRow, { type RowAction } from "./ExtensionRow";
import McpFormDialog, { type FormMode } from "./McpFormDialog";
import PreviewDialog from "./PreviewDialog";
import { KIND_LABEL, TOOL_LABEL } from "./ui";
import ExtensionCard from "./ExtensionCard";
import {
  Button,
  Callout,
  Chip,
  EmptyState,
  Icon,
  ProviderMark,
  SectionHeader,
  Segmented,
  Tabs,
  inputClass,
  useToast,
} from "../ui";

const KIND_CHIPS: { id: Kind | "all"; label: string }[] = [
  { id: "all", label: "All" },
  { id: "mcp", label: "MCP servers" },
  { id: "plugin", label: "Plugins and mods" },
  { id: "skill", label: "Skills" },
  { id: "agent", label: "Agents" },
  { id: "connector", label: "Connectors" },
];
const TOOL_CHIPS: Tool[] = ["claudeCode", "antigravity", "claudeAi"];
const COLLAPSED_KEY = "hub.extensions.collapsed";

// Collapsed section ids saved from the last visit; a missing or broken entry means all open.
function loadCollapsed(): Set<string> {
  try {
    const v = JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]");
    return new Set(Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);
  } catch {
    return new Set();
  }
}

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
  const [view, setView] = useState<"grid" | "list">("grid");
  const [plan, setPlan] = useState<Plan | null>(null);
  const [backupsOpen, setBackupsOpen] = useState(false);
  const [form, setForm] = useState<FormMode | null>(null);
  const [collapsed, setCollapsed] = useState<Set<string>>(loadCollapsed);
  const toast = useToast();
  const listRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const panelId = useId();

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

  const q = query.trim().toLowerCase();
  const all = useMemo(() => inv?.extensions ?? [], [inv]);

  // Rows after search and the From filter; type chip counts come from this set.
  const base = useMemo(() => all.filter((e) => (tool === "all" || e.tool === tool) && matches(e, q)), [all, tool, q]);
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

  // Opens or closes one type section; the effect below remembers the choice across restarts.
  function toggleSection(id: string) {
    setCollapsed((cur) => {
      const next = new Set(cur);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }
  useEffect(() => {
    try {
      localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...collapsed]));
    } catch {
      /* storage unavailable: the choice lasts until the window closes */
    }
  }, [collapsed]);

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

  // Closes the drawer and puts focus back on the card or row that opened it.
  const closeDrawer = useCallback(() => {
    const id = selectedId;
    setSelectedId(null);
    if (id)
      requestAnimationFrame(() =>
        listRef.current?.querySelector<HTMLElement>(`[data-ext="${CSS.escape(id)}"]`)?.focus(),
      );
  }, [selectedId]);

  function onAction(e: Extension, a: RowAction) {
    if (a !== "toggle") setSelectedId(e.id);
    if (a === "toggle") startChange({ op: "setEnabled", id: e.id, enabled: !e.enabled });
    else if (a === "remove")
      startChange(e.kind === "plugin" ? { op: "uninstallPlugin", id: e.id } : { op: "removeMcp", id: e.id });
    else if (a === "edit") setForm({ kind: "edit", ext: e });
    else {
      setActionError(null);
      api.revealExtension(e.id).catch((err) => setActionError(errorText(err)));
    }
  }

  function onApplied(a: Applied) {
    setPlan(null);
    toast.show({
      tone: "success",
      message: `${a.message} Backup kept.`,
      action: a.undoable
        ? { label: "Undo", onClick: () => startChange({ op: "undo", changeId: a.changeId }) }
        : undefined,
    });
    load();
  }

  function onShared(id: string, tools: Tool[]) {
    setInv((cur) =>
      cur ? { ...cur, extensions: cur.extensions.map((e) => (e.id === id ? { ...e, sharedWith: tools } : e)) } : cur,
    );
  }

  // "/" jumps to the search box; Esc closes the details drawer (unless a dialog is on top).
  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      const el = document.activeElement;
      const typing =
        el instanceof HTMLElement && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable);
      const covered =
        ev.defaultPrevented ||
        ev.ctrlKey ||
        ev.metaKey ||
        ev.altKey ||
        plan !== null ||
        form !== null ||
        backupsOpen ||
        document.querySelector('[role="dialog"], [role="menu"]') !== null;
      if (covered) return;
      if (ev.key === "/" && !typing) {
        ev.preventDefault();
        searchRef.current?.focus();
      } else if (ev.key === "Escape" && selectedId) {
        closeDrawer();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selectedId, plan, form, backupsOpen, closeDrawer]);

  // Up/Down move focus along the items in the order they are shown (grouped, like the screen);
  // Enter or a click then opens the details drawer, so arrows never pull focus into it.
  function onListKey(ev: React.KeyboardEvent) {
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp") return;
    const from = (ev.target as HTMLElement).closest<HTMLElement>("[data-ext]")?.dataset.ext;
    if (!from) return;
    ev.preventDefault();
    const order = groups.flatMap((g) => (isClosed(g) ? [] : g.items));
    const i = order.findIndex((e) => e.id === from);
    const next = order[Math.max(0, Math.min(order.length - 1, i + (ev.key === "ArrowDown" ? 1 : -1)))];
    if (next) listRef.current?.querySelector<HTMLElement>(`[data-ext="${CSS.escape(next.id)}"]`)?.focus();
  }

  const typeTabs = KIND_CHIPS.map((c) => ({ id: c.id, label: c.label, count: counts[c.id] ?? 0 }));
  // "All" is grouped under a heading per type; a single type shows one plain run of items.
  const groups =
    kind === "all"
      ? KIND_CHIPS.slice(1)
          .map((c) => ({ id: c.id, label: c.label, items: shown.filter((e) => e.kind === c.id) }))
          .filter((g) => g.items.length > 0)
      : [{ id: kind, label: "", items: shown }];
  // A section is folded only when the owner folded it and no search is running, so a search never hides its matches.
  const isClosed = (g: { id: string; label: string }) => g.label !== "" && q === "" && collapsed.has(g.id);
  const toggleSelected = (id: string) => (id === selectedId ? closeDrawer() : setSelectedId(id));

  return (
    <main data-area="chat" className="relative flex h-full min-h-0 min-w-0 flex-col overflow-hidden bg-bg">
      <header className="flex h-16 shrink-0 items-center gap-3 px-6">
        <h1 className="text-title text-text">Extensions</h1>
        <span className="text-[12px] text-text-muted" aria-live="polite">
          {inv && (filtering ? `${shown.length} of ${all.length} match` : `${all.length} extensions`)}
          {loading && inv ? " · Rescanning" : ""}
        </span>
        <span className="flex-1" />
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          icon="clock"
          aria-label="Backups"
          onClick={() => setBackupsOpen(true)}
        />
        <Button variant="ghost" size="sm" iconOnly icon="refresh" aria-label="Rescan" onClick={load} />
        <Button variant="primary" size="sm" icon="plus" onClick={() => setForm({ kind: "add" })}>
          Add
        </Button>
      </header>

      <div className="flex shrink-0 flex-wrap items-center gap-2.5 px-6 pb-3">
        <div className="relative max-w-[520px] min-w-[200px] flex-1">
          <Icon name="search" size={16} className="absolute top-2 left-2 text-text-muted" />
          <input
            ref={searchRef}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search extensions"
            aria-label="Search extensions"
            className={`${inputClass()} pl-8`}
          />
        </div>
        <span className="flex-1" />
        <div className="flex flex-wrap items-center gap-1" role="group" aria-label="From">
          {TOOL_CHIPS.map((t) => (
            <Chip key={t} pressed={tool === t} onToggle={() => setTool(tool === t ? "all" : t)}>
              <ProviderMark provider={t === "claudeAi" ? "claude" : t} size="sm" />
              {TOOL_LABEL[t]}
            </Chip>
          ))}
          {missingTools.map((t) => (
            <span key={t.tool} className="px-2 text-[12px] text-text-muted">
              {TOOL_LABEL[t.tool]} not installed
            </span>
          ))}
        </div>
        <Segmented
          size="sm"
          aria-label="View"
          value={view}
          onChange={setView}
          options={[
            { value: "grid", label: "Grid" },
            { value: "list", label: "List" },
          ]}
        />
      </div>

      <div className="shrink-0 px-6">
        <Tabs
          aria-label="Type"
          panelId={panelId}
          tabs={typeTabs}
          activeId={kind}
          onSelect={(id) => setKind(id as Kind | "all")}
        />
      </div>

      {inv && inv.warnings.length > 0 && (
        <Callout tone="warning" className="mx-6 mt-3 shrink-0">
          {inv.warnings.map((w, i) => (
            <p key={i}>{w}</p>
          ))}
        </Callout>
      )}
      {actionError && (
        <Callout tone="danger" className="mx-6 mt-3 shrink-0">
          {actionError}
        </Callout>
      )}

      <div
        ref={listRef}
        id={panelId}
        role="tabpanel"
        aria-labelledby={`${panelId}-${kind}`}
        onKeyDown={onListKey}
        className="min-h-0 flex-1 overflow-y-auto px-6 pt-4 pb-6"
      >
        {loadError ? (
          <div>
            <p role="alert" className="text-danger">
              {loadError}
            </p>
            <Button size="sm" className="mt-2" onClick={load}>
              Try again
            </Button>
          </div>
        ) : !inv ? (
          <p className="text-text-muted">Scanning your tools</p>
        ) : shown.length === 0 ? (
          <EmptyState
            icon="search"
            title={q ? `No extensions match "${query.trim()}"` : "No extensions found"}
            action={
              filtering ? (
                <Button size="sm" onClick={clearFilters}>
                  Clear filters
                </Button>
              ) : undefined
            }
          >
            Try a tool name like Antigravity, or clear the filters.
          </EmptyState>
        ) : (
          groups.map((g) => {
            const closed = isClosed(g);
            return (
              <section key={g.id} className="mb-5 last:mb-0">
                {g.label && (
                  <SectionHeader
                    title={g.label}
                    meta={String(g.items.length)}
                    className={closed ? "" : "mb-2.5"}
                    collapsed={closed}
                    onToggle={() => toggleSection(g.id)}
                    controls={`${panelId}-sec-${g.id}`}
                  />
                )}
                {closed ? null : view === "grid" ? (
                  <div
                    id={`${panelId}-sec-${g.id}`}
                    className="grid grid-cols-[repeat(auto-fill,minmax(280px,1fr))] gap-3"
                  >
                    {g.items.map((e) => (
                      <ExtensionCard
                        key={e.id}
                        ext={e}
                        q={query}
                        selected={e.id === selectedId}
                        onSelect={() => toggleSelected(e.id)}
                        onAction={(a) => onAction(e, a)}
                      />
                    ))}
                  </div>
                ) : (
                  <div
                    id={`${panelId}-sec-${g.id}`}
                    className="overflow-hidden rounded-lg border border-line bg-surface-card"
                  >
                    {g.items.map((e) => (
                      <ExtensionRow
                        key={e.id}
                        ext={e}
                        q={query}
                        selected={e.id === selectedId}
                        onSelect={() => toggleSelected(e.id)}
                        onAction={(a) => onAction(e, a)}
                      />
                    ))}
                  </div>
                )}
              </section>
            );
          })
        )}
      </div>

      {selected && (
        <>
          <DetailsPanel
            key={selected.id}
            ext={selected}
            codexInstalled={codexInstalled}
            onAction={(a) => onAction(selected, a)}
            onShared={onShared}
            onClose={closeDrawer}
          />
        </>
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
