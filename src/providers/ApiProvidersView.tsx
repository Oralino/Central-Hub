// API providers page (T-193, T-195): manage API provider keys, models and Central API routing.
// Mirrors ExtensionsView in layout and keyboard navigation, with a master-detail split that
// overlays the list at narrow widths (900px) so every control stays usable.
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { Button, Callout, EmptyState, Icon, SectionHeader, Segmented, inputClass, useToast } from "../ui";
import { errorText, type ApiProvidersSnapshot, type ApiRoutingMode, type EntryView } from "./api";
import { AddAutoModelDialog } from "./AutoOrderView";
import { CentralApiView } from "./CentralApiView";
import { CompressionView } from "./CompressionView";
import { api } from "./client";
import { formatClockTime, latestCheckedAt, type QuotaRange } from "./display";
import { ProviderDetails } from "./ProviderDetails";
import { AddedProviderRow, CatalogProviderRow } from "./ProviderRow";
import { QuotaView } from "./QuotaView";

type Tab = "providers" | "auto" | "quota" | "compression";
type Filter = "all" | "working" | "problems" | "off";
type SectionKey = "added" | "free" | "more";

const COLLAPSED_KEY = "hub.providers.collapsed";
const SECTION_ROWS = 8;

function loadCollapsed(): Set<SectionKey> {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]");
    if (!Array.isArray(raw)) return new Set();
    return new Set(raw.filter((v): v is SectionKey => v === "added" || v === "free" || v === "more"));
  } catch {
    return new Set();
  }
}

function flipped<T>(set: ReadonlySet<T>, key: T): Set<T> {
  const next = new Set(set);
  if (!next.delete(key)) next.add(key);
  return next;
}

