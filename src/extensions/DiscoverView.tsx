// Discover view inside the Extensions tab (T-212): searches the local catalogue of reviewed and
// publisher-checked MCP servers and plugins, plus an opt-in online search of the open MCP Registry.
// Rendered by ExtensionsView; opens ReviewDialog or AddOwnDialog through parent callbacks.
import { useCallback, useEffect, useRef, useState } from "react";
import type { BrowseItem, CatalogueEntry, Tool } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import { installedInLine, isFullyInstalled, kindLabel, needsLine, publisherLine, supportedTools } from "./discover";
import { TOOL_LABEL } from "./list";
import { entryInitial, isSafeHttpsUrl, REVIEW_TOOLS } from "./suggest";
import { toolProvider } from "./ui";
import { openLink, useOpenExternal } from "../lib/useOpenExternal";
import {
  Badge,
  Button,
  Callout,
  EmptyState,
  ExpandRow,
  Icon,
  ProviderMark,
  SectionHeader,
  Segmented,
  Spinner,
  inputClass,
} from "../ui";

type DiscoverKind = "all" | "mcp" | "plugin";
type DiscoverTool = "all" | Tool;
type CommunityState = "idle" | "loading" | "done" | "error";

const SEARCH_DEBOUNCE_MS = 200;

export default function DiscoverView({
  reloadNonce,
  dialogOpen,
  onFetchedAt,
  onAdd,
  onAddOwn,
}: {
  reloadNonce: number;
  dialogOpen: boolean;
  onFetchedAt: (ts: number | null) => void;
  onAdd: (entry: CatalogueEntry) => void;
  onAddOwn: () => void;
}) {
  const [query, setQuery] = useState("");
  const [debouncedQuery, setDebouncedQuery] = useState("");
  const [kind, setKind] = useState<DiscoverKind>("all");
  const [tool, setTool] = useState<DiscoverTool>("all");
  const [items, setItems] = useState<BrowseItem[]>([]);
  const [total, setTotal] = useState(0);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [openKey, setOpenKey] = useState<string | null>(null);

  const [communityState, setCommunityState] = useState<CommunityState>("idle");
  const [communityItems, setCommunityItems] = useState<BrowseItem[]>([]);
  const [communityError, setCommunityError] = useState<string | null>(null);

  const browseReqRef = useRef(0);
  const communityReqRef = useRef(0);
  const listRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  // Debounce search text before hitting browse_extensions.
  useEffect(() => {
    const timer = window.setTimeout(() => setDebouncedQuery(query), SEARCH_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [query]);

  // Any change in query, kind or tool resets the community section back to the search button.
  useEffect(() => {
    communityReqRef.current++;
    setCommunityState("idle");
    setCommunityItems([]);
    setCommunityError(null);
  }, [query, kind, tool]);

  const loadPage = useCallback(
    async (offset: number, append: boolean) => {
      const reqId = ++browseReqRef.current;
      if (append) setLoadingMore(true);
      else setLoading(true);
      setLoadError(null);
      try {
        const page = await api.browseExtensions({
          query: debouncedQuery.trim(),
          kind: kind === "all" ? null : kind,
          tool: tool === "all" ? null : tool,
          offset,
        });
        if (browseReqRef.current !== reqId) return;
        setItems((prev) => (append ? [...prev, ...page.items] : page.items));
        setTotal(page.total);
        onFetchedAt(page.fetchedAt);
      } catch (e) {
        if (browseReqRef.current !== reqId) return;
        setLoadError(errorText(e));
      } finally {
        if (browseReqRef.current === reqId) {
          setLoading(false);
          setLoadingMore(false);
        }
      }
    },
    [debouncedQuery, kind, tool, onFetchedAt],
  );

  useEffect(() => {
    void loadPage(0, false);
  }, [loadPage, reloadNonce]);

  const runCommunitySearch = useCallback(async () => {
    const trimmed = query.trim();
    if (!trimmed) return;
    const reqId = ++communityReqRef.current;
    setCommunityState("loading");
    setCommunityError(null);
    try {
      const res = await api.searchCommunity(trimmed, tool === "all" ? null : tool);
      if (communityReqRef.current !== reqId) return;
      setCommunityItems(res);
      setCommunityState("done");
    } catch (e) {
      if (communityReqRef.current !== reqId) return;
      setCommunityError(errorText(e));
      setCommunityState("error");
    }
  }, [query, tool]);

  const rowButton = useCallback(
    (id: string) => listRef.current?.querySelector<HTMLElement>(`[data-row-id="${CSS.escape(id)}"]`),
    [],
  );

  const closeRow = useCallback(() => {
    if (openKey) rowButton(openKey)?.focus();
    setOpenKey(null);
  }, [openKey, rowButton]);

  // "/" jumps to the search box; Esc clears the search, then closes the open row.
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
        dialogOpen ||
        document.querySelector('[role="dialog"], [role="menu"]') !== null;
      if (covered) return;
      if (ev.key === "/" && !typing) {
        ev.preventDefault();
        searchRef.current?.focus();
      } else if (ev.key === "Escape") {
        if (el === searchRef.current && query) setQuery("");
        else if (openKey) closeRow();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [openKey, query, dialogOpen, closeRow]);

  // Up and Down move between the search box and the rows on screen.
  function onArrow(ev: React.KeyboardEvent) {
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp") return;
    const rows = [...(listRef.current?.querySelectorAll<HTMLElement>("[data-row-id]") ?? [])];
    const stops = [searchRef.current, ...rows];
    const i = stops.indexOf(ev.target as HTMLElement);
    if (i < 0) return;
    ev.preventDefault();
    stops[i + (ev.key === "ArrowDown" ? 1 : -1)]?.focus();
  }

  function clearFilters() {
    setQuery("");
    setDebouncedQuery("");
    setKind("all");
    setTool("all");
  }

  const filtering = query.trim() !== "" || kind !== "all" || tool !== "all";
  const hasMore = items.length < total;

  return (
    <div className="@container mx-auto flex max-w-400 flex-col gap-5" onKeyDown={onArrow}>
      <div className="flex flex-wrap items-center gap-2.5">
        <div className="relative max-w-105 min-w-0 flex-1 basis-50">
          <Icon name="search" size={16} className="absolute top-1/2 left-2 -translate-y-1/2 text-text-muted" />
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
        <div className="max-w-full overflow-x-auto">
          <Segmented
            size="sm"
            aria-label="Kind"
            value={kind}
            onChange={setKind}
            options={[
              { value: "all", label: "All" },
              { value: "mcp", label: "MCP servers" },
              { value: "plugin", label: "Plugins" },
            ]}
          />
        </div>
        <div className="max-w-full overflow-x-auto">
          <Segmented
            size="sm"
            aria-label="Tool"
            value={tool}
            onChange={setTool}
            options={[
              { value: "all", label: "Any tool" },
              ...REVIEW_TOOLS.map((t) => ({ value: t, label: TOOL_LABEL[t], provider: toolProvider(t) })),
            ]}
          />
        </div>
      </div>

      <div ref={listRef} className="flex flex-col gap-6.5">
        <section>
          <SectionHeader
            title="Reviewed or publisher checked"
            meta={loading && items.length === 0 ? undefined : String(total)}
            className="mb-2"
          />
          {loadError ? (
            <Callout tone="danger">
              <p role="alert">{loadError}</p>
              <Button size="sm" className="mt-2" onClick={() => void loadPage(0, false)}>
                Try again
              </Button>
            </Callout>
          ) : loading && items.length === 0 ? (
            <div className="flex items-center gap-2 py-4 text-[13px] text-text-muted" role="status" aria-live="polite">
              <Spinner size={14} />
              <span>Loading extensions</span>
            </div>
          ) : items.length === 0 ? (
            <EmptyState
              icon="search"
              title={query.trim() ? `No extensions match "${query.trim()}"` : "No extensions found"}
              action={
                <div className="flex flex-wrap items-center justify-center gap-2">
                  {filtering && (
                    <Button size="sm" onClick={clearFilters}>
                      Clear filters
                    </Button>
                  )}
                  <Button size="sm" icon="plus" onClick={onAddOwn}>
                    Add your own
                  </Button>
                </div>
              }
            >
              Try different search words, clear the filters, or paste a link or command of your own.
            </EmptyState>
          ) : (
            <div>
              {items.map((item) => {
                const key = `cat:${item.entry.id}`;
                return (
                  <DiscoverRow
                    key={key}
                    rowKey={key}
                    item={item}
                    open={openKey === key}
                    onToggle={() => setOpenKey((cur) => (cur === key ? null : key))}
                    onAdd={() => onAdd(item.entry)}
                  />
                );
              })}
              {hasMore && (
                <div className="border-t border-line pt-2">
                  <Button
                    variant="ghost"
                    size="sm"
                    className="-ml-0.75"
                    busy={loadingMore}
                    onClick={() => void loadPage(items.length, true)}
                  >
                    Show more
                  </Button>
                </div>
              )}
            </div>
          )}
        </section>

        {kind !== "plugin" && (
          <section>
            <SectionHeader
              title="Community, not reviewed"
              meta={communityState === "done" ? String(communityItems.length) : undefined}
              className="mb-2"
            />
            {communityState === "idle" && (
              <div className="flex flex-wrap items-center justify-between gap-3 py-2 text-[12px] text-text-muted">
                <p className="min-w-0 flex-1 basis-60">
                  The open MCP Registry has more matches. Anyone can publish there. Searching sends your search words to
                  it.
                </p>
                <Button size="sm" disabled={!query.trim()} onClick={() => void runCommunitySearch()}>
                  Search the community
                </Button>
              </div>
            )}
            {communityState === "loading" && (
              <div
                className="flex items-center gap-2 py-3 text-[12px] text-text-muted"
                role="status"
                aria-live="polite"
              >
                <Spinner size={14} />
                <span>Searching the open MCP Registry</span>
              </div>
            )}
            {communityState === "error" && (
              <Callout tone="danger">
                <p role="alert">{communityError}</p>
                <Button size="sm" className="mt-2" onClick={() => void runCommunitySearch()}>
                  Try again
                </Button>
              </Callout>
            )}
            {communityState === "done" &&
              (communityItems.length === 0 ? (
                <p className="py-2 text-[12px] text-text-muted">No community extensions match "{query.trim()}".</p>
              ) : (
                <div>
                  {communityItems.map((item) => {
                    const key = `com:${item.entry.id}`;
                    return (
                      <DiscoverRow
                        key={key}
                        rowKey={key}
                        item={item}
                        open={openKey === key}
                        showTrustBadge
                        onToggle={() => setOpenKey((cur) => (cur === key ? null : key))}
                        onAdd={() => onAdd(item.entry)}
                      />
                    );
                  })}
                </div>
              ))}
          </section>
        )}
      </div>
    </div>
  );
}

/** One row in Discover (reviewed or community), opening in place to publisher, command, needs and links (T-212). */
function DiscoverRow({
  rowKey,
  item,
  open,
  showTrustBadge,
  onToggle,
  onAdd,
}: {
  rowKey: string;
  item: BrowseItem;
  open: boolean;
  showTrustBadge?: boolean;
  onToggle: () => void;
  onAdd: () => void;
}) {
  const openExternal = useOpenExternal();
  const { entry } = item;
  const tools = supportedTools(entry);
  const fullyInstalled = isFullyInstalled(item);
  const firstOpt = entry.options[0] ?? null;
  const needs = needsLine(entry);
  const installedIn = installedInLine(item.installed);
  const hasSource = isSafeHttpsUrl(entry.sourceUrl);
  const hasHomepage = isSafeHttpsUrl(entry.homepage) && entry.homepage !== entry.sourceUrl;

  return (
    <ExpandRow
      open={open}
      onToggle={onToggle}
      itemId={rowKey}
      trailing={
        fullyInstalled && item.installed.every((i) => !i.enabled) ? (
          <span className="text-[12px] text-text-muted">Turned off</span>
        ) : fullyInstalled ? (
          <span className="inline-flex min-w-14 items-center justify-end gap-1 text-[12px] text-success">
            <Icon name="check" size={13} />
            <span>Added</span>
          </span>
        ) : (
          <Button variant={open ? "primary" : "secondary"} size="sm" onClick={onAdd}>
            Add
          </Button>
        )
      }
      details={
        <div className="flex flex-col gap-2 pl-2.5">
          <dl className="grid grid-cols-1 gap-x-4 gap-y-1.5 @md:grid-cols-[7rem_minmax(0,1fr)]">
            <dt className="text-text-muted">Publisher</dt>
            <dd className="min-w-0 break-words text-text">{publisherLine(entry)}</dd>
            {firstOpt && (
              <>
                <dt className="text-text-muted">Runs</dt>
                <dd className="min-w-0 font-mono text-[12px] break-all whitespace-pre-wrap text-text">
                  {firstOpt.shown}
                </dd>
              </>
            )}
            {needs && (
              <>
                <dt className="text-text-muted">Needs</dt>
                <dd className="min-w-0 break-words text-text">{needs}</dd>
              </>
            )}
            {installedIn && (
              <>
                <dt className="text-text-muted">Installed in</dt>
                <dd className="min-w-0 break-words text-text">{installedIn}</dd>
              </>
            )}
          </dl>
          {(hasSource || hasHomepage) && (
            <div className="-ml-2.75 flex flex-wrap items-center gap-2 pt-0.5">
              {hasSource && (
                <Button
                  variant="ghost"
                  size="sm"
                  icon="external"
                  onClick={() => openExternal(() => openLink(entry.sourceUrl ?? undefined))}
                >
                  Open source code
                </Button>
              )}
              {hasHomepage && (
                <Button
                  variant="ghost"
                  size="sm"
                  icon="external"
                  onClick={() => openExternal(() => openLink(entry.homepage ?? undefined))}
                >
                  Open homepage
                </Button>
              )}
            </div>
          )}
        </div>
      }
    >
      <span className="flex items-start gap-2.5 @2xl:items-center">
        <span
          aria-hidden="true"
          className="flex size-7 shrink-0 items-center justify-center rounded-lg border border-line bg-surface-raised text-[12px] font-medium text-text"
        >
          {entryInitial(entry.title)}
        </span>
        <span className="flex min-w-0 flex-1 flex-col gap-1 @2xl:flex-row @2xl:items-center @2xl:gap-3">
          <span className="flex min-w-0 flex-wrap items-center gap-1.5 @2xl:w-48 @2xl:shrink-0">
            <span className="truncate text-[13px] font-medium text-text" title={entry.title}>
              {entry.title}
            </span>
            {showTrustBadge &&
              (entry.trust === "publisherChecked" ? (
                // The domain itself: "checked" alone reads as if the named service had made it.
                <Badge icon="check">From {entry.publisher}</Badge>
              ) : (
                <Badge tone="warning" icon="alert">
                  Not reviewed
                </Badge>
              ))}
          </span>
          <span className="min-w-0 flex-1 text-[12px] wrap-break-word text-text-secondary @2xl:truncate">
            {entry.description}
          </span>
          <span className="flex shrink-0 flex-wrap items-center gap-2 text-[12px] text-text-muted">
            <span>{kindLabel(entry.kind)}</span>
            <span className="inline-flex items-center gap-1" aria-label={tools.map((t) => TOOL_LABEL[t]).join(", ")}>
              {tools.map((t) => (
                <ProviderMark key={t} provider={toolProvider(t)} size="sm" />
              ))}
            </span>
          </span>
        </span>
      </span>
    </ExpandRow>
  );
}
