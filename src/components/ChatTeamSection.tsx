// Overview's Team box (T-084, T-144, T-151): the chat's team with the tokens it has used, the model
// that leads, one row per member the chat gave work to (T-156), and the newest build job started from this chat with
// one line per agent. A line opens that subagent's or agent's tab in the artifacts panel.
import { chatKey, type ChatRef } from "../chats/api";
import { useChatTeam } from "../chats/chatTeam";
import { providerMeta, type Job } from "../jobs/api";
import { agentStatusDot, isOrchestratorAgent } from "../jobs/display";
import { formatTokens } from "../lib/format";
import type { RosterPreset } from "../roster/api";
import { NO_TEAM } from "../roster/team";
import { Button, Icon, ListRow, MascotAvatar, Meter, PanelBlock, PanelBox, StatusDot, creatureFor } from "../ui";
import { SubagentList, subagentSummary, useChatSubagents } from "./SubagentList";
import { isLive } from "./SubagentParts";

/** The teams a chat can use, as App reads them. The first one is the default. */
export interface ChatTeams {
  teams: RosterPreset[];
  chatsOn: boolean;
  /** The model this chat runs on. */
  leadName: string | null;
  onEdit: () => void;
}

export function ChatTeamSection({
  chat,
  teams,
  job,
  onOpenJob,
  onOpenAgent,
}: {
  chat: ChatRef;
  teams: ChatTeams;
  job: Job | undefined;
  onOpenJob: (jobId: string) => void;
  /** Shows an agent's live log in the artifacts panel. */
  onOpenAgent: (job: Job, agent: Job["agents"][number]) => void;
}) {
  const status = useChatTeam(chat);
  const subs = useChatSubagents(chat);
  const working = subs.some(isLive);
  const jobDone = job?.tasks.filter((t) => t.status === "done").length ?? 0;
  // A Hub chat runs without tools, so it has no team to hand work to.
  const off = !teams.chatsOn || status?.team === NO_TEAM || chat.tool === "hub";
  const team = off ? null : (teams.teams.find((t) => t.id === status?.team) ?? teams.teams[0] ?? null);
  const value =
    subagentSummary(subs) ||
    (job ? `${jobDone} of ${job.tasks.length} tasks` : team ? "No work yet" : status || !teams.chatsOn ? "None" : "");
  const budget = team && status && status.usedTokens > 0;
  return (
    <PanelBox
      title="Team"
      storageKey="hub.overview.folded.team"
      meta={
        <>
          {working && <StatusDot status="running" />}
          <span className="truncate">{value}</span>
        </>
      }
    >
      <PanelBlock>
        <div className="flex items-center justify-between gap-2">
          <span className="flex min-w-0 flex-col">
            <span className="truncate text-text">
              {team ? team.name : teams.chatsOn ? "No team in this chat" : "Chats don't use your team right now"}
            </span>
            {team && teams.leadName && (
              <span className="truncate text-[11px] text-text-muted">Led by {teams.leadName}</span>
            )}
          </span>
          <Button variant="ghost" size="sm" aria-label="Edit teams in the Roster" onClick={teams.onEdit}>
            Edit
          </Button>
        </div>
        {subs.length === 0 && !job && team && (
          <p className="text-[12px] text-text-muted">Nobody has been given work in this chat yet.</p>
        )}
      </PanelBlock>
      {(budget || subs.length > 0) && (
        <PanelBlock>
          {budget && (
            <Meter
              label="Budget"
              value={Math.min(status.usedTokens, status.limitTokens)}
              max={status.limitTokens}
              warnAt={75}
              dangerAt={90}
              format={() =>
                `${formatTokens(status.usedTokens)} / ${formatTokens(status.limitTokens)} tok${
                  status.usedTokens >= status.limitTokens * 0.9 ? " · used up" : ""
                }`
              }
            />
          )}
          {subs.length > 0 && <SubagentList key={chatKey(chat)} chat={chat} subs={subs} />}
        </PanelBlock>
      )}
      {job && <JobTeam job={job} done={jobDone} onOpenJob={onOpenJob} onOpenAgent={onOpenAgent} />}
    </PanelBox>
  );
}

/** The build job started from this chat: its progress and its agents. */
function JobTeam({
  job,
  done,
  onOpenJob,
  onOpenAgent,
}: {
  job: Job;
  done: number;
  onOpenJob: (jobId: string) => void;
  onOpenAgent: (job: Job, agent: Job["agents"][number]) => void;
}) {
  // The lead first, then the workers in the order the job lists them.
  const agents = [...job.agents].sort((a, b) => Number(isOrchestratorAgent(b)) - Number(isOrchestratorAgent(a)));
  return (
    <PanelBlock>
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
                lead={
                  <span className="flex items-center gap-2">
                    <StatusDot status={dot.status} label={undefined} />
                    <MascotAvatar
                      creature={creatureFor(agent.provider, agent.model)}
                      provider={agent.provider}
                      status={dot.status}
                      label={`${providerMeta(agent.provider).label}, ${dot.label}`}
                    />
                  </span>
                }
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
    </PanelBlock>
  );
}
