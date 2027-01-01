// The Chats tab (T-189): mirrors the desktop sidebar's three-level Projects tree on mobile
// (project folder -> model/tool subfolder -> chats, 3 newest then Show more), plus Other chats
// for chats without a folder and full-text search across all chats.
import { useEffect, useState } from "react";
import { chatKey, type ChatHit, type ChatIndex, type ChatSummary, type Folder, type ToolGroup } from "../chats/api";
import { api } from "../chats/client";
import { useRunningChatKeys } from "../chats/liveRuns";
import { TOOL_NAME } from "../chats/ProjectsTree";
import { formatAge } from "../lib/time";
import { Badge, Button, Card, EmptyState, Icon, ProviderMark, SectionHeader, Spinner, toProvider } from "../ui";
import { chatHref } from "./routes";

const FOLDERS_FIRST = 8;
const FOLDERS_STEP = 10;
const CHATS_FIRST = 3;
const CHATS_STEP = 10;
const SEARCH_DELAY_MS = 300;
const OPEN_KEY = "hub.phone.chats.open";

/** The last part of a folder path, for people. */
function projectName(folder: string | null): string {
  if (!folder) return "No project";
  return folder.replace(/\\/g, "/").split("/").filter(Boolean).pop() ?? folder;
}

/** Every chat in the index, newest first. */
export function allChats(index: ChatIndex | null): ChatSummary[] {
  if (!index) return [];
  return [...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats)), ...index.loose].sort(
    (a, b) => b.updatedMs - a.updatedMs,
  );
}

/** One chat in a flat list (Home, search results, Other chats): provider logo, title, subtitle and age. */
export function ChatRow({
  chat,
  waiting,
  running,
  snippet,
}: {
  chat: ChatSummary;
  waiting?: boolean;
  running?: boolean;
  snippet?: string;
}) {
  return (
    <a
      href={chatHref(chat)}
      className="flex min-h-14 items-center gap-3 py-2.5 text-inherit no-underline active:bg-surface-raised"
    >
      <ProviderMark provider={toProvider(chat.groupTool ?? chat.tool) ?? "hub"} size="md" />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-sm text-text">{chat.title}</span>
        <span className="block truncate text-xs text-text-muted">{snippet ?? projectName(chat.folder)}</span>
      </span>
      {waiting ? (
        <Badge tone="warning" icon="alert">
          Needs you
        </Badge>
      ) : running ? (
        <Badge tone="accent" dot="running">
          Running
        </Badge>
      ) : (
        <span className="shrink-0 font-mono text-xs text-text-muted tabular-nums">{formatAge(chat.updatedMs)}</span>
      )}
      <Icon name="chev-r" size={14} className="shrink-0 text-text-muted" />
    </a>
  );
}

/** One chat nested inside a project's model/tool subfolder (omits redundant folder & provider icon). */
function NestedChatRow({ chat, waiting, running }: { chat: ChatSummary; waiting: boolean; running: boolean }) {
  return (
    <a
      href={chatHref(chat)}
      className="flex min-h-12 items-center gap-2.5 py-2 pr-3 pl-10 text-inherit no-underline active:bg-surface-raised"
    >
      <span className="min-w-0 flex-1">
        <span className="block truncate text-sm text-text">{chat.title}</span>
        {chat.via && <span className="block truncate text-xs text-text-muted">{chat.via}</span>}
      </span>
      {waiting ? (
        <Badge tone="warning" icon="alert">
          Needs you
        </Badge>
      ) : running ? (
        <Badge tone="accent" dot="running">
          Running
        </Badge>
      ) : (
        <span className="shrink-0 font-mono text-xs text-text-muted tabular-nums">{formatAge(chat.updatedMs)}</span>
      )}
      <Icon name="chev-r" size={14} className="shrink-0 text-text-muted" />
    </a>
  );
}

function loadOpen(): Set<string> | null {
  try {
    const raw = localStorage.getItem(OPEN_KEY);
    return raw ? new Set(JSON.parse(raw) as string[]) : null;
  } catch {
    return null;
  }
}

