// The chat's side of the artifacts panel (T-064), kept small because it loads with the chat:
// the header's Artifacts menu, and the card that lists the files the agent edited in this
// session with Review changes. It also forwards the agent's edits and shell commands to open
// artifacts, and lets diff comments land in this chat's message box.
import { useEffect, useRef, useState } from "react";
import { Button, Icon, Menu, MenuButton, MenuItem } from "../ui";
import type { LiveItem } from "../chats/liveRuns";
import {
  baseName,
  isEditTool,
  isShellTool,
  notifyFilesChanged,
  openArtifact,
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

/**
 * Files the agent edited since this chat was opened, as a card with Review changes. Also
 * reloads open artifacts after each edit, records shell commands for the terminal, and sends
 * diff comments to `onDraft` (the composer) while this chat is open.
 */
export function AgentEdits({
  folder,
  items,
  running,
  onDraft,
}: {
  folder: string | null;
  items: LiveItem[];
  /** Whether a reply is running; its end lands the last edit. */
  running: boolean;
  onDraft: (text: string) => void;
}) {
  const seen = useRef(0);
  // A tool step arrives when the agent asks for the edit, before the file is written, so
  // open artifacts reload once the next step arrives or the reply ends.
  const pendingEdit = useRef(false);
  // Kept here because a finished reply folds its tool steps into one "Worked for" line.
  const [files, setFiles] = useState<string[]>([]);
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
      } else if (isShellTool(it.tool) && it.detail && !it.detail.endsWith("…")) {
        pushAgentCommand(folder, it.detail);
      }
    }
    if (landed) notifyFilesChanged(folder, null, "agent");
    if (edited.length) setFiles((f) => [...f, ...edited.filter((p, i) => !f.includes(p) && edited.indexOf(p) === i)]);
  }, [items, folder]);

  useEffect(() => {
    if (running || !folder || !pendingEdit.current) return;
    pendingEdit.current = false;
    notifyFilesChanged(folder, null, "agent");
  }, [running, folder]);

  if (!folder || !files.length) return null;
  const shown = files.slice(0, 6);
  return (
    <section aria-label="Files the agent edited" className="rounded-lg border border-line bg-surface-card px-3.5 py-3">
      <div className="flex items-center gap-2">
        <Icon name="diff" size={14} className="text-text-tertiary" />
        <span className="text-[13px] text-text">
          Edited {files.length} file{files.length === 1 ? "" : "s"}
        </span>
        <span className="ml-auto flex gap-1.5">
          <Button
            size="sm"
            variant="ghost"
            icon="folder"
            onClick={() => openArtifact({ kind: "tree", root: folder }, "agent")}
          >
            Files
          </Button>
          <Button size="sm" icon="diff" onClick={() => openArtifact({ kind: "diff", root: folder }, "agent")}>
            Review changes
          </Button>
        </span>
      </div>
      <div className="mt-2 flex flex-wrap gap-1.5">
        {shown.map((p) => (
          <Button
            key={p}
            size="sm"
            variant="ghost"
            icon="code"
            title={p}
            className="font-mono"
            onClick={() => openArtifact({ kind: "code", root: folder, path: p }, "agent")}
          >
            {baseName(p)}
          </Button>
        ))}
        {files.length > shown.length && (
          <span className="self-center text-[12px] text-text-muted">and {files.length - shown.length} more</span>
        )}
      </div>
    </section>
  );
}
