// Sidebar Projects and Chats sections (T-009), the owner-approved three-level layout:
// folder -> one row per tool with chats there -> that tool's chats (3 newest, then Show more,
// and Show less once expanded, T-022). Data comes from `list_chats` via client.ts; open state
// is kept in localStorage (folder keys, tool rows and whether Chats is open; never titles).
// T-050 adds row Archive / Delete actions (hover/focus `···` & right-click menu), a Delete
// confirmation Dialog, and an Archived sidebar view to inspect and unarchive chats.
// T-186 adds Rename to the same menus; the name is Central's own (`rename_chat`).
import { refreshWorktrees } from "./worktrees";
import { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import { api } from "./client";
import { useRunningChatKeys } from "./liveRuns";
import { ChatNameDialog } from "./ChatNameDialog";
import {
  chatKey,
  type ChatIndex,
  type ChatRef,
  type ChatSummary,
  type ChatTool,
  type DeletePreview,
  type Folder,
} from "./api";
import { formatAge } from "../lib/time";
import {
  Badge,
  Button,
  Dialog,
  Icon,
  Menu,
  MenuItem,
  MenuSeparator,
  ProviderMark,
  SectionHeader,
  StatusDot,
} from "../ui";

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
  grok: "Grok",
  hub: "Hub",
};

const canDeleteChat = (tool: ChatTool) =>
  tool === "hub" || tool === "claudeCode" || tool === "antigravity" || tool === "codex" || tool === "grok";

/** Ids of the chats waiting for the owner (T-090): a pending approval or a blocked linked job. */
const NO_CHATS: ReadonlySet<string> = new Set();
const BlockedChats = createContext<ReadonlySet<string>>(NO_CHATS);

function folderName(folder: string | null): string {
  if (!folder) return "No folder";
  return folder.split(/[\\/]/).filter(Boolean).pop() ?? folder;
}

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
  blockedChatIds,
  ...props
}: {
  selected: ChatRef | null;
  onSelect: (c: ChatSummary) => void;
  onChatRemoved?: (c: ChatSummary) => void;
  /** Ids of chats that wait for the owner; their rows show Blocked. */
  blockedChatIds?: ReadonlySet<string>;
}) {
  return (
    <BlockedChats.Provider value={blockedChatIds ?? NO_CHATS}>
      <ProjectsTreeBody {...props} />
    </BlockedChats.Provider>
  );
}

