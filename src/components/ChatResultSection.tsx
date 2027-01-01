import { useState } from "react";
import type { ChatRef } from "../chats/api";
import { api } from "../chats/client";
import { useLiveChat } from "../chats/liveRuns";
import { FILE_ICON, fileKind, openArtifact, openFile, toRelative } from "../artifacts/store";
import { Button, Icon, ListRow, PanelBlock, PanelBox } from "../ui";
import { otherOutputs, splitPath } from "./chatResult";
import { useChatPanelData } from "./useChatPanelData";

/** Files listed before "Show all". */
const SHOWN = 5;

const STATUS: Record<string, { letter: string; cls: string; word: string }> = {
  M: { letter: "M", cls: "text-warning", word: "Changed" },
  A: { letter: "A", cls: "text-success", word: "Added" },
  "?": { letter: "A", cls: "text-success", word: "New" },
  D: { letter: "D", cls: "text-danger", word: "Deleted" },
  R: { letter: "R", cls: "text-text-muted", word: "Renamed" },
};

const Lines = ({ added, removed }: { added: number; removed: number }) => (
  <span className="shrink-0 font-mono text-[11px] tabular-nums">
    {added > 0 && <span className="text-success">+{added}</span>}
    {added > 0 && removed > 0 && " "}
    {removed > 0 && <span className="text-danger">−{removed}</span>}
  </span>
);

/**
 * Overview's Result box (T-083, T-151): what differs from the last commit since the chat was opened here,
 * file by file, then files the agent wrote that git doesn't list (outside the repository, or with no
 * repository at all). "Review changes" and a changed file open in Changes; the others open in Files.
 */
export function ChatResultSection({ chat, folder }: { chat: ChatRef; folder: string | null }) {
  const changes = useChatPanelData(chat, api.getChatChanges);
  const steps = useLiveChat(chat).steps;
  const [all, setAll] = useState(false);
  const files = changes?.isRepo ? changes.files : [];
  const total = files.length + (changes?.isRepo ? changes.more : 0);
  const outputs = otherOutputs(
    steps ?? [],
    files.map((f) => f.path),
  );
  const count = total + outputs.length;
  const shownFiles = all ? files : files.slice(0, SHOWN);
  const shownOutputs = all ? outputs : outputs.slice(0, Math.max(0, SHOWN - shownFiles.length));
  const hidden = files.length + outputs.length - shownFiles.length - shownOutputs.length;

  return (
    <PanelBox
      title="Result"
      storageKey="hub.overview.folded.result"
      meta={count === 0 ? "None yet" : `${count} ${count === 1 ? "file" : "files"}`}
    >
      <PanelBlock>
        {count === 0 && (
          <p className="text-[12px] text-text-muted">
            {changes && changes.already > 0
              ? `Nothing has changed since you opened this chat. ${changes.already} ${changes.already === 1 ? "file was" : "files were"} already uncommitted.`
              : "Files this chat writes or changes appear here."}
          </p>
        )}
        {total > 0 && folder && (
          <div className="-mx-2">
            <ListRow
              pointer
              title="Show every uncommitted change"
              lead={<Icon name="diff" size={14} className="text-text-muted" />}
              trail={
                <>
                  <Lines added={changes?.added ?? 0} removed={changes?.removed ?? 0} />
                  <Icon name="chev-r" size={12} className="text-text-muted" />
                </>
              }
              onClick={() => openArtifact({ kind: "diff", root: folder })}
            >
              Review changes
            </ListRow>
          </div>
        )}
        {count > 0 && (
          <ul className="-mx-2 flex flex-col">
            {shownFiles.map((f) => {
              const st = STATUS[f.status] ?? STATUS.M;
              return (
                <li key={f.path}>
                  <ListRow
                    pointer
                    title={f.path}
                    lead={
                      <span className={`w-3.5 text-center font-mono text-[11px] ${st.cls}`}>
                        <span aria-hidden="true">{st.letter}</span>
                        <span className="sr-only">{st.word}: </span>
                      </span>
                    }
                    trail={f.added !== null && f.removed !== null && <Lines added={f.added} removed={f.removed} />}
                    onClick={() => folder && openArtifact({ kind: "diff", root: folder, path: f.path })}
                  >
                    <span className="font-mono text-[12px]">{splitPath(f.path).name}</span>
                  </ListRow>
                </li>
              );
            })}
            {shownOutputs.map((o) => {
              const rel = folder ? toRelative(folder, o.path) : null;
              const lead = <Icon name={FILE_ICON[fileKind(o.path)]} size={14} className="text-text-muted" />;
              const word = <span className="text-[12px] text-text-muted">{o.created ? "Written" : "Edited"}</span>;
              const name = <span className="truncate font-mono text-[12px]">{splitPath(o.path).name}</span>;
              return (
                <li key={o.path}>
                  {rel && folder ? (
                    <ListRow pointer title={o.path} lead={lead} trail={word} onClick={() => openFile(folder, rel)}>
                      {name}
                    </ListRow>
                  ) : (
                    // Outside the chat's folder the panel can't open it, so it is only named.
                    <div
                      className="flex h-7 items-center gap-2 px-2.5 text-[12px] text-text-secondary"
                      title={`${o.path} (outside this chat's folder)`}
                    >
                      {lead}
                      <span className="flex min-w-0 flex-1">{name}</span>
                      {word}
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
        )}
        {(hidden > 0 || all) && files.length + outputs.length > SHOWN && (
          <div className="-ml-2.75">
            <Button variant="ghost" size="sm" aria-expanded={all} onClick={() => setAll(!all)}>
              {all ? "Show fewer" : `Show ${hidden} more`}
            </Button>
          </div>
        )}
        {all && changes?.isRepo && changes.more > 0 && (
          <p className="text-[12px] text-text-muted">and {changes.more} more in Changes.</p>
        )}
      </PanelBlock>
    </PanelBox>
  );
}
