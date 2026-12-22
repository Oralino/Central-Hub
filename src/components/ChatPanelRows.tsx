import type { ChatSummary, PlanTask } from "../chats/api";
import type { Job } from "../jobs/api";
import { BackgroundTasksRow } from "./BackgroundTasksRow";
import { ChatChangesSection } from "./ChatChangesSection";
import { ChatConnectorsSection } from "./ChatConnectorsSection";
import { ChatEnvironmentRow } from "./ChatEnvironmentRow";
import { ChatTotals } from "./ChatTotalsSection";
import { ChatRulesRow } from "./ChatRulesRow";
import { ChatOutputsSection } from "./ChatOutputsSection";
import { ChatPlanSection } from "./ChatPlanSection";
import { ChatStepsSection } from "./ChatStepsSection";
import { ChatTeamSection } from "./ChatTeamSection";
import { SubagentsRow } from "./SubagentsRow";

/**
 * The open chat's rows below the Context card, as lines of one list (T-080): what it is doing
 * (Steps, T-083 with T-072's live line), its subagents (T-087), what it left running (Background tasks, T-073), its plan, the files it wrote and what changed (T-083),
 * what it cost (This chat, T-072), where it runs (Environment, T-083), the rules it follows (Rules, T-133), its connectors (T-074) and the job it started
 * (Team, T-084). Each line remembers whether the owner opened it.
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
    <div className="flex flex-col">
      <ChatStepsSection chat={ref} />
      <SubagentsRow chat={ref} />
      <BackgroundTasksRow chat={ref} />
      <ChatPlanSection chat={ref} saved={tasks} />
      <ChatChangesSection chat={ref} />
      <ChatOutputsSection chat={ref} />
      <ChatTotals chat={chat} />
      <ChatEnvironmentRow chat={ref} />
      <ChatRulesRow chat={ref} />
      <ChatConnectorsSection chat={chat} />
      <ChatTeamSection job={job} onOpenJob={onOpenJob} onOpenAgent={onOpenAgent} />
    </div>
  );
}