function ProjectsTreeBody({
  selected,
  onSelect,
  onChatRemoved,
}: {
  selected: ChatRef | null;
  onSelect: (c: ChatSummary) => void;
  onChatRemoved?: (c: ChatSummary) => void;
}) {
  const [index, setIndex] = useState<ChatIndex | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [actionNote, setActionNote] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [folderCount, setFolderCount] = useState(FOLDERS_FIRST);
  const { isOpen, toggle, collapseAll } = useOpenState(index);
  const [chatsOpen, toggleChats] = useChatsOpen();

  // T-050: Archived view state and Delete confirmation dialog state.
  const [showArchived, setShowArchived] = useState(false);
  const [archivedList, setArchivedList] = useState<ChatSummary[] | null>(null);
  const [archivedRenamed, setArchivedRenamed] = useState<string[]>([]);
  const [renameTarget, setRenameTarget] = useState<ChatSummary | null>(null);
  const [archivedLoading, setArchivedLoading] = useState(false);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<ChatSummary | null>(null);
  const [deletePreview, setDeletePreview] = useState<DeletePreview | null>(null);
  const [deletePreviewError, setDeletePreviewError] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);

  // Only the newest request may update the tree, so quick clicks can't land out of order.
  const request = useRef(0);
  const archivedRequest = useRef(0);
  const showArchivedRef = useRef(showArchived);
  showArchivedRef.current = showArchived;

  const refreshArchived = useCallback(() => {
    const mine = ++archivedRequest.current;
    setArchivedLoading(true);
    api
      .listArchivedChats()
      .then((res) => {
        if (mine !== archivedRequest.current) return;
        setArchivedList(res.chats);
        setArchivedRenamed(res.renamed);
      })
      .catch((e) => {
        if (mine !== archivedRequest.current) return;
        setActionError(typeof e === "string" ? e : "Couldn't read archived chats.");
      })
      .finally(() => mine === archivedRequest.current && setArchivedLoading(false));
  }, []);

  const refresh = useCallback(() => {
    const mine = ++request.current;
    setLoading(true);
    api
      .listChats()
      .then((i) => {
        if (mine !== request.current) return;
        setIndex(i);
        setError(null);
        // The list call also notices worktree folders deleted by hand (T-101): read them again.
        void refreshWorktrees();
      })
      .catch(
        (e) => mine === request.current && setError(typeof e === "string" ? e : "Couldn't read chats from your tools."),
      )
      .finally(() => mine === request.current && setLoading(false));
    if (showArchivedRef.current) {
      refreshArchived();
    }
  }, [refreshArchived]);

  useEffect(refresh, [refresh]);
  // The core rescans after the hub creates, archives, or deletes a chat; show it.
  useEffect(() => {
    // A failed subscription only loses live refresh; the Refresh button still works.
    const off = api.onChatsChanged(refresh).catch(() => null);
    return () => void off.then((f) => f?.());
  }, [refresh]);

  useEffect(() => {
    if (showArchived) {
      refreshArchived();
    }
  }, [showArchived, refreshArchived]);

  const handleArchive = async (c: ChatSummary) => {
    const k = chatKey(c);
    setActionError(null);
    setActionNote(null);
    setBusyKey(k);
    try {
      const res = await api.archiveChat(c.tool, c.id);
      if (res.note) setActionNote(res.note);
      onChatRemoved?.(c);
      refresh();
    } catch (e) {
      setActionError(typeof e === "string" ? e : "Couldn't archive this chat.");
    } finally {
      setBusyKey((cur) => (cur === k ? null : cur));
    }
  };

  const renamedKeys = showArchived ? archivedRenamed : (index?.renamed ?? []);

  /** Saves the dialog's name (null: back to the chat's own title) and reads the lists again. */
  const handleRename = async (c: ChatSummary, name: string | null) => {
    await api.renameChat(c.tool, c.id, name);
    setRenameTarget(null);
    refresh();
  };

  const handleUnarchive = async (c: ChatSummary) => {
    const k = chatKey(c);
    setActionError(null);
    setActionNote(null);
    setBusyKey(k);
    try {
      const res = await api.unarchiveChat(c.tool, c.id);
      if (res.note) setActionNote(res.note);
      refresh();
    } catch (e) {
      setActionError(typeof e === "string" ? e : "Couldn't unarchive this chat.");
    } finally {
      setBusyKey((cur) => (cur === k ? null : cur));
    }
  };

  const handleRequestDelete = async (c: ChatSummary) => {
    setActionError(null);
    setDeleteTarget(c);
    setDeletePreview(null);
    setDeletePreviewError(null);
    try {
      const preview = await api.previewDeleteChat(c.tool, c.id);
      setDeletePreview(preview);
    } catch (e) {
      setDeletePreviewError(typeof e === "string" ? e : "Couldn't inspect this chat's files.");
    }
  };

  const closeDeleteDialog = () => {
    if (deleting) return;
    setDeleteTarget(null);
    setDeletePreview(null);
    setDeletePreviewError(null);
  };

  const confirmDelete = async () => {
    if (!deleteTarget || !deletePreview?.canDelete) return;
    setDeleting(true);
    setDeletePreviewError(null);
    try {
      await api.deleteChat(deleteTarget.tool, deleteTarget.id);
      const removed = deleteTarget;
      setDeleteTarget(null);
      setDeletePreview(null);
      onChatRemoved?.(removed);
      refresh();
    } catch (e) {
      setDeletePreviewError(typeof e === "string" ? e : "Couldn't delete this chat.");
    } finally {
      setDeleting(false);
    }
  };

  const selKey = selected ? chatKey(selected) : null;
  const folders = index?.folders ?? [];
  const more = folders.length - folderCount;
  const archivedCount = showArchived && archivedList !== null ? archivedList.length : (index?.archivedCount ?? 0);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SectionHeader
        title={showArchived ? (archivedCount > 0 ? `Archived (${archivedCount})` : "Archived") : "Projects"}
        className="px-2 pt-4 pb-1.5"
        action={
          <span className={`flex items-center gap-0.5 ${showArchived ? "" : "mr-0.5"}`}>
            {showArchived ? (
              <Button
                variant="secondary"
                size="sm"
                icon="archive"
                onClick={() => setShowArchived(false)}
                aria-label="Back to active projects and chats"
                title="Back to active chats"
              >
                Active
              </Button>
            ) : (
              <>
                {archivedCount > 0 && (
                  <Button
                    variant="ghost"
                    size="sm"
                    icon="archive"
                    onClick={() => setShowArchived(true)}
                    aria-label={`View ${archivedCount} archived chats`}
                    title="Archived chats"
                  >
                    <span className="font-mono text-[11px] tabular-nums">{archivedCount}</span>
                  </Button>
                )}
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
              </>
            )}
            <Button
              variant="ghost"
              size="sm"
              iconOnly
              icon="refresh"
              busy={loading || archivedLoading}
              onClick={refresh}
              aria-label="Refresh projects and chats"
              title="Refresh"
            />
          </span>
        }
      />

      {actionError && (
        <p className="mx-2 mb-1.5 rounded-sm bg-danger-tint px-2 py-1 text-[11px] text-danger">{actionError}</p>
      )}
      {actionNote && (
        <p className="mx-2 mb-1.5 rounded-sm bg-warning-tint px-2 py-1 text-[11px] text-warning">{actionNote}</p>
      )}

      {/* The gutter stays when nothing scrolls, so the counts always end under the header's icons (T-224). */}
      <div className="min-h-0 flex-1 [scrollbar-gutter:stable] overflow-y-auto">
        {showArchived ? (
          <ArchivedChatsView
            chats={archivedList}
            loading={archivedLoading}
            busyKey={busyKey}
            onSelect={onSelect}
            onUnarchive={handleUnarchive}
            onRename={setRenameTarget}
            onRequestDelete={handleRequestDelete}
          />
        ) : (
          <>
            {error && <p className="px-2 text-[12px] text-danger">{error}</p>}
            {index && folders.length === 0 && (
              <p className="px-2 text-[12px] text-text-muted">
                No project folders found in Claude Code or Antigravity yet.
              </p>
            )}
            {!index && !error && <p className="px-2 text-[12px] text-text-muted">Reading your chats…</p>}
            <ul>
              {folders.slice(0, folderCount).map((f) => (
                <FolderRow
                  key={f.key}
                  folder={f}
                  isOpen={isOpen}
                  toggle={toggle}
                  selKey={selKey}
                  busyKey={busyKey}
                  onSelect={onSelect}
                  onArchive={handleArchive}
                  onRename={setRenameTarget}
                  onRequestDelete={handleRequestDelete}
                />
              ))}
            </ul>
            {(more > 0 || folderCount > FOLDERS_FIRST) && (
              <div className="-ml-0.75 flex">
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
                  className="px-2 pt-4 pb-1.5"
                  action={
                    <Button
                      variant="ghost"
                      size="sm"
                      iconOnly
                      icon={chatsOpen ? "chev-d" : "chev-r"}
                      className="-mr-1.75"
                      onClick={toggleChats}
                      aria-expanded={chatsOpen}
                      aria-label={chatsOpen ? "Collapse chats" : "Expand chats"}
                      title={chatsOpen ? "Collapse" : "Expand"}
                    />
                  }
                />
                {chatsOpen && (
                  <ChatList
                    chats={index.loose}
                    selKey={selKey}
                    busyKey={busyKey}
                    onSelect={onSelect}
                    onArchive={handleArchive}
                    onRename={setRenameTarget}
                    onRequestDelete={handleRequestDelete}
                    indent="pl-2"
                    showDot
                    label="chats"
                  />
                )}
              </>
            )}
            {index?.warnings.map((w) => (
              <p key={w} className="mx-2 mt-2 rounded-sm bg-warning-tint px-2 py-1 text-[11px] text-warning">
                {w}
              </p>
            ))}
          </>
        )}
      </div>

      <ChatNameDialog
        chat={renameTarget}
        where={renameTarget ? `${TOOL_NAME[renameTarget.tool]}, ${folderName(renameTarget.folder)}` : ""}
        renamed={renameTarget !== null && renamedKeys.includes(chatKey(renameTarget))}
        onClose={() => setRenameTarget(null)}
        onRename={handleRename}
      />

      <Dialog
        open={deleteTarget !== null}
        onClose={closeDeleteDialog}
        title={deleteTarget ? `Delete "${deleteTarget.title}"?` : "Delete chat?"}
        description={deleteTarget ? `${TOOL_NAME[deleteTarget.tool]}, ${folderName(deleteTarget.folder)}` : undefined}
        size="sm"
        closeDisabled={deleting}
        footer={
          <>
            <Button variant="secondary" disabled={deleting} onClick={closeDeleteDialog} data-autofocus>
              Cancel
            </Button>
            <Button
              variant="danger"
              icon="trash"
              busy={deleting}
              disabled={deleting || !deletePreview?.canDelete}
              onClick={confirmDelete}
            >
              {deleting ? "Deleting…" : "Delete chat"}
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-3">
          <div>
            <Badge tone="danger" icon="trash">
              Permanent delete
            </Badge>
          </div>
          {!deletePreview && !deletePreviewError && (
            <p className="text-[12px] text-text-muted">Checking session file paths…</p>
          )}
          {deletePreviewError && (
            <p className="rounded-md bg-danger-tint px-2.5 py-2 text-[12px] text-danger">{deletePreviewError}</p>
          )}
          {deletePreview && deletePreview.canDelete && (
            <>
              <p className="text-[12px] leading-relaxed text-text-secondary">
                This permanently removes the session file{deletePreview.files.length === 1 ? "" : "s"} from disk. This
                cannot be undone; use <strong>Archive</strong> if you only want to hide it.
              </p>
              {deletePreview.files.length > 0 ? (
                <div className="flex flex-col gap-1.5">
                  {deletePreview.files.map((file) => (
                    <div
                      key={file}
                      className="rounded-md border border-line bg-surface-sunk px-2.5 py-2 font-mono text-[11px] break-all text-text-secondary"
                    >
                      {file}
                    </div>
                  ))}
                </div>
              ) : (
                <p className="text-[12px] text-text-muted">
                  No local session file remains on disk; thread links will be cleared.
                </p>
              )}
              {deletePreview.archivedSegments > 0 && (
                <p className="text-[11px] text-text-muted">
                  {deletePreview.archivedSegments} linked Antigravity, Codex or Grok segment
                  {deletePreview.archivedSegments === 1 ? "" : "s"} in this thread will be archived instead of deleted.
                </p>
              )}
            </>
          )}
          {deletePreview && !deletePreview.canDelete && (
            <p className="text-[12px] text-text-muted">
              {deletePreview.reason ?? "This chat can only be archived from Central."}
            </p>
          )}
        </div>
      </Dialog>
    </div>
  );
}

