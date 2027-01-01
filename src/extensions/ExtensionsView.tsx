// Extensions tab (T-005, redesigned in T-159, Discover and Add your own in T-212): switches between
// Installed (inventory of MCP servers, plugins, skills, agents and connectors) and Discover
// (catalogue + community search). Shown by App.tsx and phone DeskScreen.
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { formatAge } from "../lib/time";
import { useNow } from "../lib/useNow";
import type {
  AddedServer,
  Applied,
  CatalogueEntry,
  Change,
  Extension,
  ExtensionUpdate,
  Inventory,
  Kind,
  Plan,
  Tool,
} from "./api";
import { errorText } from "./api";
import { api } from "./client";
import AddOwnDialog from "./AddOwnDialog";
import BackupsDialog from "./BackupsDialog";
import DiscoverView from "./DiscoverView";
import { addedToastText, updatedLabel } from "./discover";
import ExtensionRow, { type RowAction } from "./ExtensionRow";
import { byName, KINDS, matches, pluginContents, SECTION_ROWS, TOOL_LABEL } from "./list";
import McpFormDialog, { type FormMode } from "./McpFormDialog";
import PreviewDialog from "./PreviewDialog";
import ReviewDialog from "./ReviewDialog";
import SignInNotes from "./SignInNotes";
import { toolProvider } from "./ui";
import Verdict from "./Verdict";
import { Button, Callout, Chip, EmptyState, Icon, SectionHeader, Segmented, inputClass, useToast } from "../ui";

type ExtensionsTab = "installed" | "discover";
const TOOLS: Tool[] = ["claudeCode", "antigravity", "codex", "claudeAi"];
const COLLAPSED_KEY = "hub.extensions.collapsed";
const NOTHING: Extension[] = [];
/** Keeps the chosen Installed / Discover view while the app runs (T-212). */
let rememberedTab: ExtensionsTab = "installed";

// Collapsed section ids saved from the last visit; a missing or broken entry means all open.
function loadCollapsed(): Set<string> {
  try {
    const v = JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]");
    return new Set(Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);
  } catch {
    return new Set();
  }
}

/** A copy of the set with `id` added, or removed if it was there. */
function flipped<T>(set: ReadonlySet<T>, id: T): Set<T> {
  const next = new Set(set);
  if (!next.delete(id)) next.add(id);
  return next;
}

