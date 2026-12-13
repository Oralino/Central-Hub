import { useState } from "react";
import type { ChangedFile, ChatRef } from "../chats/api";
import { api } from "../chats/client";
import { LedgerRow } from "../ui";
import { ago, ItemsDialog, splitPath, type PanelItem } from "./chatPanelParts";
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
 * What differs from the last commit in the chat's folder (T-083), as one summary row: lines
 * added and removed and how many files. The row opens the per-file list in a dialog instead of
 * expanding. Counts only what changed since the chat was opened here. Read only.
 */
export function ChatChangesSection({ chat }: { chat: ChatRef }) {
  const changes = useChatPanelData(chat, api.getChatChanges);
  const [open, setOpen] = useState(false);
  const total = changes?.isRepo ? changes.files.length + changes.more : 0;
  const items = (changes?.isRepo ? changes.files : []).map((f) => toItem(f, Date.now()));
  const summary =
    changes && !changes.isRepo ? (
      "Not a repository"
    ) : total === 0 ? (
      "None"
    ) : (
      <>
        <span className="text-success">+{changes?.added ?? 0}</span>{" "}
        <span className="text-danger">-{changes?.removed ?? 0}</span>
      </>
    );
  return (
    <>
      {total > 0 ? (
        <LedgerRow icon="diff" label="Changes" value={summary} onClick={() => setOpen(true)} />
      ) : (
        <LedgerRow icon="diff" label="Changes" value={summary} storageKey="hub.ledger.panel.changes">
          <p className="text-[12px] text-text-muted">
            {changes?.isRepo === false
              ? "This folder is not a git repository, so there is nothing to compare."
              : "Nothing has changed since the last commit in this chat."}
          </p>
        </LedgerRow>
      )}
      <ItemsDialog
        open={open}
        onClose={() => setOpen(false)}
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
    </>
  );
}
