// Whether the plan behind the new chat's picked model is used up (T-165), for Home's sentence. Called by
// ChatView with the quotas it already reads; local and API models have no plan, so they are never paused.
import type { ChatTool, LocalSourceId } from "../chats/api";
import { poolForTarget } from "../chats/quotaHelper";
import type { ProviderQuota } from "../usage/api";
import { moment, planLimits, windowsOf } from "../usage/pace";
import type { PausedPlan } from "./HomeOverview";

const NAME: Partial<Record<ChatTool, string>> = {
  claudeCode: "Claude Code",
  codex: "Codex",
  antigravity: "Antigravity",
  grok: "Grok",
};

export function pausedPlan(
  quotas: ProviderQuota[],
  tool: ChatTool,
  model: string,
  source: LocalSourceId | null,
  now = Date.now(),
): PausedPlan | null {
  const hit = poolForTarget(quotas, tool, model, source);
  const quota = hit && quotas.find((q) => q.pools.includes(hit.pool));
  if (!hit || !quota) return null;
  const [limit] = planLimits([{ ...quota, pools: [hit.pool] }]);
  // A window whose reset has passed is open again, even if the reading is older.
  const full = limit ? windowsOf(limit).filter((w) => w.used >= 100 && (w.resetMs === null || w.resetMs > now)) : [];
  if (full.length === 0) return null;
  const resets = full.map((w) => w.resetMs);
  const last = resets.includes(null) ? null : Math.max(...resets.map(Number));
  const name = NAME[tool] ?? hit.poolName;
  return {
    name: tool === "antigravity" ? `${name} (${hit.poolName})` : name,
    until: last === null ? null : moment(last, now),
  };
}
