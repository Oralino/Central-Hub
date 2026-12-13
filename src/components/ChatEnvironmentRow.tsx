import type { ChatRef } from "../chats/api";
import { api } from "../chats/client";
import { Icon, LedgerRow } from "../ui";
import { useChatPanelData } from "./useChatPanelData";

/**
 * Where the open chat runs (T-083): its folder, git branch and which instruction files the
 * folder has. Read only. Renders nothing until the folder is known, and for a chat with no folder.
 */
export function ChatEnvironmentRow({ chat }: { chat: ChatRef }) {
  const env = useChatPanelData(chat, api.getChatEnvironment);
  if (!env || !env.folder) return null;
  const name = env.folder.split(/[\\/]/).filter(Boolean).pop() ?? env.folder;
  return (
    <LedgerRow icon="folder" label="Environment" value={name} storageKey="hub.ledger.panel.environment">
      <p className="truncate font-mono text-[12px] text-text-secondary" title={env.folder}>
        {env.folder}
      </p>
      {!env.folderExists && (
        <p className="flex items-center gap-2 text-[12px] text-warning">
          <Icon name="alert" size={14} className="shrink-0" />
          This folder is no longer on disk.
        </p>
      )}
      {env.isRepo && env.branch ? (
        <p className="flex items-center gap-2 text-[12px] text-text-secondary" title={env.branch}>
          <Icon name="branch" size={14} className="shrink-0 text-text-muted" />
          <span className="min-w-0 truncate font-mono">{env.branch}</span>
        </p>
      ) : (
        env.folderExists && (
          <p className="flex items-center gap-2 text-[12px] text-text-secondary">
            <Icon name="branch" size={14} className="shrink-0 text-text-muted" />
            Not a git repository
          </p>
        )
      )}
      {env.instructions.length > 0 && (
        <ul className="flex flex-wrap gap-x-3 gap-y-1 text-[12px] text-text-secondary" aria-label="Instruction files">
          {env.instructions.map((f) => (
            <li key={f.name} className="inline-flex items-center gap-1.5">
              <span
                aria-hidden="true"
                className={`size-1.5 rounded-full ${f.found ? "bg-success" : "border border-text-muted"}`}
              />
              {f.name.replace(/\.md$/i, "")}
              <span className="sr-only">{f.found ? " found" : " not found"}</span>
            </li>
          ))}
        </ul>
      )}
    </LedgerRow>
  );
}
