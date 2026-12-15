import type { ChatSummary, PlanTask } from "../chats/api";
import type { Job } from "../jobs/api";
import { ChatConnectorsSection } from "./ChatConnectorsSection";
import { ChatTotals } from "./ChatTotalsSection";
import { ChatPlanSection } from "./ChatPlanSection";
import { ChatTeamSection } from "./ChatTeamSection";
import { ChatWorkTiles } from "./ChatWorkTiles";
import { SubagentsRow } from "./SubagentsRow";

/**
 * The open chat's parts below the Context (T-122): Changes, Steps and Outputs as three tiles,
 * then one list of lines: its subagents and background work (T-087, T-055), the job it started
 * (Team, T-084), its plan, what it cost (This chat, T-072) and its connectors (T-074). Where it
 * runs (folder, branch, instruction files) is part of the Context since T-122. Lines that do not
 * apply hide themselves. Each line remembers whether the owner opened it.
 */
export function ChatPanelRows({
  chat,
  tasks,
  job,
  onOpenJob,
  onOpenAgent,
}: {
  chat: ChatSummary;
  /** The chat's task list as the chat shows it (live, or the transcript's while unfinished). */
  tasks: PlanTask[] | null;
  job: Job | undefined;
  onOpenJob: (jobId: string) => void;
  onOpenAgent: (job: Job, agent: Job["agents"][number]) => void;
}) {
  const ref = { tool: chat.tool, id: chat.id };
  return (
    <div className="flex flex-col gap-4">
      {/* Keyed by chat so open dialogs, Stop and error states never carry over to another chat. */}
      <ChatWorkTiles key={`tiles:${chat.tool}:${chat.id}`} chat={ref} />
      <div className="flex flex-col">
        <SubagentsRow key={`subs:${chat.tool}:${chat.id}`} chat={ref} />
        <ChatTeamSection job={job} onOpenJob={onOpenJob} onOpenAgent={onOpenAgent} />
        <ChatPlanSection chat={ref} saved={tasks} />
        <ChatTotals chat={chat} />
        <ChatConnectorsSection chat={chat} />
      </div>
    </div>
  );
}