/** Remembered open folder and tool-subfolder keys; defaults to the newest folder and its first tool open. */
function useOpenTree(index: ChatIndex | null) {
  const [open, setOpen] = useState<Set<string> | null>(loadOpen);

  useEffect(() => {
    if (open !== null) return;
    const first = index?.folders[0];
    if (!first) return;
    const initial = new Set<string>([first.key]);
    if (first.tools[0]) initial.add(`${first.key}:${first.tools[0].tool}`);
    setOpen(initial);
  }, [index, open]);

  useEffect(() => {
    if (open === null) return;
    try {
      localStorage.setItem(OPEN_KEY, JSON.stringify([...open]));
    } catch {
      // Storage unavailable: keep working for this session.
    }
  }, [open]);

  const toggle = (key: string) =>
    setOpen((prev) => {
      const next = new Set(prev ?? []);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });

  return {
    isOpen: (key: string) => open?.has(key) ?? false,
    hasOpen: (open?.size ?? 0) > 0,
    toggle,
    collapseAll: () => setOpen(new Set()),
  };
}

/** One model/tool subfolder inside a project folder. */
function ToolSubfolder({
  folderKey,
  group,
  open,
  onToggle,
  waitingIds,
  runningKeys,
}: {
  folderKey: string;
  group: ToolGroup;
  open: boolean;
  onToggle: () => void;
  waitingIds: ReadonlySet<string>;
  runningKeys: ReadonlySet<string>;
}) {
  const [limit, setLimit] = useState(CHATS_FIRST);
  const waitingCount = group.chats.filter((c) => waitingIds.has(c.id)).length;
  const runningCount = group.chats.filter((c) => runningKeys.has(chatKey(c))).length;
  const shown = group.chats.slice(0, limit);
  const remaining = group.chats.length - shown.length;

  return (
    <div data-tool-group={`${folderKey}:${group.tool}`}>
      <Button
        variant="ghost"
        size="touch"
        onClick={onToggle}
        aria-expanded={open}
        className="w-full justify-start gap-2.5 rounded-none pr-3 pl-5 text-left"
      >
        <Icon name={open ? "chev-d" : "chev-r"} size={14} className="shrink-0 text-text-muted" />
        <ProviderMark provider={toProvider(group.tool) ?? "hub"} size="sm" />
        <span className="min-w-0 flex-1 truncate text-sm font-medium text-text-secondary">
          {TOOL_NAME[group.tool] ?? group.tool}
        </span>
        {waitingCount > 0 && (
          <Badge tone="warning" icon="alert">
            {waitingCount}
          </Badge>
        )}
        {runningCount > 0 && (
          <Badge tone="accent" dot="running">
            {runningCount}
          </Badge>
        )}
        <span className="shrink-0 font-mono text-xs text-text-muted tabular-nums">{group.chats.length}</span>
      </Button>
      {open && (
        <div className="divide-y divide-line border-t border-line bg-surface-sunk/40">
          {shown.map((chat) => (
            <NestedChatRow
              key={`${chat.tool}:${chat.id}`}
              chat={chat}
              waiting={waitingIds.has(chat.id)}
              running={runningKeys.has(chatKey(chat))}
            />
          ))}
          {(remaining > 0 || limit > CHATS_FIRST) && (
            <div className="flex items-center gap-2 py-0.5 pr-3 pl-8">
              {remaining > 0 && (
                <Button variant="ghost" size="touch" onClick={() => setLimit((n) => n + CHATS_STEP)}>
                  Show more ({remaining})
                </Button>
              )}
              {limit > CHATS_FIRST && (
                <Button variant="ghost" size="touch" onClick={() => setLimit(CHATS_FIRST)}>
                  Show less
                </Button>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

/** One project folder card containing its model/tool subfolders. */
function FolderSection({
  folder,
  open,
  isToolOpen,
  onToggleFolder,
  onToggleTool,
  waitingIds,
  runningKeys,
}: {
  folder: Folder;
  open: boolean;
  isToolOpen: (toolKey: string) => boolean;
  onToggleFolder: () => void;
  onToggleTool: (toolKey: string) => void;
  waitingIds: ReadonlySet<string>;
  runningKeys: ReadonlySet<string>;
}) {
  const total = folder.tools.reduce((sum, g) => sum + g.chats.length, 0);
  const waitingCount = folder.tools.reduce((sum, g) => sum + g.chats.filter((c) => waitingIds.has(c.id)).length, 0);
  const runningCount = folder.tools.reduce(
    (sum, g) => sum + g.chats.filter((c) => runningKeys.has(chatKey(c))).length,
    0,
  );
  const label = folder.name || projectName(folder.path);

  return (
    <Card className="overflow-hidden">
      <Button
        variant="ghost"
        size="touch"
        onClick={onToggleFolder}
        aria-expanded={open}
        className="w-full justify-start gap-2.5 rounded-none px-3 text-left"
      >
        <Icon name={open ? "chev-d" : "chev-r"} size={14} className="shrink-0 text-text-muted" />
        <Icon name="folder" size={16} className="shrink-0 text-text-muted" />
        <span className="min-w-0 flex-1 truncate text-sm font-semibold text-text">{label}</span>
        {waitingCount > 0 && (
          <Badge tone="warning" icon="alert">
            {waitingCount}
          </Badge>
        )}
        {runningCount > 0 && (
          <Badge tone="accent" dot="running">
            {runningCount}
          </Badge>
        )}
        <span className="shrink-0 font-mono text-xs text-text-muted tabular-nums">{total}</span>
      </Button>
      {open && (
        <div className="divide-y divide-line border-t border-line">
          {folder.tools.map((group) => {
            const toolKey = `${folder.key}:${group.tool}`;
            return (
              <ToolSubfolder
                key={toolKey}
                folderKey={folder.key}
                group={group}
                open={isToolOpen(toolKey)}
                onToggle={() => onToggleTool(toolKey)}
                waitingIds={waitingIds}
                runningKeys={runningKeys}
              />
            );
          })}
        </div>
      )}
    </Card>
  );
}

export function ChatsScreen({
  index,
  loading,
  waitingIds,
}: {
  index: ChatIndex | null;
  loading: boolean;
  waitingIds: ReadonlySet<string>;
}) {
  const [query, setQuery] = useState("");
  const [folderLimit, setFolderLimit] = useState(FOLDERS_FIRST);
  const [looseOpen, setLooseOpen] = useState(false);
  const [looseLimit, setLooseLimit] = useState(CHATS_FIRST);
  const [found, setFound] = useState<{ query: string; hits: ChatHit[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const runningKeys = useRunningChatKeys();
  const tree = useOpenTree(index);
  const typed = query.trim();

  useEffect(() => {
    if (typed.length < 2) return;
    let alive = true;
    const timer = window.setTimeout(() => {
      api
        .searchChats(typed)
        .then((r) => {
          if (!alive) return;
          setFound({ query: typed, hits: r.hits });
          setError(null);
        })
        .catch((e) => alive && setError(e instanceof Error ? e.message : String(e)));
    }, SEARCH_DELAY_MS);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [typed]);

  const searching = typed.length >= 2;
  const folders = index?.folders ?? [];
  const loose = index?.loose ?? [];
  const empty = folders.length === 0 && loose.length === 0;
  const shownFolders = folders.slice(0, folderLimit);
  const moreFolders = folders.length - shownFolders.length;
  const shownLoose = loose.slice(0, looseLimit);
  const moreLoose = loose.length - shownLoose.length;

  return (
    <div className="flex flex-col gap-4">
      <label className="flex h-11 items-center gap-2 rounded-lg border border-line-strong bg-surface-sunk px-3 focus-within:shadow-focus">
        <Icon name="search" size={16} className="shrink-0 text-text-muted" />
        <input
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Search all chats"
          aria-label="Search all chats"
          className="min-w-0 flex-1 bg-transparent text-base text-text outline-none placeholder:text-text-muted"
        />
      </label>

      {error && <p className="text-sm text-danger">{error}</p>}

      {searching ? (
        found?.query !== typed ? (
          <p className="flex items-center gap-2 text-sm text-text-muted">
            <Spinner /> Searching
          </p>
        ) : found.hits.length === 0 ? (
          <EmptyState icon="search" title="Nothing found">
            No chat title or message has “{typed}”.
          </EmptyState>
        ) : (
          <div className="divide-y divide-line">
            {found.hits.map((hit) => (
              <ChatRow
                key={`${hit.chat.tool}:${hit.chat.id}`}
                chat={hit.chat}
                waiting={waitingIds.has(hit.chat.id)}
                running={runningKeys.has(chatKey(hit.chat))}
                snippet={hit.snippet}
              />
            ))}
          </div>
        )
      ) : empty ? (
        <EmptyState icon="chat" title={loading ? "Loading chats" : "No chats yet"}>
          {loading ? "Reading them from your PC." : "Start one with New chat."}
        </EmptyState>
      ) : (
        <>
          {folders.length > 0 && (
            <section className="flex flex-col gap-2.5">
              <SectionHeader
                title="Projects"
                action={
                  tree.hasOpen ? (
                    <Button variant="ghost" size="touch" className="-mr-4.25" onClick={tree.collapseAll}>
                      Collapse all
                    </Button>
                  ) : undefined
                }
              />
              <div className="flex flex-col gap-2.5">
                {shownFolders.map((folder) => (
                  <FolderSection
                    key={folder.key}
                    folder={folder}
                    open={tree.isOpen(folder.key)}
                    isToolOpen={tree.isOpen}
                    onToggleFolder={() => tree.toggle(folder.key)}
                    onToggleTool={tree.toggle}
                    waitingIds={waitingIds}
                    runningKeys={runningKeys}
                  />
                ))}
              </div>
              {moreFolders > 0 && (
                <Button
                  size="touch"
                  variant="secondary"
                  className="justify-center"
                  onClick={() => setFolderLimit((n) => n + FOLDERS_STEP)}
                >
                  Show more projects ({moreFolders})
                </Button>
              )}
            </section>
          )}

          {loose.length > 0 && (
            <section className="flex flex-col gap-2">
              <Card className="overflow-hidden">
                <Button
                  variant="ghost"
                  size="touch"
                  onClick={() => setLooseOpen((v) => !v)}
                  aria-expanded={looseOpen}
                  className="w-full justify-start gap-2.5 rounded-none px-3 text-left"
                >
                  <Icon name={looseOpen ? "chev-d" : "chev-r"} size={14} className="shrink-0 text-text-muted" />
                  <Icon name="chat" size={16} className="shrink-0 text-text-muted" />
                  <span className="min-w-0 flex-1 truncate text-sm font-semibold text-text">Other chats</span>
                  <span className="shrink-0 font-mono text-xs text-text-muted tabular-nums">{loose.length}</span>
                </Button>
                {looseOpen && (
                  <div className="divide-y divide-line border-t border-line px-3">
                    {shownLoose.map((chat) => (
                      <ChatRow
                        key={`${chat.tool}:${chat.id}`}
                        chat={chat}
                        waiting={waitingIds.has(chat.id)}
                        running={runningKeys.has(chatKey(chat))}
                      />
                    ))}
                    {(moreLoose > 0 || looseLimit > CHATS_FIRST) && (
                      <div className="flex items-center gap-2 py-0.5">
                        {moreLoose > 0 && (
                          <Button variant="ghost" size="touch" onClick={() => setLooseLimit((n) => n + CHATS_STEP)}>
                            Show more ({moreLoose})
                          </Button>
                        )}
                        {looseLimit > CHATS_FIRST && (
                          <Button variant="ghost" size="touch" onClick={() => setLooseLimit(CHATS_FIRST)}>
                            Show less
                          </Button>
                        )}
                      </div>
                    )}
                  </div>
                )}
              </Card>
            </section>
          )}
        </>
      )}
    </div>
  );
}
