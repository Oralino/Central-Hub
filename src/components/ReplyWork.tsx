// The work a reply started (T-149): its hub subagents and its finished task list, drawn inside that
// reply so they scroll up with it. Full cards while something is running or still waits for the
// owner; once all is done, one line that opens. Rendered by ReplyView in ChatView.
import { useState, type ReactNode } from "react";
import type { ChatRef, Subagent } from "../chats/api";
import type { PastTasks } from "../chats/liveRuns";
import { Button, Icon } from "../ui";
import { TaskRows } from "./ChatTasks";
import { SubagentCards } from "./SubagentCards";
import { isLive, needsOwner, subagentsLine } from "./SubagentParts";

export function ReplyWork({ chat, subs, taskLists }: { chat: ChatRef; subs: Subagent[]; taskLists: PastTasks[] }) {
  const live = subs.some(isLive);
  // A writer with changes to merge keeps its card, so "Merge into chat" is never folded away.
  const waiting = live ? subs : subs.filter(needsOwner);
  const finished = live ? [] : subs.filter((s) => !needsOwner(s));
  return (
    <>
      {waiting.length > 0 && <SubagentCards chat={chat} subs={waiting} />}
      {finished.length > 0 && (
        <FoldLine label={subagentsLine(finished)} ok={finished.every((s) => s.status === "done")}>
          <SubagentCards chat={chat} subs={finished} />
        </FoldLine>
      )}
      {taskLists.map(({ atMs, tasks }) => (
        <FoldLine key={atMs} label={`Tasks · ${tasks.length} of ${tasks.length} done`} ok>
          <TaskRows tasks={tasks} />
        </FoldLine>
      ))}
    </>
  );
}

/** "✓ 3 subagents done ›": one finished group, closed until clicked. */
function FoldLine({ label, ok, children }: { label: string; ok: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="flex flex-col items-start gap-2">
      <Button variant="ghost" size="sm" aria-expanded={open} onClick={() => setOpen((o) => !o)}>
        <span className="flex items-center gap-2">
          <Icon name={ok ? "check" : "jobs"} size={14} className={ok ? "text-success" : "text-text-muted"} />
          <span className="text-[12px] text-text-muted tabular-nums">{label}</span>
          <Icon name={open ? "chev-d" : "chev-r"} size={13} className="text-text-muted" />
        </span>
      </Button>
      {open && <div className="flex w-full flex-col gap-2">{children}</div>}
    </div>
  );
}