/** Main API providers screen mounted by App.tsx for the "providers" sidebar view. */
export default function ApiProvidersView() {
  const [tab, setTab] = useState<Tab>("providers");
  const [routingMode, setRoutingMode] = useState<ApiRoutingMode>("best");
  const [quotaRange, setQuotaRange] = useState<QuotaRange>("today");
  const [snapshot, setSnapshot] = useState<ApiProvidersSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [togglingId, setTogglingId] = useState<string | null>(null);
  const [collapsed, setCollapsed] = useState<Set<SectionKey>>(loadCollapsed);
  const [expanded, setExpanded] = useState<ReadonlySet<"free" | "more">>(new Set());
  const [addModelOpen, setAddModelOpen] = useState(false);

  const listRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const sectionId = useId();
  const toast = useToast();

  const load = useCallback(async (quiet = false) => {
    if (!quiet) setLoading(true);
    setLoadError(null);
    try {
      setSnapshot(await api.apiProviders());
    } catch (e) {
      setLoadError(errorText(e));
    } finally {
      if (!quiet) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    let disposed = false;
    let off: (() => void) | null = null;
    api
      .onApiProvidersChanged(() => void load(true))
      .then((fn) => {
        if (disposed) fn();
        else off = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      off?.();
    };
  }, [load]);

  useEffect(() => {
    try {
      localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...collapsed]));
    } catch {
      /* storage unavailable: choice lasts for this session */
    }
  }, [collapsed]);

  const catalog = useMemo(() => snapshot?.catalog ?? [], [snapshot]);
  const entries = useMemo(() => snapshot?.entries ?? [], [snapshot]);
  const auto = useMemo(() => snapshot?.auto ?? [], [snapshot]);

  const entryById = useMemo(() => new Map(entries.map((e) => [e.id, e])), [entries]);
  const catalogById = useMemo(() => new Map(catalog.map((c) => [c.id, c])), [catalog]);

  const trimmedQuery = query.trim().toLowerCase();
  const searching = trimmedQuery !== "";
  const filtering = searching || filter !== "all";

  const matchesQuery = useCallback(
    (id: string, name: string) =>
      !trimmedQuery || name.toLowerCase().includes(trimmedQuery) || id.toLowerCase().includes(trimmedQuery),
    [trimmedQuery],
  );

  const filteredAdded = useMemo(
    () =>
      entries.filter((e) => {
        if (!matchesQuery(e.id, e.name)) return false;
        if (filter === "working") return e.enabled && e.state === "working";
        if (filter === "problems") return e.enabled && (e.state === "failed" || e.state === "limited");
        if (filter === "off") return !e.enabled || e.state === "off";
        return true;
      }),
    [entries, filter, matchesQuery],
  );

  const unadded = useMemo(
    () => catalog.filter((c) => !entryById.has(c.id) && matchesQuery(c.id, c.name)),
    [catalog, entryById, matchesQuery],
  );
  const freeTier = useMemo(() => unadded.filter((c) => c.freeTier), [unadded]);
  const moreProviders = useMemo(() => unadded.filter((c) => !c.freeTier), [unadded]);

  const showCatalogSections = filter === "all";
  const addedOffCount = entries.filter((e) => !e.enabled || e.state === "off").length;
  const checkedAt = latestCheckedAt(entries);
  const selectedCatalog = selectedId ? (catalogById.get(selectedId) ?? null) : null;
  const selectedEntry = selectedId ? (entryById.get(selectedId) ?? null) : null;

  // Checks every enabled provider entry in parallel when clicking the header refresh button.
  async function handleRefreshAll() {
    const enabled = entries.filter((e) => e.enabled);
    setRefreshing(true);
    setActionError(null);
    try {
      if (enabled.length === 0) {
        await load(true);
      } else {
        const results = await Promise.allSettled(enabled.map((e) => api.checkApiProvider(e.id)));
        const failed = results.find((r) => r.status === "rejected");
        await load(true);
        if (failed && failed.status === "rejected") setActionError(errorText(failed.reason));
      }
    } finally {
      setRefreshing(false);
    }
  }

  async function handleToggleRow(entry: EntryView, enabled: boolean) {
    setTogglingId(entry.id);
    setActionError(null);
    try {
      const updated = await api.setApiProviderEnabled(entry.id, enabled);
      setSnapshot((cur) =>
        cur ? { ...cur, entries: cur.entries.map((e) => (e.id === updated.id ? updated : e)) } : cur,
      );
      void load(true);
    } catch (e) {
      setActionError(errorText(e));
    } finally {
      setTogglingId(null);
    }
  }

  function handleEntryUpdated(updated: EntryView) {
    setSnapshot((cur) => {
      if (!cur) return cur;
      const exists = cur.entries.some((e) => e.id === updated.id);
      const nextEntries = exists
        ? cur.entries.map((e) => (e.id === updated.id ? updated : e))
        : [...cur.entries, updated];
      return { ...cur, entries: nextEntries };
    });
    void load(true);
  }

  function handleRemoved(id: string) {
    const name = catalogById.get(id)?.name ?? id;
    setSelectedId(null);
    toast.show({ tone: "success", message: `Removed ${name}.` });
    void load(true);
  }

  const rowButton = useCallback(
    (id: string) => listRef.current?.querySelector<HTMLElement>(`[data-row-id="${CSS.escape(id)}"]`),
    [],
  );

  const closeDetails = useCallback(() => {
    const prev = selectedId;
    setSelectedId(null);
    if (prev) requestAnimationFrame(() => rowButton(prev)?.focus());
  }, [selectedId, rowButton]);

  // "/" jumps to the search field; Esc clears search or closes the details panel.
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
        addModelOpen ||
        document.querySelector('[role="dialog"], [role="menu"]') !== null;
      if (covered) return;
      if (ev.key === "/" && !typing && tab === "providers") {
        ev.preventDefault();
        searchRef.current?.focus();
      } else if (ev.key === "Escape") {
        if (el === searchRef.current && query) setQuery("");
        else if (selectedId) closeDetails();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [tab, query, selectedId, addModelOpen, closeDetails]);

  function onArrow(ev: React.KeyboardEvent) {
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp") return;
    const rows = [...(listRef.current?.querySelectorAll<HTMLElement>("[data-row-id]") ?? [])];
    const stops = [searchRef.current, ...rows];
    const i = stops.indexOf(ev.target as HTMLElement);
    if (i < 0) return;
    ev.preventDefault();
    stops[i + (ev.key === "ArrowDown" ? 1 : -1)]?.focus();
  }

  const noResults =
    !loading &&
    snapshot !== null &&
    filteredAdded.length === 0 &&
    (!showCatalogSections || (freeTier.length === 0 && moreProviders.length === 0));

  const renderCatalogSection = (key: "free" | "more", title: string, items: typeof freeTier) => {
    if (items.length === 0) return null;
    const foldable = !searching;
    const closed = foldable && collapsed.has(key);
    const bodyId = `${sectionId}-${key}`;
    const long = !searching && items.length > SECTION_ROWS;
    const shown = long && !expanded.has(key) ? items.slice(0, SECTION_ROWS) : items;
    const hiddenCount = items.length - shown.length;
    return (
      <section key={key}>
        <SectionHeader
          title={title}
          meta={String(items.length)}
          className={closed ? "" : "mb-2"}
          collapsed={closed}
          onToggle={foldable ? () => setCollapsed((cur) => flipped(cur, key)) : undefined}
          controls={bodyId}
        />
        {!closed && (
          <div id={bodyId}>
            {shown.map((provider) => (
              <CatalogProviderRow
                key={provider.id}
                provider={provider}
                selected={selectedId === provider.id}
                onSelect={() => setSelectedId(provider.id)}
              />
            ))}
            {long && (
              <div className="border-t border-line pt-1.5">
                <Button variant="ghost" size="sm" onClick={() => setExpanded((cur) => flipped(cur, key))}>
                  {expanded.has(key) ? "Show fewer" : `Show ${hiddenCount} more`}
                </Button>
              </div>
            )}
          </div>
        )}
      </section>
    );
  };

  return (
    <main data-area="chat" className="@container relative flex h-full min-h-0 min-w-0 flex-col overflow-hidden bg-bg">
      <header className="flex min-h-14 shrink-0 flex-wrap items-center gap-x-3.5 gap-y-1.5 border-b border-line px-6 py-2">
        <h1 className="text-title text-text">Central API</h1>
        <Segmented
          size="sm"
          aria-label="Central API view"
          value={tab}
          onChange={setTab}
          options={[
            { value: "providers", label: "Providers" },
            { value: "auto", label: "Routing" },
            { value: "quota", label: "Quota" },
            { value: "compression", label: "Compression" },
          ]}
        />
        <div className="ml-auto flex min-w-0 items-center gap-2">
          {tab === "providers" ? (
            <>
              <span className="truncate text-xs text-text-muted" aria-live="polite">
                {refreshing ? "Checking…" : checkedAt ? `Checked ${formatClockTime(checkedAt)}` : ""}
              </span>
              <Button
                variant="ghost"
                size="sm"
                iconOnly
                icon="refresh"
                aria-label="Check enabled providers"
                busy={refreshing}
                onClick={() => void handleRefreshAll()}
              />
            </>
          ) : tab === "quota" ? (
            <Segmented
              size="sm"
              aria-label="Quota period"
              value={quotaRange}
              onChange={setQuotaRange}
              options={[
                { value: "today", label: "Today" },
                { value: "30d", label: "30 days" },
              ]}
            />
          ) : tab === "compression" ? null : routingMode === "order" ? (
            <Button
              size="sm"
              icon="plus"
              disabled={entries.length === 0}
              tooltip={entries.length === 0 ? "Connect a provider first" : undefined}
              onClick={() => setAddModelOpen(true)}
            >
              Add model
            </Button>
          ) : null}
        </div>
      </header>

      {tab === "compression" ? (
        <CompressionView />
      ) : tab === "quota" ? (
        <QuotaView range={quotaRange} onShowProviders={() => setTab("providers")} />
      ) : tab === "auto" ? (
        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
          {loadError ? (
            <Callout tone="danger">
              <p role="alert">{loadError}</p>
              <Button size="sm" className="mt-2" onClick={() => void load()}>
                Try again
              </Button>
            </Callout>
          ) : !snapshot ? (
            <p className="text-text-muted">Loading Central API</p>
          ) : (
            <CentralApiView
              entries={entries}
              auto={auto}
              initialMode={routingMode}
              onChanged={() => void load(true)}
              onModeChange={setRoutingMode}
              onOpenAdd={() => setAddModelOpen(true)}
              onShowProviders={() => setTab("providers")}
            />
          )}
        </div>
      ) : (
        <div className="relative flex min-h-0 flex-1 overflow-hidden">
          <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4.5">
            <div className="mx-auto flex max-w-400 flex-col gap-4" onKeyDown={onArrow}>
              {actionError && <Callout tone="danger">{actionError}</Callout>}
              {loadError && (
                <Callout tone="danger">
                  <p role="alert">{loadError}</p>
                  <Button size="sm" className="mt-2" onClick={() => void load()}>
                    Try again
                  </Button>
                </Callout>
              )}

              {!snapshot ? (
                !loadError && <p className="text-text-muted">Loading API providers</p>
              ) : (
                <>
                  <div className="flex flex-wrap items-center gap-2.5">
                    <div className="relative max-w-80 min-w-0 flex-1 basis-52">
                      <Icon
                        name="search"
                        size={15}
                        className="pointer-events-none absolute top-2.5 left-2.5 text-text-muted"
                      />
                      <input
                        ref={searchRef}
                        value={query}
                        onChange={(e) => setQuery(e.target.value)}
                        placeholder={catalog.length > 0 ? `Search ${catalog.length} providers` : "Search providers"}
                        aria-label="Search providers"
                        aria-keyshortcuts="/"
                        className={`${inputClass()} pl-8`}
                      />
                    </div>
                    <Segmented
                      size="sm"
                      aria-label="Filter providers"
                      value={filter}
                      onChange={setFilter}
                      options={[
                        { value: "all", label: "All" },
                        { value: "working", label: "Working" },
                        { value: "problems", label: "Problems" },
                        { value: "off", label: "Off" },
                      ]}
                    />
                  </div>

                  <div ref={listRef} className="flex flex-col gap-5">
                    {noResults ? (
                      <EmptyState
                        icon={filtering ? "search" : "plug"}
                        title={
                          searching
                            ? `No providers match "${query.trim()}"`
                            : entries.length === 0
                              ? "No API providers connected yet"
                              : "No providers match this filter"
                        }
                        action={
                          filtering ? (
                            <Button
                              size="sm"
                              onClick={() => {
                                setQuery("");
                                setFilter("all");
                              }}
                            >
                              Clear filters
                            </Button>
                          ) : undefined
                        }
                      >
                        {entries.length === 0 && filter !== "all"
                          ? "Switch to All and pick a provider to add a key."
                          : "Try another provider name or clear the filter."}
                      </EmptyState>
                    ) : (
                      <>
                        {entries.length === 0 && !filtering ? (
                          <EmptyState icon="plug" title="No API providers connected yet">
                            Pick a provider below to add a key. Its switched-on models show up in chats, rosters and
                            Central API.
                          </EmptyState>
                        ) : filteredAdded.length > 0 ? (
                          <section>
                            <SectionHeader
                              title="Added"
                              meta={
                                filter === "all" && !searching && addedOffCount > 0
                                  ? `${filteredAdded.length}, ${addedOffCount} off`
                                  : String(filteredAdded.length)
                              }
                              className={!filtering && collapsed.has("added") ? "" : "mb-2"}
                              collapsed={!filtering && collapsed.has("added")}
                              onToggle={!filtering ? () => setCollapsed((cur) => flipped(cur, "added")) : undefined}
                              controls={`${sectionId}-added`}
                            />
                            {(filtering || !collapsed.has("added")) && (
                              <div id={`${sectionId}-added`}>
                                {filteredAdded.map((entry) => (
                                  <AddedProviderRow
                                    key={entry.id}
                                    entry={entry}
                                    selected={selectedId === entry.id}
                                    busy={togglingId === entry.id}
                                    onSelect={() => setSelectedId(entry.id)}
                                    onToggle={(enabled) => void handleToggleRow(entry, enabled)}
                                  />
                                ))}
                              </div>
                            )}
                          </section>
                        ) : null}

                        {showCatalogSections && renderCatalogSection("free", "Free tier", freeTier)}
                        {showCatalogSections && renderCatalogSection("more", "More providers", moreProviders)}
                      </>
                    )}
                  </div>
                </>
              )}
            </div>
          </div>

          {selectedCatalog && (
            <>
              <div aria-hidden="true" onClick={closeDetails} className="absolute inset-0 z-10 bg-bg/60 @4xl:hidden" />
              <ProviderDetails
                catalog={selectedCatalog}
                entry={selectedEntry}
                onClose={closeDetails}
                onEntryUpdated={handleEntryUpdated}
                onRemoved={handleRemoved}
              />
            </>
          )}
        </div>
      )}

      <AddAutoModelDialog
        open={addModelOpen}
        entries={entries}
        auto={auto}
        onClose={() => setAddModelOpen(false)}
        onAdded={() => void load(true)}
      />
    </main>
  );
}
