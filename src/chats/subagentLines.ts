import type { BackgroundTask, Subagent } from "./api";

/** One line of the Activity panel's Subagents row: a subagent the main agent spawned, or a
 * command it left running in the background. */
export interface SubagentLine {
  id: string;
  kind: "agent" | "command";
  description: string;
  state: Subagent["status"];
  startedMs: number;
  /** Claude Code's agent type ("Explore") or Antigravity's model; empty when unknown. */
  agentType: string;
  activity: string;
  /** The background task behind this line, when the CLI lists one: it carries Stop and the output. */
  task: BackgroundTask | null;
}

/**
 * Joins the two lists the live run keeps (T-122): the subagents from the main agent's spawn calls
 * (T-087) and the background tasks Claude Code reports (T-055), which hold background subagents
 * as well as commands. A background subagent appears in both, so a task is matched to the first
 * unclaimed background subagent with the same description and shown once, with the task's Stop.
 * Tasks with no match (a subagent from an earlier reply, or a command) get their own line.
 * Limit: the CLI's task list carries no id shared with the spawn call, so two background
 * subagents with the same description are paired in list order.
 */
export function joinSubagentLines(subs: Subagent[], tasks: BackgroundTask[]): SubagentLine[] {
  const claimed = new Set<string>();
  const lines: SubagentLine[] = subs.map((s) => {
    const task = s.background
      ? (tasks.find((t) => t.kind === "local_agent" && !claimed.has(t.id) && t.description === s.description) ?? null)
      : null;
    if (task) claimed.add(task.id);
    return {
      id: s.id,
      kind: "agent",
      description: s.description,
      // A listed task is still running, even when the spawn call already returned; a failure wins.
      state: task && s.status !== "failed" ? "running" : s.status,
      startedMs: s.startedMs || task?.startedMs || 0,
      agentType: s.agentType,
      activity: s.activity,
      task,
    };
  });
  for (const t of tasks) {
    if (claimed.has(t.id)) continue;
    lines.push({
      id: `task:${t.id}`,
      kind: t.kind === "local_agent" ? "agent" : "command",
      description: t.description,
      state: "running",
      startedMs: t.startedMs,
      agentType: "",
      activity: "",
      task: t,
    });
  }
  return lines;
}

/** Still spawning or working. */
export const isLiveLine = (l: SubagentLine) => l.state === "spawning" || l.state === "running";