function ArchivedChatsView({
  chats,
  loading,
  busyKey,
  onSelect,
  onUnarchive,
  onRename,
  onRequestDelete,
}: {
  chats: ChatSummary[] | null;
  loading: boolean;
  busyKey: string | null;
  onSelect: (c: ChatSummary) => void;
  onUnarchive: (c: ChatSummary) => void;
  onRename: (c: ChatSummary) => void;
  onRequestDelete: (c: ChatSummary) => void;
}) {
  if (!chats && loading) {
    return <p className="px-2 text-[12px] text-text-muted">Loading archived chats…</p>;
  }
  if (!chats || chats.length === 0) {
    return <p className="px-2 text-[12px] text-text-muted">No archived chats.</p>;
  }
  return (
    <ul className="flex flex-col gap-1 px-1" aria-label="Archived chats">
      {chats.map((c) => {
        const k = chatKey(c);
        const busy = busyKey === k;
        const canDelete = canDeleteChat(c.tool);
        return (
          <li key={k} className="flex items-center gap-1.5 rounded-md border border-line bg-surface-card px-2 py-1.5">
            <ProviderMark provider={c.tool} size="sm" />
            <button
              type="button"
              onClick={() => onSelect(c)}
              title={`${c.title} (${folderName(c.folder)}, ${TOOL_NAME[c.tool]})`}
              className="min-w-0 flex-1 text-left"
            >
              <span className="block truncate text-[12px] text-text">{c.title}</span>
              <span className="block truncate text-[11px] text-text-muted">
                {folderName(c.folder)}, {TOOL_NAME[c.tool]}
                {c.updatedMs > 0 ? `, ${formatAge(c.updatedMs)}` : ""}
              </span>
            </button>
            <Button
              variant="secondary"
              size="sm"
              icon="undo"
              busy={busy}
              disabled={busy}
              onClick={() => onUnarchive(c)}
              aria-label={`Unarchive ${c.title}`}
            >
              Unarchive
            </Button>
            {canDelete && (
              <Menu
                placement="bottom-end"
                width={180}
                label={`Actions for ${c.title}`}
                trigger={(trigger) => (
                  <Button
                    {...trigger}
                    variant="ghost"
                    size="sm"
                    iconOnly
                    icon="more"
                    disabled={busy}
                    aria-label={`More actions for ${c.title}`}
                  />
                )}
              >
                <MenuItem icon="undo" onSelect={() => onUnarchive(c)}>
                  Unarchive
                </MenuItem>
                <MenuItem icon="edit" onSelect={() => onRename(c)}>
                  Rename
                </MenuItem>
                <MenuSeparator />
                <MenuItem icon="trash" tone="danger" onSelect={() => onRequestDelete(c)}>
                  Delete
                </MenuItem>
              </Menu>
            )}
          </li>
        );
      })}
    </ul>
  );
}

