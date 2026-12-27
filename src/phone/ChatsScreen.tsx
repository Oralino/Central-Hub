// The Chats tab (T-189): search over titles and messages, a project filter, and every chat newest
// first. Rows open the chat; New chat starts one. Data comes from PhoneApp's live chat index.
import { useEffect, useMemo, useState } from "react";
import type { ChatHit, ChatIndex, ChatSummary } from "../chats/api";
import { api } from "../chats/client";
import { formatAge } from "../lib/time";
import { Badge, Button, EmptyState, Icon, ProviderMark, Spinner, toProvider } from "../ui";
import { chatHref } from "./routes";

const PAGE = 30;
const SEARCH_DELAY_MS = 300;

/** The last part of a folder path, for people. */
export function projectName(folder: string | null): string {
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

/** One chat in a list: who answers, its title and project, and its age or what it waits for. */
export function ChatRow({ chat, waiting, snippet }: { chat: ChatSummary; waiting?: boolean; snippet?: string }) {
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
      ) : (
        <span className="shrink-0 font-mono text-xs text-text-muted tabular-nums">{formatAge(chat.updatedMs)}</span>
      )}
      <Icon name="chev-r" size={14} className="shrink-0 text-text-muted" />
    </a>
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
  const [project, setProject] = useState("");
  const [count, setCount] = useState(PAGE);
  const [found, setFound] = useState<{ query: string; hits: ChatHit[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const chats = useMemo(() => allChats(index), [index]);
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
  const shown = chats.filter((c) => !project || c.folder === project);

  return (
    <div className="flex flex-col gap-3">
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
      {!searching && (index?.folders.length ?? 0) > 1 && (
        <select
          value={project}
          onChange={(e) => {
            setProject(e.target.value);
            setCount(PAGE);
          }}
          aria-label="Project"
          className="h-11 rounded-lg border border-line-strong bg-surface-sunk px-3 text-base text-text"
        >
          <option value="">All projects</option>
          {index?.folders.map((f) => (
            <option key={f.path} value={f.path}>
              {projectName(f.path)}
            </option>
          ))}
        </select>
      )}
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
              <ChatRow key={`${hit.chat.tool}:${hit.chat.id}`} chat={hit.chat} snippet={hit.snippet} />
            ))}
          </div>
        )
      ) : shown.length === 0 ? (
        <EmptyState icon="chat" title={loading ? "Loading chats" : "No chats yet"}>
          {loading ? "Reading them from your PC." : "Start one with New chat."}
        </EmptyState>
      ) : (
        <>
          <div className="divide-y divide-line">
            {shown.slice(0, count).map((chat) => (
              <ChatRow key={`${chat.tool}:${chat.id}`} chat={chat} waiting={waitingIds.has(chat.id)} />
            ))}
          </div>
          {shown.length > count && (
            <Button size="touch" className="justify-center" onClick={() => setCount((n) => n + PAGE)}>
              Show more
            </Button>
          )}
        </>
      )}
    </div>
  );
}
