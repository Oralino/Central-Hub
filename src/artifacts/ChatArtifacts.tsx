// The chat's side of the artifacts panel (T-064), kept small because it loads with the chat:
// the header's Artifacts menu, and the changed-files bar docked on the message box (T-097) that
// lists the files the agent edited in this session, its previews and Review. It also forwards the
// agent's edits and shell commands to open artifacts, and lets diff comments land in this chat's
// message box.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button, Menu, MenuButton, MenuItem } from "../ui";
import { parseDiff } from "./diff";
import type { LiveItem } from "../chats/liveRuns";
import {
  FILE_ICON,
  baseName,
  fileKind,
  isComponentFile,
  isDevServerCommand,
  isEditTool,
  isShellTool,
  notifyFilesChanged,
  openArtifact,
  openFile,
  pushAgentCommand,
  setCommentSink,
  toRelative,
} from "./store";

/** Header menu: open the folder's changes, files, history or a terminal. */
export function ArtifactsMenu({ folder }: { folder: string }) {
  return (
    <Menu
      label="Artifacts"
      placement="bottom-end"
      width={220}
      trigger={(t) => (
        <MenuButton trigger={t} icon="layers" aria-label="Open an artifact">
          Artifacts
        </MenuButton>
      )}
    >
      <MenuItem
        icon="diff"
        onSelect={() => openArtifact({ kind: "diff", root: folder })}
        description="What changed since the last commit"
      >
        Changes
      </MenuItem>
      <MenuItem
        icon="folder"
        onSelect={() => openArtifact({ kind: "tree", root: folder })}
        description="Files with their git status"
      >
        Files
      </MenuItem>
      <MenuItem
        icon="branch"
        onSelect={() => openArtifact({ kind: "git", root: folder })}
        description="Commits and branches"
      >
        History
      </MenuItem>
      <MenuItem
        icon="terminal"
        onSelect={() => openArtifact({ kind: "terminal", root: folder })}
        description="Run a command here"
      >
        Terminal
      </MenuItem>
      <MenuItem
        icon="globe"
        onSelect={() => openArtifact({ kind: "browser", root: "" })}
        description="Web pages the agent can use too"
      >
        Browser
      </MenuItem>
    </Menu>
  );
}

/** What the agent edited or started in this chat, as `useAgentEdits` finds it. */
export interface AgentEditsState {
  /** Paths relative to the chat folder, in the order first edited. */
  files: string[];
  /** Dev servers the agent started. */
  servers: { url: string; startedBy: string }[];
  /** Edited files that can be shown live (at most three). */
  components: string[];
  /** Lines added and removed in the edited files, from the folder's git diff; null when unknown. */
  lines: { added: number; removed: number } | null;
}

/** State key of a chat that has no id yet (its first reply); ChatView passes it. */
const NEW_CHAT = "new";
const EDITS_KEY = "hub.agentEdits";
/** Chats whose edited files are kept; the oldest are dropped past this. */
const EDITS_KEEP = 200;

/** Whether two folder-relative paths name the same file (git and the agent may differ in slashes or prefix). */
const samePath = (a: string, b: string) => {
  const x = a.replace(/\\/g, "/");
  const y = b.replace(/\\/g, "/");
  return x === y || x.endsWith(`/${y}`) || y.endsWith(`/${x}`);
};

const readEdits = (): Record<string, string[]> => {
  try {
    return JSON.parse(localStorage.getItem(EDITS_KEY) ?? "{}") as Record<string, string[]>;
  } catch {
    return {};
  }
};

/** The files the agent edited in a chat, kept across chat switches and restarts. A chat with no id yet keeps none. */
function loadEdits(key: string): string[] {
  if (key === NEW_CHAT) return [];
  const list = readEdits()[key];
  return Array.isArray(list) ? list : [];
}

function saveEdits(key: string, files: string[]) {
  if (key === NEW_CHAT) return;
  const all = readEdits();
  delete all[key]; // re-insert last, so the newest chats survive the cap
  if (files.length) all[key] = files;
  const keys = Object.keys(all);
  for (const k of keys.slice(0, Math.max(0, keys.length - EDITS_KEEP))) delete all[k];
  try {
    localStorage.setItem(EDITS_KEY, JSON.stringify(all));
  } catch {
    /* storage full or blocked: the list lasts for this session only */
  }
}

