import { type RosterPresetOption } from "../jobs/StartJobDialog";
import { isOrchestratorAgent, type RosterPreset } from "../roster/api";

// Turns a saved roster into what the Start job dialog takes: the Assistant row becomes the
// orchestrator, and a worker row with count N becomes N workers with their own ids.
export function rosterToOption(r: RosterPreset): RosterPresetOption {
  const lead = r.agents.find(isOrchestratorAgent);
  const workers = r.agents
    .filter((a) => !isOrchestratorAgent(a))
    .flatMap((a) =>
      Array.from({ length: Math.max(1, a.count || 1) }, (_, i) => ({
        id: a.count > 1 ? `${a.id}-${i + 1}` : a.id,
        role: a.count > 1 ? `${a.role} #${i + 1}` : a.role,
        provider: a.provider,
        model: a.model,
        effort: a.effort ?? undefined,
        harness: a.harness,
      })),
    );
  return {
    id: r.id,
    name: r.name,
    orchestratorProvider: lead?.provider,
    orchestratorModel: lead?.model,
    orchestratorEffort: lead?.effort ?? undefined,
    workers,
  };
}
