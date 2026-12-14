import { useState } from "react";
import type { ChatRef } from "../chats/api";
import { useLiveChat } from "../chats/liveRuns";
import { Button, Icon, LedgerRow } from "../ui";
import { ago, ItemsDialog, splitPath, WRITERS, type PanelItem } from "./chatPanelParts";

const SHOWN = 3;

/**
 * Files the agent wrote or edited in the open chat since the app opened it (T-083), newest
 * first, each once: the three newest listed and "Show all" for the rest. Built from the tool
 * steps of the live run, so a chat opened from history starts empty.
 */
export function ChatOutputsSection({ chat }: { chat: ChatRef }) {
  const steps = useLiveChat(chat).steps ?? [];
  const [all, setAll] = useState(false);
  const now = Date.now();
  const seen = new Set<string>();
  const files: { path: string; created: boolean; at: number }[] = [];
  for (let i = steps.length - 1; i >= 0; i--) {
    const s = steps[i];
    if (!WRITERS.has(s.tool) || !s.detail || seen.has(s.detail)) continue;
    seen.add(s.detail);
    files.push({ path: s.detail, created: s.tool === "Write", at: s.at });
  }
  const items: PanelItem[] = files.map((f) => {
    const { dir, name } = splitPath(f.path);
    return {
      key: f.path,
      dot: f.created ? "bg-success" : "bg-warning",
      dotLabel: f.created ? "created" : "edited",
      title: name,
      sub: dir,
      right: <span className="text-text-muted">{ago(f.at, now)}</span>,
    };
  });
  return (
    <LedgerRow
      icon="file"
      label="Outputs"
      storageKey="hub.ledger.panel.outputs"
      value={files.length === 0 ? "None" : `${files.length} ${files.length === 1 ? "file" : "files"}`}
    >
      {files.length === 0 ? (
        <p className="text-[12px] text-text-muted">Files the agent writes or edits in this chat show here.</p>
      ) : (
        <>
          <ul className="flex flex-col gap-1.5">
            {files.slice(0, SHOWN).map((f) => (
              <li key={f.path} className="flex items-center gap-2 text-[12px]" title={f.path}>
                <span
                  aria-hidden="true"
                  className={`size-1.5 shrink-0 rounded-full ${f.created ? "bg-success" : "bg-warning"}`}
                />
                <span className="min-w-0 flex-1 truncate font-mono text-text">{splitPath(f.path).name}</span>
                <span className="shrink-0 text-text-muted">{f.created ? "created" : "edited"}</span>
              </li>
            ))}
          </ul>
          {files.length > SHOWN && (
            <div className="-ml-2">
              <Button variant="ghost" size="sm" onClick={() => setAll(true)}>
                Show all {files.length}
                <Icon name="chev-r" size={12} />
              </Button>
            </div>
          )}
        </>
      )}
      <ItemsDialog
        open={all}
        onClose={() => setAll(false)}
        title="Outputs"
        description="Files the agent wrote or edited in this chat, newest first"
        items={items}
      />
    </LedgerRow>
  );
}
