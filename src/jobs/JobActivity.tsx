// A job's activity tab (T-161): the agent timeline above the live output box, linked by an
// optional agent filter. Rendered by JobsView; grows the log box into the window's spare height.
import { useEffect, useMemo, useRef, useState } from "react";
import { useFillHeight } from "../lib/useFillHeight";
import { SectionHeader } from "../ui";
import type { Job } from "./api";
import { isJobActive, isOrchestratorAgent } from "./display";
import { JobTimeline } from "./JobTimeline";
import { LiveLog, type LogEntry } from "./LiveLog";

const MIN_LOG_HEIGHT = 260;

export function JobActivity({
  job,
  logs,
  nowMs,
  visible,
}: {
  job: Job;
  logs: LogEntry[];
  nowMs: number;
  visible: boolean;
}) {
  const [agentId, setAgentId] = useState<string | null>(null);
  const logWrapRef = useRef<HTMLDivElement>(null);

  const activeAgent = agentId ? (job.agents.find((a) => a.id === agentId) ?? null) : null;
  const activeAgentId = activeAgent?.id ?? null;

  useEffect(() => {
    if (agentId !== null && !activeAgent) setAgentId(null);
  }, [agentId, activeAgent]);

  const filteredLogs = useMemo(() => {
    if (!activeAgent) return logs;
    if (isOrchestratorAgent(activeAgent)) return logs.filter((l) => isOrchestratorAgent({ id: l.agentId }));
    return logs.filter((l) => l.agentId === activeAgent.id);
  }, [logs, activeAgent]);

  const roleName = activeAgent ? (isOrchestratorAgent(activeAgent) ? "Lead" : activeAgent.role) : null;
  const logTitle = roleName ? `Output of ${roleName}` : "Output of everyone";
  const logHeight = useFillHeight(logWrapRef, visible, MIN_LOG_HEIGHT);

  return (
    <div className="flex flex-col gap-7">
      <JobTimeline job={job} nowMs={nowMs} agentId={activeAgentId} onAgent={setAgentId} />
      <section className="flex flex-col gap-3" aria-label={logTitle}>
        <SectionHeader title={logTitle} />
        <div ref={logWrapRef} style={{ height: logHeight }} className="flex flex-col">
          <LiveLog
            entries={filteredLogs}
            showAgent={activeAgentId === null}
            label={logTitle}
            visible={visible}
            ended={!isJobActive(job)}
            className="min-h-0 flex-1"
          />
        </div>
      </section>
    </div>
  );
}