function FolderRow({
  folder,
  isOpen,
  toggle,
  selKey,
  busyKey,
  onSelect,
  onArchive,
  onRename,
  onRequestDelete,
}: {
  folder: Folder;
  isOpen: (k: string) => boolean;
  toggle: (k: string) => void;
  selKey: string | null;
  busyKey: string | null;
  onSelect: (c: ChatSummary) => void;
  onArchive: (c: ChatSummary) => void;
  onRename: (c: ChatSummary) => void;
  onRequestDelete: (c: ChatSummary) => void;
}) {
  const open = isOpen(folder.key);
  return (
    <li>
      <button
        onClick={() => toggle(folder.key)}
        aria-expanded={open}
        title={folder.path}
        className="flex h-[30px] w-full items-center gap-1.5 rounded-md px-2 text-left text-text-secondary hover:bg-surface-raised hover:text-text"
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
                  className="flex h-7 w-full items-center gap-2 rounded-md pr-2 pl-6.5 text-left text-text-tertiary hover:bg-surface-raised hover:text-text"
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
                    busyKey={busyKey}
                    onSelect={onSelect}
                    onArchive={onArchive}
                    onRename={onRename}
                    onRequestDelete={onRequestDelete}
                    indent="pl-13.5"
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
  busyKey,
  onSelect,
  onArchive,
  onRename,
  onRequestDelete,
  indent,
  showDot,
  label,
}: {
  chats: ChatSummary[];
  selKey: string | null;
  busyKey: string | null;
  onSelect: (c: ChatSummary) => void;
  onArchive: (c: ChatSummary) => void;
  onRename: (c: ChatSummary) => void;
  onRequestDelete: (c: ChatSummary) => void;
  indent: string;
  showDot?: boolean;
  /** For the Show more button's accessible name */
  label: string;
}) {
  const running = useRunningChatKeys();
  const blockedIds = useContext(BlockedChats);
  const [count, setCount] = useState(CHATS_FIRST);
  const more = chats.length - count;
  return (
    <ul>
      {chats.slice(0, count).map((c) => {
        const k = chatKey(c);
        const sel = k === selKey;
        const isRunning = running.has(k);
        const busy = busyKey === k;
        return (
          <ChatRow
            key={c.id}
            chat={c}
            selected={sel}
            running={isRunning}
            blocked={blockedIds.has(c.id)}
            busy={busy}
            indent={indent}
            showDot={showDot}
            onSelect={onSelect}
            onArchive={onArchive}
            onRename={onRename}
            onRequestDelete={onRequestDelete}
          />
        );
      })}
      {(more > 0 || count > CHATS_FIRST) && (
        <li className={`pr-1.5 ${indent}`}>
          <div className="-ml-1 flex gap-1">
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
          </div>
        </li>
      )}
    </ul>
  );
}

