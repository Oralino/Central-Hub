// Sidebar Projects and Chats sections (T-009), the owner-approved three-level layout:
// folder -> one row per tool with chats there -> that tool's chats (3 newest, then Show more,
// and Show less once expanded, T-022). Data comes from `list_chats` via client.ts; open state
// is kept in localStorage (folder keys, tool rows and whether Chats is open; never titles). Used by Sidebar.tsx; selecting a chat calls onSelect.
import { useEffect, useRef, useState } from "react";
import { api } from "./client";
import { useRunningChatKeys } from "./liveRuns";
import { chatKey, type ChatIndex, type ChatRef, type ChatSummary, type ChatTool, type Folder } from "./api";
import { Button, Icon, ProviderMark, SectionHeader, StatusDot } from "../ui";

const FOLDERS_FIRST = 8;
const FOLDERS_STEP = 10;
const CHATS_FIRST = 3;
const CHATS_STEP = 10;
const OPEN_KEY = "hub.sidebar.open";
const CHATS_OPEN_KEY = "hub.sidebar.chatsOpen";

export const TOOL_NAME: Record<ChatTool, string> = {
  claudeCode: "Claude Code",
  antigravity: "Antigravity",
  codex: "Codex",
  hub: "Hub",
};

function loadOpen(): Set<string> | null {
  try {
    const raw = localStorage.getItem(OPEN_KEY);
    return raw ? new Set(JSON.parse(raw) as string[]) : null;
  } catch {
    return null;
  }
}

/** Remembered open rows. With nothing saved yet, the newest folder starts open.
 * `collapseAll` closes every folder and tool row (the Projects header's button, T-022). */
