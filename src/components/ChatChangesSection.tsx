import { useState } from "react";
import type { ChangedFile, ChatRef } from "../chats/api";
import { api } from "../chats/client";
import { formatTokens } from "../lib/format";
import { Button, Icon } from "../ui";
import { ago, ItemsDialog, splitPath, type PanelItem } from "./chatPanelParts";
import type { WorkTile } from "./ChatWorkTiles";
import { useChatPanelData } from "./useChatPanelData";

const STATUS: Record<string, { cls: string; word: string; kind: string }> = {
  M: { cls: "bg-warning", word: "changed", kind: "changed" },
  A: { cls: "bg-success", word: "added", kind: "new" },
  "?": { cls: "bg-success", word: "new", kind: "new" },
  D: { cls: "bg-danger", word: "deleted", kind: "deleted" },
  R: { cls: "bg-text-muted", word: "renamed", kind: "changed" },
};

const FILTERS = [
  { value: "changed", label: "Changed" },
  { value: "new", label: "New" },
  { value: "deleted", label: "Deleted" },
];

const SHOWN = 3;

function toItem(f: ChangedFile, now: number): PanelItem {
  const { dir, name } = splitPath(f.path);
  const st = STATUS[f.status] ?? STATUS.M;
  return {
    key: f.path,
    dot: st.cls,
    dotLabel: st.word,
    kind: st.kind,
    title: name,
    sub: dir,
    right:
      f.added !== null && f.removed !== null ? (
        <span className="tabular-nums">
          <span className="text-success">+{f.added}</span> <span className="text-danger">-{f.removed}</span>
        </span>
      ) : (
        <span className="text-text-muted">{f.status === "?" ? "new" : ago(f.modifiedMs, now)}</span>
      ),
  };
}

/**
 * What differs from the last commit in the chat's folder (T-083), as the Changes tile (T-122):
 * lines added and removed, how many files, and in its detail the newest few files with "Show all"
 * opening the full list in a dialog. Counts only what changed since the chat was opened here.
 * Read only.
 */
export function useChangesTile(chat: ChatRef): WorkTile {
  const changes = useChatPanelData(chat, api.getChatChanges);
  const [all, setAll] = useState(false);
  const total = changes?.isRepo ? changes.files.length + changes.more : 0;
  const now = Date.now();
  const items = (changes?.isRepo ? changes.files : []).map((f) => toItem(f, now));
  const value =
    total === 0 ? (
      <span className="text-text-muted">0</span>
    ) : (
      <>
        <span className="text-success">+{formatTokens(changes?.added ?? 0)}</span>
        <span className="text-[13px] text-danger">-{formatTokens(changes?.removed ?? 0)}</span>
      </>
    );
  const sub =
    changes && !changes.isRepo ? "not a repo" : total === 0 ? "none yet" : `${total} ${total === 1 ? "file" : "files"}`;
  const body =
    total === 0 ? (
      <p className="text-[12px] text-text-muted">
        {changes?.isRepo === false
          ? "This folder is not a git repository, so there is nothing to compare."
          : "Nothing has changed since the last commit in this chat."}
      </p>
    ) : (
      <>
        <ul className="flex flex-col gap-1.5" aria-label="Changed files">
          {items.slice(0, SHOWN).map((it) => (
            <li key={it.key} className="flex min-w-0 items-center gap-2 text-[12px]" title={it.key}>
              <span aria-hidden="true" className={`size-1.5 shrink-0 rounded-full ${it.dot}`} />
              <span className="min-w-0 flex-1 truncate font-mono text-text">{it.title}</span>
              <span className="sr-only">{it.dotLabel}</span>
              <span className="shrink-0 font-mono text-[11px]">{it.right}</span>
            </li>
          ))}
        </ul>
        <div className="-ml-2">
          <Button variant="ghost" size="sm" onClick={() => setAll(true)}>
            Show all changes
            <Icon name="chev-r" size={12} />
          </Button>
        </div>
      </>
    );
  const dialog = (
    <ItemsDialog
      open={all}
      onClose={() => setAll(false)}
      title="Changes in this chat"
      description={
        changes && changes.already > 0
          ? `${changes.already} other files were already uncommitted when you opened this chat and are not listed.`
          : "Files that differ from the last commit since you opened this chat. Read only."
      }
      items={items}
      filters={FILTERS}
      note={changes && changes.more > 0 ? `and ${changes.more} more files` : undefined}
    />
  );
  return { key: "changes", label: "Changes", value, sub, body, dialog };
}