export default function ExtensionsView() {
  const [view, setView] = useState<ExtensionsTab>(rememberedTab);
  const [inv, setInv] = useState<Inventory | null>(null);
  const [updates, setUpdates] = useState<ReadonlyMap<string, ExtensionUpdate>>(new Map());
  const [updatingId, setUpdatingId] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [scannedAt, setScannedAt] = useState<number | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState<Kind | "all">("all");
  const [toolChoice, setToolChoice] = useState<Tool | "all">("all");
  const [offOnly, setOffOnly] = useState(false);
  const [openId, setOpenId] = useState<string | null>(null);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [backupsOpen, setBackupsOpen] = useState(false);
  const [form, setForm] = useState<FormMode | null>(null);
  const [addOwnOpen, setAddOwnOpen] = useState(false);
  const [reviewTarget, setReviewTarget] = useState<{
    entry: CatalogueEntry;
    initialValues?: Record<string, string>;
  } | null>(null);
  /** Added here but not signed in to yet. */
  const [toSignIn, setToSignIn] = useState<AddedServer[]>([]);
  const [fetchedAt, setFetchedAt] = useState<number | null>(null);
  const [refreshingCatalogue, setRefreshingCatalogue] = useState(false);
  const [discoverNonce, setDiscoverNonce] = useState(0);
  const [collapsed, setCollapsed] = useState<Set<string>>(loadCollapsed);
  // Sections showing all their rows, and sections also showing what came with plugins.
  const [full, setFull] = useState<ReadonlySet<Kind>>(new Set());
  const [withPlugins, setWithPlugins] = useState<ReadonlySet<Kind>>(new Set());
  const now = useNow(30_000);
  const toast = useToast();
  const listRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const listId = useId();

  function switchView(next: ExtensionsTab) {
    rememberedTab = next;
    setView(next);
  }

  const load = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      setInv(await api.listExtensions());
      setScannedAt(Date.now());
      api
        .listExtensionUpdates()
        .then((list) => setUpdates(new Map(list.map((u) => [u.id, u]))))
        .catch(() => {});
    } catch (e) {
      setLoadError(errorText(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const all = useMemo(() => inv?.extensions ?? NOTHING, [inv]);
  const contents = useMemo(() => pluginContents(all), [all]);
  const tucked = useMemo(() => new Set([...contents.values()].flat().map((e) => e.id)), [contents]);
  const tools = useMemo(() => TOOLS.filter((t) => all.some((e) => e.tool === t)), [all]);
  // A rescan can empty the chosen tool; the filter then falls back to all of them.
  const tool = toolChoice !== "all" && tools.includes(toolChoice) ? toolChoice : "all";
  const found = useMemo(
    () => all.filter((e) => (kind === "all" || e.kind === kind) && matches(e, { query, tool, offOnly })).sort(byName),
    [all, kind, query, tool, offOnly],
  );
  // While looking for something nothing is folded, shortened or tucked away, so no match is hidden.
  const narrowed = query.trim() !== "" || offOnly;
  const filtering = narrowed || kind !== "all" || tool !== "all";
  const codexInstalled = inv?.tools.find((t) => t.tool === "codex")?.installed ?? false;

  const groups = KINDS.map((k) => {
    const items = found.filter((e) => e.kind === k.id);
    const own = narrowed ? items : items.filter((e) => !tucked.has(e.id));
    const inside = items.length - own.length;
    const rows = withPlugins.has(k.id) && !narrowed ? items : own;
    const long = kind === "all" && !narrowed && rows.length > SECTION_ROWS + 1;
    return {
      ...k,
      total: items.length,
      off: items.filter((e) => !e.enabled).length,
      inside,
      long,
      rows: long && !full.has(k.id) ? rows.slice(0, SECTION_ROWS) : rows,
      hidden: rows.length - SECTION_ROWS,
      foldable: kind === "all" && !narrowed,
    };
  }).filter((g) => g.total > 0);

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
    setToolChoice("all");
    setOffOnly(false);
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

  /** Requests a preview plan for updating one installed extension to a newer version (T-212). */
  async function startUpdate(u: ExtensionUpdate) {
    setActionError(null);
    setUpdatingId(u.id);
    try {
      setPlan(await api.planExtensionUpdate(u.id, u.to));
    } catch (e) {
      setActionError(errorText(e));
    } finally {
      setUpdatingId(null);
    }
  }

  /** Refreshes the Discover catalogue from its source and reloads the visible page (T-212). */
  async function handleRefreshCatalogue() {
    setActionError(null);
    setRefreshingCatalogue(true);
    try {
      await api.refreshCatalogue();
      setDiscoverNonce((n) => n + 1);
    } catch (e) {
      setActionError(errorText(e));
    } finally {
      setRefreshingCatalogue(false);
    }
  }

  const rowButton = useCallback(
    (id: string) => listRef.current?.querySelector<HTMLElement>(`[data-row-id="${CSS.escape(id)}"]`),
    [],
  );

  // Closes the open row and keeps focus on its line.
  const closeRow = useCallback(() => {
    if (openId) rowButton(openId)?.focus();
    setOpenId(null);
  }, [openId, rowButton]);

  // Opens a row from the answer at the top, clearing whatever would hide it.
  function reveal(e: Extension) {
    clearFilters();
    setCollapsed((cur) => new Set([...cur].filter((id) => id !== e.kind)));
    setFull((cur) => new Set(cur).add(e.kind));
    setOpenId(e.id);
    requestAnimationFrame(() => {
      const row = rowButton(e.id);
      row?.focus({ preventScroll: true });
      const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      row?.scrollIntoView({ behavior: calm ? "auto" : "smooth", block: "center" });
    });
  }

  function onAction(e: Extension, a: RowAction) {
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

  // "/" jumps to the search box; Esc clears the search, then closes the open row (unless a dialog is on top).
  useEffect(() => {
    if (view !== "installed") return;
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
        addOwnOpen ||
        reviewTarget !== null ||
        document.querySelector('[role="dialog"], [role="menu"]') !== null;
      if (covered) return;
      if (ev.key === "/" && !typing) {
        ev.preventDefault();
        searchRef.current?.focus();
      } else if (ev.key === "Escape") {
        if (el === searchRef.current && query) setQuery("");
        else if (openId) closeRow();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [view, openId, query, plan, form, backupsOpen, addOwnOpen, reviewTarget, closeRow]);

  // Up and Down move between the search box and the rows on screen, in the order they are shown.
  function onArrow(ev: React.KeyboardEvent) {
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp") return;
    const rows = [...(listRef.current?.querySelectorAll<HTMLElement>("[data-row-id]") ?? [])];
    const stops = [searchRef.current, ...rows];
    const i = stops.indexOf(ev.target as HTMLElement);
    if (i < 0) return;
    ev.preventDefault();
    stops[i + (ev.key === "ArrowDown" ? 1 : -1)]?.focus();
  }

  const age = scannedAt === null ? null : formatAge(scannedAt, now);
  const status = loading
    ? "Scanning"
    : filtering
      ? `${found.length} of ${all.length} match`
      : age && (age === "now" ? "Scanned just now" : `Scanned ${age} ago`);
  const catalogueAge = updatedLabel(fetchedAt, now);
  const anyDialogOpen = plan !== null || form !== null || backupsOpen || addOwnOpen || reviewTarget !== null;

  return (
    <main data-area="chat" className="relative flex h-full min-h-0 min-w-0 flex-col overflow-hidden bg-bg">
      <header className="flex min-h-14 shrink-0 flex-wrap items-center gap-x-3.5 gap-y-1.5 border-b border-line px-4 py-2 sm:px-6">
        <h1 className="text-title text-text">Extensions</h1>
        <Segmented
          size="sm"
          aria-label="Extensions view"
          value={view}
          onChange={switchView}
          options={[
            { value: "installed", label: "Installed" },
            { value: "discover", label: "Discover" },
          ]}
        />
        {view === "installed" && all.length > 0 && (
          <div className="max-w-full overflow-x-auto">
            <Segmented
              size="sm"
              aria-label="Type"
              value={kind}
              onChange={setKind}
              options={[{ value: "all", label: "All" }, ...KINDS.map((k) => ({ value: k.id, label: k.label }))]}
            />
          </div>
        )}
        <div className="ml-auto flex min-w-0 flex-wrap items-center gap-1">
          {view === "installed" ? (
            <>
              <span className="mr-1 truncate text-[11px] text-text-muted" aria-live="polite">
                {status}
              </span>
              <Button
                variant="ghost"
                size="sm"
                iconOnly
                icon="refresh"
                aria-label="Rescan"
                busy={loading}
                onClick={load}
              />
              <Button
                variant="ghost"
                size="sm"
                iconOnly
                icon="clock"
                aria-label="Backups"
                onClick={() => setBackupsOpen(true)}
              />
              <Button size="sm" icon="plus" onClick={() => setAddOwnOpen(true)}>
                Add
              </Button>
            </>
          ) : (
            <>
              {catalogueAge && (
                <span className="mr-1 truncate text-[11px] text-text-muted" aria-live="polite">
                  {catalogueAge}
                </span>
              )}
              <Button
                variant="ghost"
                size="sm"
                iconOnly
                icon="refresh"
                aria-label="Refresh catalogue"
                busy={refreshingCatalogue}
                onClick={() => void handleRefreshCatalogue()}
              />
              <Button size="sm" icon="plus" onClick={() => setAddOwnOpen(true)}>
                Add your own
              </Button>
            </>
          )}
        </div>
      </header>

      <div className="min-h-0 flex-1 overflow-y-auto px-4 pt-5 pb-5 sm:px-6">
        {toSignIn.length > 0 && (
          <div className="mx-auto mb-5 flex max-w-400 flex-col gap-2">
            <SignInNotes servers={toSignIn} onDone={(s) => setToSignIn((cur) => cur.filter((x) => x !== s))} />
          </div>
        )}
        {view === "discover" ? (
          <>
            {actionError && (
              <div className="mx-auto mb-4 max-w-400">
                <Callout tone="danger">{actionError}</Callout>
              </div>
            )}
            <DiscoverView
              reloadNonce={discoverNonce}
              dialogOpen={anyDialogOpen}
              onFetchedAt={setFetchedAt}
              onAdd={(entry) => setReviewTarget({ entry })}
              onAddOwn={() => setAddOwnOpen(true)}
            />
          </>
        ) : (
          <div className="@container mx-auto flex max-w-400 flex-col gap-5" onKeyDown={onArrow}>
            {actionError && <Callout tone="danger">{actionError}</Callout>}
            {loadError && (
              <Callout tone="danger">
                <p role="alert">{loadError}</p>
                <Button size="sm" className="mt-2" onClick={load}>
                  Try again
                </Button>
              </Callout>
            )}
            {!inv ? (
              !loadError && <p className="text-text-muted">Scanning your tools</p>
            ) : (
              <>
                {(all.length > 0 || inv.warnings.length > 0) && (
                  <Verdict
                    inv={inv}
                    tucked={tucked}
                    onReveal={reveal}
                    onOffOnly={() => {
                      clearFilters();
                      setOffOnly(true);
                    }}
                  />
                )}
                {all.length > 0 && (
                  <div className="flex flex-wrap items-center gap-2.5">
                    <div className="relative max-w-105 min-w-0 flex-1 basis-50">
                      <Icon
                        name="search"
                        size={16}
                        className="absolute top-1/2 left-2 -translate-y-1/2 text-text-muted"
                      />
                      <input
                        ref={searchRef}
                        value={query}
                        onChange={(e) => setQuery(e.target.value)}
                        placeholder="Search extensions"
                        aria-label="Search extensions"
                        aria-keyshortcuts="/"
                        className={`${inputClass()} pl-8`}
                      />
                    </div>
                    {tools.length > 1 && (
                      <div className="max-w-full overflow-x-auto">
                        <Segmented
                          size="sm"
                          aria-label="From"
                          value={tool}
                          onChange={setToolChoice}
                          options={[
                            { value: "all", label: "All tools" },
                            ...tools.map((t) => ({ value: t, label: TOOL_LABEL[t], provider: toolProvider(t) })),
                          ]}
                        />
                      </div>
                    )}
                    {offOnly && (
                      <Chip pressed onToggle={() => setOffOnly(false)}>
                        Only turned off
                        <Icon name="x" size={12} />
                      </Chip>
                    )}
                  </div>
                )}

                <div ref={listRef} className="flex flex-col gap-6.5">
                  {all.length === 0 ? (
                    <EmptyState
                      icon="extensions"
                      title="No extensions yet"
                      action={
                        <Button size="sm" icon="plus" onClick={() => setAddOwnOpen(true)}>
                          Add an extension
                        </Button>
                      }
                    >
                      Add a server or a plugin here, or in one of your tools. Central finds it on the next scan.
                    </EmptyState>
                  ) : groups.length === 0 ? (
                    <EmptyState
                      icon="search"
                      title={query.trim() ? `No extensions match "${query.trim()}"` : "No extensions here"}
                      action={
                        <Button size="sm" onClick={clearFilters}>
                          Clear filters
                        </Button>
                      }
                    >
                      Try a tool name like Antigravity, or clear the filters.
                    </EmptyState>
                  ) : (
                    groups.map((g) => {
                      const closed = g.foldable && collapsed.has(g.id);
                      const bodyId = `${listId}-${g.id}`;
                      return (
                        <section key={g.id}>
                          <SectionHeader
                            title={g.label}
                            meta={g.off > 0 && !offOnly ? `${g.total}, ${g.off} off` : String(g.total)}
                            className={closed ? "" : "mb-2"}
                            collapsed={closed}
                            onToggle={g.foldable ? () => setCollapsed((cur) => flipped(cur, g.id)) : undefined}
                            controls={bodyId}
                          />
                          {!closed && (
                            <div id={bodyId}>
                              {g.rows.map((e) => (
                                <ExtensionRow
                                  key={e.id}
                                  ext={e}
                                  contents={contents.get(e.id) ?? NOTHING}
                                  update={updates.get(e.id)}
                                  updating={updatingId === e.id}
                                  q={query}
                                  open={e.id === openId}
                                  codexInstalled={codexInstalled}
                                  onOpen={() => setOpenId((id) => (id === e.id ? null : e.id))}
                                  onAction={(a) => onAction(e, a)}
                                  onUpdate={(u) => void startUpdate(u)}
                                  onShared={onShared}
                                />
                              ))}
                              {(g.long || g.inside > 0) && (
                                <div className="flex flex-wrap gap-1 border-t border-line pt-1.5">
                                  {g.long && (
                                    <Button
                                      variant="ghost"
                                      size="sm"
                                      className="-ml-0.75"
                                      onClick={() => setFull((cur) => flipped(cur, g.id))}
                                    >
                                      {full.has(g.id) ? "Show fewer" : `Show ${g.hidden} more`}
                                    </Button>
                                  )}
                                  {g.inside > 0 && (
                                    <Button
                                      variant="ghost"
                                      size="sm"
                                      className={g.long ? "" : "-ml-0.75"}
                                      onClick={() => setWithPlugins((cur) => flipped(cur, g.id))}
                                    >
                                      {withPlugins.has(g.id)
                                        ? "Hide those that come with plugins"
                                        : `Show ${g.inside} that come${g.inside === 1 ? "s" : ""} with plugins`}
                                    </Button>
                                  )}
                                </div>
                              )}
                            </div>
                          )}
                        </section>
                      );
                    })
                  )}
                </div>
              </>
            )}
          </div>
        )}
      </div>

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
      {addOwnOpen && (
        <AddOwnDialog
          onClose={() => setAddOwnOpen(false)}
          onReview={(entry, initialValues) => {
            setAddOwnOpen(false);
            setReviewTarget({ entry, initialValues });
          }}
          onManual={() => {
            setAddOwnOpen(false);
            setForm({ kind: "add" });
          }}
        />
      )}
      {reviewTarget && (
        <ReviewDialog
          entry={reviewTarget.entry}
          tool={null}
          initialValues={reviewTarget.initialValues}
          onClose={() => {
            setReviewTarget(null);
            // Also after a part of it failed: what was added shows.
            void load();
            setDiscoverNonce((n) => n + 1);
          }}
          onDone={(added) => {
            const left = added.filter((a) => ["needed", "inTool", "noServer"].includes(a.signIn));
            setToSignIn((cur) => [...cur, ...left]);
            toast.show({
              tone: "success",
              message: addedToastText(
                reviewTarget.entry.title,
                added.map((a) => a.tool),
              ),
            });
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