/**
 * Follows the agent's tool steps in this chat: remembers the files it edited (per chat, across chat
 * switches, until git no longer shows them as changed) and the dev servers it started, reloads open
 * artifacts after each edit, records shell commands for the terminal, and sends diff comments to
 * `onDraft` (the composer) while this chat is open.
 */
export function useAgentEdits(
  /** The chat (tool and id) the edits are kept under. */
  stateKey: string,
  folder: string | null,
  items: LiveItem[],
  /** Whether a reply is running; its end lands the last edit. */
  running: boolean,
  onDraft: (text: string) => void,
): AgentEditsState {
  const seen = useRef(0);
  // A tool step arrives when the agent asks for the edit, before the file is written, so
  // open artifacts reload once the next step arrives or the reply ends.
  const pendingEdit = useRef(false);
  // Kept here, and saved per chat, because the tool steps behind them are gone once the history
  // reloads or the owner switches chats.
  const [files, setFiles] = useState<string[]>(() => loadEdits(stateKey));
  // Dev servers the agent started, found by checking the usual ports after its command.
  const [servers, setServers] = useState<{ url: string; startedBy: string }[]>([]);
  const [lines, setLines] = useState<AgentEditsState["lines"]>(null);
  const draftRef = useRef(onDraft);
  draftRef.current = onDraft;

  useEffect(() => {
    setCommentSink((text) => draftRef.current(text));
    return () => setCommentSink(null);
  }, []);

  // React to new tool steps only, once each.
  useEffect(() => {
    if (items.length < seen.current) seen.current = 0;
    const fresh = items.slice(seen.current);
    seen.current = items.length;
    if (!folder) return;
    const edited: string[] = [];
    let landed = false;
    for (const it of fresh) {
      if (pendingEdit.current) {
        pendingEdit.current = false;
        landed = true;
      }
      if (it.kind !== "tool") continue;
      if (isEditTool(it.tool)) {
        pendingEdit.current = true;
        const rel = !it.detail.endsWith("…") ? toRelative(folder, it.detail) : null;
        if (rel) edited.push(rel);
      } else if (isShellTool(it.tool) && it.detail && !it.detail.endsWith("…") && !it.detail.includes("\n")) {
        // A multi-line script isn't a command to list or to look for a dev server in (T-116).
        pushAgentCommand(folder, it.detail);
        if (isDevServerCommand(it.detail)) findServers(it.detail);
      }
    }
    if (landed) notifyFilesChanged(folder, null, "agent");
    if (edited.length) setFiles((f) => [...f, ...edited.filter((p, i) => !f.includes(p) && edited.indexOf(p) === i)]);
  }, [items, folder]);

  useEffect(() => saveEdits(stateKey, files), [stateKey, files]);

  // A dev server takes a few seconds to listen; look twice. The client (and its dev mock) loads
  // only here, so a chat without dev servers never pays for it.
  const findServers = (command: string) => {
    const startedBy = `${command.split(/\s+/).slice(0, 3).join(" ")} · started by the agent`;
    for (const wait of [2500, 8000])
      setTimeout(() => {
        void import("./client").then(({ api }) =>
          api
            .previewPorts()
            .then((urls) =>
              setServers((s) => [
                ...s,
                ...urls.filter((u) => !s.some((x) => x.url === u)).map((url) => ({ url, startedBy })),
              ]),
            )
            .catch(() => {}),
        );
      }, wait);
  };

  useEffect(() => {
    if (running || !folder || !pendingEdit.current) return;
    pendingEdit.current = false;
    notifyFilesChanged(folder, null, "agent");
  }, [running, folder]);

  // Line counts: one git diff of the folder once a reply has ended, kept to the files the agent
  // edited. Files git no longer shows as changed (committed or reverted since) leave the list.
  useEffect(() => {
    if (running || !folder || files.length === 0) return;
    let stale = false;
    void import("./client").then(({ api }) =>
      api
        .diff(folder, null, null)
        .then((r) => {
          if (stale || !r.isRepo) return;
          const changed = parseDiff(r.diff);
          const mine = changed.filter((d) => files.some((f) => samePath(f, d.path)));
          const still = files.filter((f) => changed.some((d) => samePath(f, d.path)));
          if (still.length !== files.length) setFiles(still);
          setLines({ added: mine.reduce((n, d) => n + d.added, 0), removed: mine.reduce((n, d) => n + d.removed, 0) });
        })
        .catch(() => {}),
    );
    return () => {
      stale = true;
    };
  }, [running, folder, files]);

  return { files, servers, components: files.filter(isComponentFile).slice(0, 3), lines };
}

