// Helpers for mapping chat targets to provider quota pools and picking fallback models (T-046).
import type { ChatTool, Effort, LocalSourceId, ModelCatalog, ModelFamily, SwitchTarget } from "./api";
import { longWindowName, type ProviderQuota, type QuotaPool } from "../usage/api";

const QUOTA_ERROR_RE = /usage limit|rate.?limit|too many requests|\b429\b|resource_exhausted|quota|5-hour limit/i;

export interface TargetQuotaInfo {
  poolName: string;
  windowLabel: string;
  remainingPct: number;
  resetsAt: string | null;
}

export interface FallbackPick {
  target: SwitchTarget;
  label: string;
  remainingPct: number;
}

/** True when a run error looks like a plan quota or rate-limit failure. */
export function isQuotaError(text: string): boolean {
  return QUOTA_ERROR_RE.test(text);
}

function pickPoolWindow(poolName: string, pool: QuotaPool | undefined): TargetQuotaInfo | null {
  if (!pool) return null;
  const h5 = pool.fiveHourRemainingPct;
  const wk = pool.weeklyRemainingPct;
  if (h5 !== null && wk !== null) {
    if (wk < h5) {
      return { poolName, windowLabel: `${longWindowName(pool)} limit`, remainingPct: wk, resetsAt: pool.weeklyResets };
    }
    return { poolName, windowLabel: "5-hour limit", remainingPct: h5, resetsAt: pool.fiveHourResets };
  }
  if (h5 !== null) {
    return { poolName, windowLabel: "5-hour limit", remainingPct: h5, resetsAt: pool.fiveHourResets };
  }
  if (wk !== null) {
    return { poolName, windowLabel: `${longWindowName(pool)} limit`, remainingPct: wk, resetsAt: pool.weeklyResets };
  }
  return null;
}

function isClaudeOrGptModel(modelId: string): boolean {
  const lower = modelId.toLowerCase();
  return lower.startsWith("claude") || lower.includes("gpt");
}

/**
 * The plan pool a chat target runs on, with its display name; null for local/API models (source set)
 * and for tools with no plan quota. Used by quotaForTarget and by the chat box's usage chip, so the
 * chip follows the model picked (Claude Code, Codex plan, Antigravity Gemini, Antigravity Claude / GPT).
 */
export function poolForTarget(
  quotas: ProviderQuota[],
  tool: ChatTool,
  modelId: string,
  source: LocalSourceId | null,
): { poolName: string; pool: QuotaPool } | null {
  if (source !== null) return null;
  if (tool === "claudeCode") {
    const prov = quotas.find(
      (q) => q.status === "available" && (q.provider === "claude_code" || q.provider === "claudeCode"),
    );
    const pool = prov?.pools.find((p) => p.name === "Claude" || p.name === "Claude Code") ?? prov?.pools[0];
    return pool ? { poolName: "Claude", pool } : null;
  }
  if (tool === "codex") {
    const prov = quotas.find((q) => q.status === "available" && q.provider === "codex");
    const pool = prov?.pools.find((p) => p.name === "Codex") ?? prov?.pools[0];
    return pool ? { poolName: "Codex", pool } : null;
  }
  if (tool === "grok") {
    const prov = quotas.find((q) => q.status === "available" && q.provider === "grok");
    const pool = prov?.pools[0];
    return pool ? { poolName: "Grok", pool } : null;
  }
  if (tool === "antigravity") {
    const prov = quotas.find((q) => q.status === "available" && q.provider === "antigravity");
    if (!prov) return null;
    if (isClaudeOrGptModel(modelId)) {
      const pool = prov.pools.find((p) => {
        const n = p.name.toLowerCase();
        return n === "claude / gpt" || n === "claude/gpt pool" || n.includes("claude");
      });
      return pool ? { poolName: "Claude / GPT", pool } : null;
    }
    const pool = prov.pools.find((p) => {
      const n = p.name.toLowerCase();
      return n === "gemini" || n === "gemini pool" || n.includes("gemini");
    });
    return pool ? { poolName: "Gemini", pool } : null;
  }
  return null;
}

