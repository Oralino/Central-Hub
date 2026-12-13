// The chat panel's Team row (T-084): the newest job started from this chat, its progress and one
// line per agent. An agent line opens that agent's live log as a tab of the artifacts panel.
import type { Job } from "../jobs/api";
import { agentStatusDot, isOrchestratorAgent } from "../jobs/display";
import { Button, Icon, LedgerRow, ListRow, Meter, StatusDot } from "../ui";

export function ChatTeamSection({
  job,
  onOpenJob,
  onOpenAgent,
}: {
  job: Job | undefined;
  onOpenJob: (jobId: string) => void;
  /** Shows an agent's live log in the artifacts panel. */
  onOpenAgent: (job: Job, agent: Job["agents"][number]) => void;
}) {
  if (!job) {
    return (
      <LedgerRow icon="roster" label="Team" value="Idle" storageKey="hub.ledger.panel.team">
        <p className="text-[12px] text-text-tertiary">
          No job from this chat yet. Press Start build job and its team shows up here.
        </p>
      </LedgerRow>
    );
  }
  const done = job.tasks.filter((t) => t.status === "done").length;
  // The lead first, then the workers in the order the job lists them.
  const agents = [...job.agents].sort((a, b) => Number(isOrchestratorAgent(b)) - Number(isOrchestratorAgent(a)));
  return (
    <LedgerRow
      icon="roster"
      label="Team"
      value={`${done} of ${job.tasks.length} tasks`}
      autoOpen
      storageKey="hub.ledger.panel.team"
    >
      <div className="flex flex-col gap-3">
        <div className="flex flex-col gap-2">
          <div className="flex items-baseline justify-between gap-2">
            <span className="min-w-0 truncate text-[13px] font-medium text-text" title={job.title}>
              {job.title}
            </span>
            <span className="shrink-0 truncate font-mono text-[11px] text-text-muted" title={job.jobBranch}>
              {job.jobBranch}
            </span>
          </div>
          <Meter value={done} max={Math.max(1, job.tasks.length)} ariaLabel="Tasks done" />
        </div>
        <ul className="flex flex-col">
          {agents.map((agent) => {
            const dot = agentStatusDot(agent.status);
            const task = job.tasks.find((t) => t.id === agent.currentTaskId);
            return (
              <li key={agent.id}>
                <ListRow
                  pointer
                  title="Show its log in the panel"
                  lead={<StatusDot status={dot.status} label={undefined} />}
                  detail={`${agent.role} · ${task?.title ?? "waiting for a task"}`}
                  onClick={() => onOpenAgent(job, agent)}
                >
                  <span className="sr-only">{dot.label}: </span>
                  {agent.model}
                </ListRow>
              </li>
            );
          })}
        </ul>
        <div>
          <Button variant="ghost" size="sm" onClick={() => onOpenJob(job.id)}>
            Open in Jobs
            <Icon name="chev-r" size={12} />
          </Button>
        </div>
      </div>
    </LedgerRow>
  );
}