const BAR_KEY = "hub.changedBar";
/** Matches --tuck in styles.css: how far the bar runs under the message box's top edge. */
const TUCK_PX = 12;

const readBars = (): Record<string, boolean> => {
  try {
    return JSON.parse(localStorage.getItem(BAR_KEY) ?? "{}") as Record<string, boolean>;
  } catch {
    return {};
  }
};
const writeBars = (all: Record<string, boolean>) => {
  try {
    localStorage.setItem(BAR_KEY, JSON.stringify(all));
  } catch {
    /* storage full or blocked: the choice lasts for this session only */
  }
};

/**
 * Whether the owner opened the changed-files bar in this chat; hidden (false) until they do. A new
 * chat always starts hidden: its choice is kept under NEW_CHAT only until the chat gets its id, then
 * moves to that id, so one new chat's choice never carries into the next. Idempotent, so it is safe
 * as a useState initializer that StrictMode runs twice.
 */
function loadBarOpen(key: string): boolean {
  const all = readBars();
  if (key === NEW_CHAT) {
    if (NEW_CHAT in all) {
      delete all[NEW_CHAT];
      writeBars(all);
    }
    return false;
  }
  if (key in all) return all[key];
  if (all[NEW_CHAT]) {
    all[key] = true;
    delete all[NEW_CHAT];
    writeBars(all);
    return true;
  }
  return false;
}

function saveBarOpen(key: string, open: boolean) {
  const all = readBars();
  all[key] = open;
  writeBars(all);
}

const Lines = ({ lines }: { lines: AgentEditsState["lines"] }) =>
  lines ? (
    <span className="font-mono text-[11px] tabular-nums">
      <span className="text-success">+{lines.added}</span> <span className="text-danger">−{lines.removed}</span>
    </span>
  ) : null;

/**
 * Wraps the message box (T-097): the changed-files bar sits on its top edge, and slides down behind
 * the box when hidden, leaving a lip on the right. Hidden until the owner opens it, then remembered
 * per chat. Nothing shows when the agent edited nothing and started nothing. `stateKey` is the
 * chat (tool and id).
 */
export function ChangedFilesDock({ children, ...tray }: DockProps & { children: ReactNode }) {
  return (
    <div className="hub-dock relative">
      {/* Keyed by chat, so each chat starts with no files and its own remembered state. */}
      <DockTray key={tray.stateKey} {...tray} />
      <div className="relative z-[2]">{children}</div>
    </div>
  );
}

interface DockProps {
  stateKey: string;
  folder: string | null;
  items: LiveItem[];
  running: boolean;
  onDraft: (text: string) => void;
  /** Tells the chat how many pixels the shown bar covers above the box (0 when hidden), so it can leave room. */
  onRoomChange?: (px: number) => void;
}

