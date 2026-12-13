// Agent log artifact (T-084): one build-job agent's live log, read only. It shows the lines the
// agent has written since the app opened, from the log the Jobs screen keeps in memory (an
// older run is not shown). Stop and the job's other controls stay in Jobs.
import { useEffect, useRef } from "react";
import { agentStatusDot } from "../jobs/display";
import { useAgentLog, usePublishedAgent } from "../jobs/logStore";
import { StatusDot } from "../ui";
import type { BodyProps } from "./ArtifactPanel";
import type { ArtifactSpec } from "./store";

type LogSpec = Extract<ArtifactSpec, { kind: "agentlog" }>;

export default function AgentLogArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as LogSpec;
  const entries = useAgentLog(spec.jobId, spec.agentId);
  const { job, agent } = usePublishedAgent(spec.jobId, spec.agentId);
  const box = useRef<HTMLDivElement>(null);
  // Stay at the end of the log unless the owner scrolled up to read.
  const pinned = useRef(true);
  const lastId = entries[entries.length - 1]?.id;
  useEffect(() => {
    const el = box.current;
    if (el && pinned.current) el.scrollTop = el.scrollHeight;
  }, [lastId]);
  const dot = agent ? agentStatusDot(agent.status) : null;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-11 shrink-0 items-center gap-2 border-b border-line px-4 text-[12px] text-text-muted">
        <span className="min-w-0 flex-1 truncate text-text-secondary" title={job?.title}>
          {spec.title}
          {agent && <span className="text-text-muted"> · {agent.role}</span>}
          {job && <span className="text-text-muted"> · {job.title}</span>}
        </span>
        {dot && <StatusDot status={dot.status} label={dot.label} />}
      </div>
      <div
        ref={box}
        aria-live="polite"
        onScroll={(e) => {
          const el = e.currentTarget;
          pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
        }}
        className="min-h-0 flex-1 space-y-1 overflow-y-auto px-4 py-3 font-mono text-[12px] leading-[1.65]"
      >
        {entries.length === 0 ? (
          <div className="text-text-muted">No log lines from this agent since the app opened.</div>
        ) : (
          entries.map((entry) => (
            <div key={entry.id} className="flex gap-2.5">
              <span className="shrink-0 text-text-muted tabular-nums">{entry.ts}</span>
              <span
                className={`break-all ${entry.textClass === "text-danger" ? "text-danger" : "text-text-secondary"}`}
              >
                {entry.text}
              </span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