/** Quota pool and tightest remaining window for a chat target; null for local/API models. */
export function quotaForTarget(
  quotas: ProviderQuota[],
  tool: ChatTool,
  modelId: string,
  source: LocalSourceId | null,
): TargetQuotaInfo | null {
  const hit = poolForTarget(quotas, tool, modelId, source);
  return hit ? pickPoolWindow(hit.poolName, hit.pool) : null;
}

function defaultEffort(f: ModelFamily): Effort | null {
  if (f.efforts.length === 0) return null;
  return f.efforts.includes("medium") ? "medium" : f.efforts[0];
}

/** Picks the available plan/quota pool with the most remaining quota, excluding `currentPool`. */
export function pickBestFallback(
  quotas: ProviderQuota[],
  catalog: ModelCatalog | null,
  currentPool: string | null,
): FallbackPick | null {
  if (!catalog) return null;
  const candidates: { poolName: string; remainingPct: number; target: SwitchTarget; label: string }[] = [];

  if (catalog.claudeInstalled && catalog.claude.length > 0 && currentPool !== "Claude") {
    const model =
      catalog.claude.find((m) => m.id === "opus") ?? catalog.claude.find((m) => m.id === "sonnet") ?? catalog.claude[0];
    const q = quotaForTarget(quotas, "claudeCode", model.id, null);
    if (q && q.remainingPct > 0) {
      candidates.push({
        poolName: q.poolName,
        remainingPct: q.remainingPct,
        target: { tool: "claudeCode", model: model.id, effort: defaultEffort(model), source: null, engine: null },
        label: model.label,
      });
    }
  }

  if (!catalog.codexError && catalog.codex.length > 0 && currentPool !== "Codex") {
    const model = catalog.codex[0];
    const q = quotaForTarget(quotas, "codex", model.id, null);
    if (q && q.remainingPct > 0) {
      candidates.push({
        poolName: q.poolName,
        remainingPct: q.remainingPct,
        target: { tool: "codex", model: model.id, effort: defaultEffort(model), source: null, engine: null },
        label: `${model.label} (Codex)`,
      });
    }
  }

  if (!catalog.grokError && catalog.grok.length > 0 && currentPool !== "Grok") {
    const model = catalog.grok[0];
    const q = quotaForTarget(quotas, "grok", model.id, null);
    if (q && q.remainingPct > 0) {
      candidates.push({
        poolName: q.poolName,
        remainingPct: q.remainingPct,
        target: { tool: "grok", model: model.id, effort: defaultEffort(model), source: null, engine: null },
        label: `${model.label} (Grok)`,
      });
    }
  }

  if (!catalog.antigravityError && catalog.antigravity.length > 0) {
    const geminiModels = catalog.antigravity.filter((m) => !isClaudeOrGptModel(m.id));
    if (geminiModels.length > 0 && currentPool !== "Gemini") {
      const model = geminiModels[0];
      const q = quotaForTarget(quotas, "antigravity", model.id, null);
      if (q && q.remainingPct > 0) {
        candidates.push({
          poolName: q.poolName,
          remainingPct: q.remainingPct,
          target: { tool: "antigravity", model: model.id, effort: defaultEffort(model), source: null, engine: null },
          label: model.label,
        });
      }
    }

    const claudeGptModels = catalog.antigravity.filter((m) => isClaudeOrGptModel(m.id));
    if (claudeGptModels.length > 0 && currentPool !== "Claude / GPT") {
      const model = claudeGptModels[0];
      const q = quotaForTarget(quotas, "antigravity", model.id, null);
      if (q && q.remainingPct > 0) {
        candidates.push({
          poolName: q.poolName,
          remainingPct: q.remainingPct,
          target: { tool: "antigravity", model: model.id, effort: defaultEffort(model), source: null, engine: null },
          label: `${model.label} (Antigravity)`,
        });
      }
    }
  }

  candidates.sort((a, b) => b.remainingPct - a.remainingPct);
  const best = candidates[0];
  return best ? { target: best.target, label: best.label, remainingPct: best.remainingPct } : null;
}