function useOpenState(index: ChatIndex | null) {
  const [open, setOpen] = useState<Set<string> | null>(loadOpen);
  useEffect(() => {
    if (open === null && index?.folders[0]) setOpen(new Set([index.folders[0].key]));
  }, [index, open]);
  const toggle = (key: string) =>
    setOpen((prev) => {
      const next = new Set(prev ?? []);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  useEffect(() => {
    if (open === null) return;
    try {
      localStorage.setItem(OPEN_KEY, JSON.stringify([...open]));
    } catch {
      // Storage full or turned off: the tree still works, it just won't remember.
    }
  }, [open]);
  return { isOpen: (key: string) => open?.has(key) ?? false, toggle, collapseAll: () => setOpen(new Set()) };
}

/** Whether the loose Chats section is open (T-022); remembered, open by default. */
function useChatsOpen() {
  const [open, setOpen] = useState(() => {
    try {
      return localStorage.getItem(CHATS_OPEN_KEY) !== "0";
    } catch {
      return true;
    }
  });
  const toggle = () =>
    setOpen((was) => {
      try {
        localStorage.setItem(CHATS_OPEN_KEY, was ? "0" : "1");
      } catch {
        // Storage off: the toggle still works for this session.
      }
      return !was;
    });
  return [open, toggle] as const;
}

export default function ProjectsTree({
  selected,
  onSelect,
}: {
  selected: ChatRef | null;
  onSelect: (c: ChatSummary) => void;
}) {
  const [index, setIndex] = useState<ChatIndex | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [folderCount, setFolderCount] = useState(FOLDERS_FIRST);
  const { isOpen, toggle, collapseAll } = useOpenState(index);
  const [chatsOpen, toggleChats] = useChatsOpen();

  // Only the newest request may update the tree, so quick clicks can't land out of order.
  const request = useRef(0);
  const refresh = () => {
    const mine = ++request.current;
    setLoading(true);
    api
      .listChats()
      .then((i) => {
        if (mine !== request.current) return;
        setIndex(i);
        setError(null);
      })
      .catch(
        (e) => mine === request.current && setError(typeof e === "string" ? e : "Couldn't read chats from your tools."),
      )
      .finally(() => mine === request.current && setLoading(false));
  };
  useEffect(refresh, []);
  // The core rescans after the hub creates a chat (T-011); show it.
  useEffect(() => {
    // A failed subscription only loses live refresh; the Refresh button still works.
    const off = api.onChatsChanged(refresh).catch(() => null);
    return () => void off.then((f) => f?.());
  }, []);

  const selKey = selected ? chatKey(selected) : null;
  const folders = index?.folders ?? [];
  const more = folders.length - folderCount;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SectionHeader
        title="Projects"
        className="px-1.5 pt-4 pb-1.5"
        action={
          <span className="flex items-center gap-0.5">
            <Button
              variant="ghost"
              size="sm"
              iconOnly
              icon="collapse"
              onClick={() => {
                collapseAll();
                setFolderCount(FOLDERS_FIRST);
              }}
              aria-label="Collapse all projects"
              title="Collapse all"
            />
            <Button
              variant="ghost"
              size="sm"
              iconOnly
              icon="refresh"
              busy={loading}
              onClick={refresh}
              aria-label="Refresh projects and chats"
              title="Refresh"
            />
          </span>
        }
      />
      <div className="min-h-0 flex-1 overflow-y-auto">
        {error && <p className="px-2 text-[12px] text-danger">{error}</p>}
        {index && folders.length === 0 && (
          <p className="px-2 text-[12px] text-text-muted">
            No project folders found in Claude Code or Antigravity yet.
          </p>
        )}
        {!index && !error && <p className="px-2 text-[12px] text-text-muted">Reading your chats…</p>}
        <ul>
          {folders.slice(0, folderCount).map((f) => (
            <FolderRow key={f.key} folder={f} isOpen={isOpen} toggle={toggle} selKey={selKey} onSelect={onSelect} />
          ))}
        </ul>
        {(more > 0 || folderCount > FOLDERS_FIRST) && (
          <div className="flex">
            {more > 0 && (
              <Button
                variant="ghost"
                size="sm"
                className="flex-1 text-text-muted"
                onClick={() => setFolderCount((n) => n + FOLDERS_STEP)}
              >
                Show {Math.min(more, FOLDERS_STEP)} more folders
              </Button>
            )}
            {folderCount > FOLDERS_FIRST && (
              <Button
                variant="ghost"
                size="sm"
                className="flex-1 text-text-muted"
                onClick={() => setFolderCount(FOLDERS_FIRST)}
              >
                Show fewer folders
              </Button>
            )}
          </div>
        )}

        {index && index.loose.length > 0 && (
          <>
            <SectionHeader
              title="Chats"
              className="px-1.5 pt-4 pb-1.5"
              action={
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon={chatsOpen ? "chev-d" : "chev-r"}
                  onClick={toggleChats}
                  aria-expanded={chatsOpen}
                  aria-label={chatsOpen ? "Collapse chats" : "Expand chats"}
                  title={chatsOpen ? "Collapse" : "Expand"}
                />
              }
            />
            {chatsOpen && (
              <ChatList chats={index.loose} selKey={selKey} onSelect={onSelect} indent="pl-2" showDot label="chats" />
            )}
          </>
        )}
        {index?.warnings.map((w) => (
          <p key={w} className="mx-1.5 mt-2 rounded-sm bg-warning-tint px-2 py-1 text-[11px] text-warning">
            {w}
          </p>
        ))}
      </div>
    </div>
  );
}

function FolderRow({
  folder,
  isOpen,
  toggle,
  selKey,
  onSelect,
}: {
  folder: Folder;
  isOpen: (k: string) => boolean;
  toggle: (k: string) => void;
  selKey: string | null;
  onSelect: (c: ChatSummary) => void;
}) {
  const open = isOpen(folder.key);
  return (
    <li>
      <button
        onClick={() => toggle(folder.key)}
        aria-expanded={open}
        title={folder.path}
        className="flex h-[30px] w-full items-center gap-1.5 rounded-md px-1.5 text-left text-text-secondary hover:bg-surface-raised hover:text-text"
      >
        <Icon
          name="chev-r"
          size={13}
          className={`shrink-0 text-text-muted transition-transform duration-[120ms] ${open ? "rotate-90" : ""}`}
        />
        <span className={`flex-1 truncate ${open ? "font-medium text-text" : ""}`}>{folder.name}</span>
        <span className="font-mono text-[11px] text-text-muted tabular-nums">
          {folder.tools.reduce((n, g) => n + g.chats.length, 0)}
        </span>
      </button>
      {open && (
        <ul>
          {folder.tools.map((g) => {
            const key = `${folder.key}|${g.tool}`;
            const toolOpen = isOpen(key);
            return (
              <li key={g.tool}>
                <button
                  onClick={() => toggle(key)}
                  aria-expanded={toolOpen}
                  className="flex h-7 w-full items-center gap-2 rounded-md pr-1.5 pl-5 text-left text-text-tertiary hover:bg-surface-raised hover:text-text"
                >
                  <ProviderMark provider={g.tool} size="sm" />
                  <span className="flex-1 truncate">{TOOL_NAME[g.tool]}</span>
                  <span
                    className="font-mono text-[11px] text-text-muted tabular-nums"
                    aria-label={`${g.chats.length} chats`}
                  >
                    {g.chats.length}
                  </span>
                </button>
                {toolOpen && (
                  <ChatList
                    chats={g.chats}
                    selKey={selKey}
                    onSelect={onSelect}
                    indent="pl-12"
                    label={`${TOOL_NAME[g.tool]} chats in ${folder.name}`}
                  />
                )}
              </li>
            );
          })}
        </ul>
      )}
    </li>
  );
}

function ChatList({
  chats,
  selKey,
  onSelect,
  indent,
  showDot,
  label,
}: {
  chats: ChatSummary[];
  selKey: string | null;
  onSelect: (c: ChatSummary) => void;
  indent: string;
  showDot?: boolean;
  /** For the Show more button's accessible name */
  label: string;
}) {
  const running = useRunningChatKeys();
  const [count, setCount] = useState(CHATS_FIRST);
  const more = chats.length - count;
  return (
    <ul>
      {chats.slice(0, count).map((c) => {
        const sel = chatKey(c) === selKey;
        return (
          <li key={c.id}>
            <button
              onClick={() => onSelect(c)}
              aria-current={sel ? "true" : undefined}
              title={`${c.title} · ${c.via ?? TOOL_NAME[c.tool]}${c.updatedMs > 0 ? ` · ${new Date(c.updatedMs).toLocaleString()}` : ""}`}
              className={`flex h-7 w-full items-center gap-2 rounded-md pr-1.5 ${indent} text-left ${sel ? "bg-surface-raised text-text" : "text-text-tertiary hover:bg-surface-raised hover:text-text"}`}
            >
              {showDot && <ProviderMark provider={c.tool} size="sm" />}
              <span className="min-w-0 truncate">{c.title}</span>
              {/* T-034/T-035: the Local · API model a chat runs on. It gives way before the title. */}
              {c.via && (
                <span className="min-w-0 flex-1 shrink-[4] basis-0 truncate text-[11px] text-text-muted">
                  · {c.via}
                </span>
              )}
              {running.has(chatKey(c)) && (
                <span role="img" aria-label="Running" title="Running" className="ml-auto flex">
                  <StatusDot status="running" />
                </span>
              )}
            </button>
          </li>
        );
      })}
      {(more > 0 || count > CHATS_FIRST) && (
        <li className={`flex gap-1 pr-1.5 ${indent}`}>
          {more > 0 && (
            <button
              onClick={() => setCount((n) => n + CHATS_STEP)}
              aria-label={`Show more ${label}`}
              className="h-6 rounded-md px-1 text-left text-[11px] text-text-muted hover:bg-surface-raised hover:text-text"
            >
              Show more
            </button>
          )}
          {count > CHATS_FIRST && (
            <button
              onClick={() => setCount(CHATS_FIRST)}
              aria-label={`Show fewer ${label}`}
              className="h-6 rounded-md px-1 text-left text-[11px] text-text-muted hover:bg-surface-raised hover:text-text"
            >
              Show less
            </button>
          )}
        </li>
      )}
    </ul>
  );
}