function ChatRow({
  chat,
  selected,
  running,
  blocked,
  busy,
  indent,
  showDot,
  onSelect,
  onArchive,
  onRename,
  onRequestDelete,
}: {
  chat: ChatSummary;
  selected: boolean;
  running: boolean;
  /** Waiting for the owner (T-090). */
  blocked: boolean;
  busy: boolean;
  indent: string;
  showDot?: boolean;
  onSelect: (c: ChatSummary) => void;
  onArchive: (c: ChatSummary) => void;
  onRename: (c: ChatSummary) => void;
  onRequestDelete: (c: ChatSummary) => void;
}) {
  const triggerBtnRef = useRef<HTMLButtonElement | null>(null);
  const deletable = canDeleteChat(chat.tool);
  return (
    <li
      onContextMenu={(e) => {
        e.preventDefault();
        if (triggerBtnRef.current && triggerBtnRef.current.getAttribute("aria-expanded") !== "true") {
          triggerBtnRef.current.click();
        }
      }}
      className={`group relative flex h-7 items-center rounded-md ${
        selected ? "bg-surface-raised text-text" : "text-text-tertiary hover:bg-surface-raised hover:text-text"
      }`}
    >
      <button
        onClick={() => onSelect(chat)}
        aria-current={selected ? "true" : undefined}
        title={`${chat.title} (${chat.via ?? TOOL_NAME[chat.tool]}${chat.updatedMs > 0 ? `, ${new Date(chat.updatedMs).toLocaleString()}` : ""})`}
        className={`flex h-full min-w-0 flex-1 items-center gap-2 rounded-md pr-2 ${indent} text-left`}
      >
        {showDot && <ProviderMark provider={chat.tool} size="sm" />}
        <span className="min-w-0 truncate">{chat.title}</span>
        {/* T-034/T-035: the Local / API model a chat runs on. It gives way before the title. */}
        {chat.via && (
          <span className="min-w-0 flex-1 shrink-[4] basis-0 truncate text-[11px] text-text-muted">{chat.via}</span>
        )}
        {blocked ? (
          <span className="ml-auto shrink-0" title="Waiting for you">
            <Badge tone="warning" dot="blocked">
              Blocked
            </Badge>
          </span>
        ) : (
          running && (
            <span role="img" aria-label="Running" title="Running" className="ml-auto flex">
              <StatusDot status="running" />
            </span>
          )
        )}
        {/* T-228: every chat has its own branch. */}
        {chat.branch && (
          <span
            title={`Works on ${chat.branch}`}
            className={`flex max-w-2/5 min-w-0 shrink-0 items-center gap-1 font-mono text-[11px] text-text-muted ${
              blocked || running ? "" : "ml-auto"
            }`}
          >
            <Icon name="branch" size={12} className="shrink-0" />
            <span className="sr-only">Branch </span>
            <span className="truncate">{chat.branch}</span>
          </span>
        )}
      </button>
      <div className="pointer-events-none absolute right-0.5 flex items-center opacity-0 transition-opacity group-focus-within:pointer-events-auto group-focus-within:opacity-100 group-hover:pointer-events-auto group-hover:opacity-100 has-[[aria-expanded=true]]:pointer-events-auto has-[[aria-expanded=true]]:opacity-100">
        <Menu
          placement="bottom-end"
          width={196}
          label={`Actions for ${chat.title}`}
          trigger={(trigger) => (
            <Button
              {...trigger}
              ref={(el) => {
                triggerBtnRef.current = el;
                trigger.ref(el);
              }}
              variant="ghost"
              size="sm"
              iconOnly
              icon="more"
              disabled={busy}
              aria-label={`Chat actions for ${chat.title}`}
              className="bg-surface-raised"
            />
          )}
        >
          <MenuItem icon="edit" disabled={busy} onSelect={() => onRename(chat)}>
            Rename
          </MenuItem>
          <MenuItem
            icon="archive"
            disabled={running || busy}
            hint={running ? "Running" : deletable ? undefined : "No delete"}
            onSelect={() => onArchive(chat)}
          >
            Archive
          </MenuItem>
          {deletable && (
            <>
              <MenuSeparator />
              <MenuItem
                icon="trash"
                tone="danger"
                disabled={running || busy}
                hint={running ? "Running" : undefined}
                onSelect={() => onRequestDelete(chat)}
              >
                Delete
              </MenuItem>
            </>
          )}
        </Menu>
      </div>
    </li>
  );
}
