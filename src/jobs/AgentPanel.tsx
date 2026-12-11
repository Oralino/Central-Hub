// The job's agents: who is working on what, with Stop for a running worker. Clicking an agent
// filters the live log to it.
import { Button, ProviderMark, SectionHeader, StatusDot, toProvider } from "../ui";
import { providerMeta, type AgentState, type Task } from "./api";
import { agentStatusDot, isOrchestratorAgent } from "./display";

export function AgentPanel({
  agents,
  tasksById,
  filterAgentId,
  stoppingIds,
  onToggleAgent,
  onClearFilter,
  onStop,
}: {
  agents: AgentState[];
  tasksById: Map<string, Task>;
  filterAgentId: string | null;
  stoppingIds: Set<string>;
  onToggleAgent: (agentId: string) => void;
  onClearFilter: () => void;
  onStop: (agentId: string) => void;
}) {
  return (
    <div className="flex min-h-0 flex-col gap-2.5">
      <SectionHeader
        title="Agents"
        action={
          filterAgentId ? (
            <Button variant="ghost" size="sm" onClick={onClearFilter}>
              Show all
            </Button>
          ) : undefined
        }
      />
      <div className="min-h-0 flex-1 divide-y divide-line overflow-y-auto rounded-lg border border-line bg-surface-card">
        {agents.map((agent) => (
          <AgentRow
            key={agent.id}
            agent={agent}
            currentTask={agent.currentTaskId ? tasksById.get(agent.currentTaskId) : undefined}
            selected={filterAgentId === agent.id}
            stopping={stoppingIds.has(agent.id)}
            onToggle={() => onToggleAgent(agent.id)}
            onStop={() => onStop(agent.id)}
          />
        ))}
      </div>
    </div>
  );
}

function AgentRow({
  agent,
  currentTask,
  selected,
  stopping,
  onToggle,
  onStop,
}: {
  agent: AgentState;
  currentTask?: Task;
  selected: boolean;
  stopping: boolean;
  onToggle: () => void;
  onStop: () => void;
}) {
  const dot = agentStatusDot(agent.status);
  const provider = toProvider(agent.provider);
  const canStop = agent.status === "running" && !isOrchestratorAgent(agent);

  return (
    // The row is not itself a button: the filter toggle and Stop are sibling buttons
    // (a button inside role="button" is invalid for screen readers).
    <div
      onClick={onToggle}
      className={`flex cursor-pointer items-center gap-2.5 px-3 py-2.5 transition-colors ${
        selected ? "bg-surface-raised" : "hover:bg-surface-raised"
      }`}
    >
      {provider ? <ProviderMark provider={provider} /> : <span className="size-6 shrink-0" />}
      <button
        type="button"
        onClick={(e) => {
          e.stopPropagation();
          onToggle();
        }}
        aria-pressed={selected}
        aria-label={`Show only ${agent.role}'s log`}
        className="min-w-0 flex-1 rounded-xs text-left"
      >
        <span className="flex items-center gap-2">
          <span className="truncate text-[13px] font-medium text-text">{agent.role}</span>
          <span className="ml-auto shrink-0">
            <StatusDot status={dot.status} label={dot.label} />
          </span>
        </span>
        <span className="mt-0.5 block truncate text-[12px] text-text-muted">
          {currentTask ? currentTask.title : providerMeta(agent.provider).label}
        </span>
      </button>
      {canStop && (
        <Button
          size="sm"
          variant="danger"
          busy={stopping}
          title={`Stop ${agent.role}`}
          onClick={(e) => {
            e.stopPropagation();
            onStop();
          }}
        >
          {stopping ? "Stopping…" : "Stop"}
        </Button>
      )}
    </div>
  );
}