function DockTray({ stateKey, folder, items, running, onDraft, onRoomChange }: DockProps) {
  const { files, servers, components, lines } = useAgentEdits(stateKey, folder, items, running, onDraft);
  const [open, setOpen] = useState(() => loadBarOpen(stateKey));
  const [listOpen, setListOpen] = useState(false);
  // How many files there were when the bar was last hidden or seen: more means new edits.
  const [seen, setSeen] = useState(0);
  const present = !!folder && (files.length > 0 || servers.length > 0);
  const shown = present && open;
  // Bar and lip mount "away" (both behind the box) and take their real place a frame later, so the
  // first lip rises from behind the box instead of appearing in place.
  const [arrived, setArrived] = useState(false);
  useEffect(() => {
    if (!present) return;
    let inner = 0;
    const outer = requestAnimationFrame(() => {
      inner = requestAnimationFrame(() => setArrived(true));
    });
    return () => {
      cancelAnimationFrame(outer);
      cancelAnimationFrame(inner);
    };
  }, [present]);
  // The bar's height (it grows when the file list opens), less the part tucked under the box.
  const barRef = useRef<HTMLElement>(null);
  const [barHeight, setBarHeight] = useState(0);
  useEffect(() => {
    const el = barRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setBarHeight(el.offsetHeight));
    ro.observe(el);
    return () => ro.disconnect();
  }, [present]);
  const room = shown ? Math.max(0, barHeight - TUCK_PX) : 0;
  useEffect(() => onRoomChange?.(room), [room, onRoomChange]);
  useEffect(() => () => onRoomChange?.(0), [onRoomChange]);
  const setBar = (next: boolean) => {
    setOpen(next);
    saveBarOpen(stateKey, next);
    setSeen(files.length);
  };
  const count = `${files.length} ${files.length === 1 ? "file" : "files"}`;
  const previews = [
    ...servers.map((s) => ({
      key: s.url,
      icon: "globe" as const,
      label: s.url.replace(/^https?:\/\//, ""),
      hint: "Preview",
      open: () => openArtifact({ kind: "browser", root: "", url: s.url, startedBy: s.startedBy }, "agent"),
    })),
    ...components.map((p) => ({
      key: p,
      icon: "eye" as const,
      label: baseName(p),
      hint: "Live component",
      open: () => openArtifact({ kind: "component", root: folder ?? "", path: p }, "agent"),
    })),
  ];
  return (
    <div
      className="hub-dock-tray absolute inset-x-0 top-0 h-0"
      data-tray={!arrived ? "away" : shown ? "shown" : "hidden"}
    >
      {present && folder && (
        <>
          <div className="hub-dock-clip hub-dock-clip--bar" inert={!shown}>
            <section
              ref={barRef}
              aria-label="Files the agent changed"
              className="hub-bar rounded-t-lg border border-b-0 border-line bg-surface-sunk"
            >
              <div className="flex items-center gap-1.5 py-1.5 pr-2 pl-2 text-[12px] text-text-secondary">
                {files.length > 0 ? (
                  <Button
                    variant="ghost"
                    size="sm"
                    icon={listOpen ? "chev-d" : "chev-r"}
                    aria-expanded={listOpen}
                    title="Files the agent edited in this chat. Review shows every change in the folder."
                    onClick={() => setListOpen((o) => !o)}
                  >
                    {count} edited
                    <Lines lines={lines} />
                  </Button>
                ) : (
                  <span className="px-2.5 text-text-muted">Started by the agent</span>
                )}
                <span className="flex-1" />
                {previews.length === 1 && (
                  <Button variant="ghost" size="sm" icon={previews[0].icon} onClick={previews[0].open}>
                    {previews[0].hint}
                  </Button>
                )}
                {previews.length > 1 && (
                  <Menu
                    label="Previews"
                    placement="top-end"
                    width={240}
                    trigger={(t) => (
                      <MenuButton trigger={t} icon="eye">
                        Previews
                      </MenuButton>
                    )}
                  >
                    {previews.map((p) => (
                      <MenuItem key={p.key} icon={p.icon} description={p.hint} onSelect={p.open}>
                        {p.label}
                      </MenuItem>
                    ))}
                  </Menu>
                )}
                {files.length > 0 && (
                  <Button size="sm" icon="diff" onClick={() => openArtifact({ kind: "diff", root: folder }, "agent")}>
                    Review
                  </Button>
                )}
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="chev-d"
                  aria-label="Hide changed files"
                  onClick={() => setBar(false)}
                />
              </div>
              {listOpen && files.length > 0 && (
                <ul className="m-0 flex max-h-48 list-none flex-col gap-0.5 overflow-y-auto px-2 pb-1.5">
                  {files.map((p) => (
                    <li key={p}>
                      <Button
                        variant="ghost"
                        size="sm"
                        icon={FILE_ICON[fileKind(p)]}
                        title={p}
                        className="w-full justify-start font-mono"
                        onClick={() => openFile(folder, p, "agent")}
                      >
                        <span className="truncate">{p}</span>
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          </div>
          <div className="hub-dock-clip hub-dock-clip--lip" inert={shown}>
            <Button
              size="sm"
              icon="chev-u"
              className="hub-lip border-line-strong bg-surface-sunk"
              onClick={() => setBar(true)}
            >
              {files.length > 0 ? count : "Started"}
              <Lines lines={lines} />
              {files.length > seen && (
                <span aria-label="New edits" className="run-dot size-1.5 rounded-full bg-accent" />
              )}
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
