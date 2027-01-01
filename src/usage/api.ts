// Contract between the Usage tab and the Rust `usage` module (T-015).
// Mirrors src-tauri/src/usage/model.rs and src-tauri/src/usage/mod.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type UsagePeriod = "today" | "week" | "month" | "all";
export type BillingKind = "plan" | "quota" | "apiBilled" | "local";
export type QuotaStatus = "available" | "notInstalled" | "notSignedIn" | "unavailable";

export interface TokenTotals {
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  totalTokens: number;
}

export interface ApiBilledSummary {
  tokens: TokenTotals;
  costUsd: number;
}

export interface BillingBreakdown {
  plan: TokenTotals;
  quota: TokenTotals;
  local: TokenTotals;
  apiBilled: ApiBilledSummary;
}

export interface ProviderUsageSummary {
  provider: string;
  billing: BillingKind;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  totalTokens: number;
  costUsd: number | null;
}

export interface UsageSummary {
  period: UsagePeriod;
  tokens: TokenTotals;
  apiCostUsd: number;
  byBilling: BillingBreakdown;
  byProvider: ProviderUsageSummary[];
  /** Set when usage history could not be opened and is kept in memory this session. */
  warning: string | null;
}

export interface QuotaPool {
  name: string;
  fiveHourRemainingPct: number | null;
  weeklyRemainingPct: number | null;
  fiveHourResets: string | null;
  weeklyResets: string | null;
  /** "monthly" when the long window is 30 days (Codex's free plan); Grok sends its period's word, or
   * "plan" when it names none (T-230); absent or null means weekly. */
  longWindow?: string | null;
}

/** What the long window is called: "weekly", "monthly", "plan", or Grok's own word for its period. */
export const longWindowName = (pool: Pick<QuotaPool, "longWindow">): string => pool.longWindow || "weekly";

/** The long window in a few letters, where there is no room for the word. */
export const longWindowShort = (pool: Pick<QuotaPool, "longWindow">): string => {
  const name = longWindowName(pool);
  return name === "weekly" ? "wk" : name === "monthly" ? "mo" : name;
};

export const capitalized = (word: string) => word.charAt(0).toUpperCase() + word.slice(1);

export interface ProviderQuota {
  provider: string;
  status: QuotaStatus;
  pools: QuotaPool[];
  message: string | null;
  /** When the reading was taken (ms since epoch); only Claude Code's is a stored reading. */
  asOfMs: number | null;
}

/** What the Usage chart and its rows are split by (T-157). */
export type UsageGroupBy = "provider" | "model" | "chat";

export interface UsageGroup {
  provider: string;
  billing: BillingKind;
  /** The model id, or the chat ("job:<id>" for a build job, "" for neither); "" by provider. */
  key: string;
  /** The chat's or job's title, when it still exists. */
  title: string | null;
  /** USD, only for `apiBilled` groups. */
  costUsd: number | null;
}

/** Tokens of one group in one 15-minute bucket; `startMs` is UTC, `group` an index into `groups`. */
export interface UsagePoint {
  startMs: number;
  group: number;
  inputTokens: number;
  outputTokens: number;
}

export interface UsageSeries {
  groups: UsageGroup[];
  /** Oldest first. */
  points: UsagePoint[];
}

/** Local midnight today, so "Today" follows the PC's clock rather than UTC. */
export function todayStartMs(now = new Date()): number {
  return new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
}

export const getUsageSummary = (period: UsagePeriod) =>
  invoke<UsageSummary>("get_usage_summary", { period, todayStartMs: todayStartMs() });

export const getUsageSeries = (period: UsagePeriod, by: UsageGroupBy) =>
  invoke<UsageSeries>("get_usage_series", { period, todayStartMs: todayStartMs(), by });

/** Plan quotas per provider. Programs run only for the providers in `refresh`, and on the
 * backend's own triggers (startup, an Antigravity run ended, a reset time passed); the rest are
 * the last readings (T-124). The Usage tab refreshes all; every other view asks for none. */
export const getProviderQuotas = (refresh: QuotaRefresh[] = []) =>
  invoke<ProviderQuota[]>("get_provider_quotas", { refresh });
/** Providers whose quota is read by running their CLI (Claude Code's comes from its runs). */
export type QuotaRefresh = "antigravity" | "codex" | "grok";
/** Every provider `getProviderQuotas` can refresh: the Usage tab's set. */
export const ALL_QUOTA_REFRESH: QuotaRefresh[] = ["antigravity", "codex", "grok"];

/** Calls `cb` when the launch-time Claude Code reading lands (src-tauri usage::quota); returns the unlisten. */
export const onClaudeQuotaUpdated = (cb: () => void) => {
  // The browser dev mock has no Tauri runtime: listen() then rejects, and there is nothing to undo.
  const un = listen("claude-quota-updated", cb).catch(() => null);
  return () => void un.then((f) => f?.());
};

/** Runs a tiny Claude Code request for a fresh quota reading (spends a few plan tokens). */
export const checkClaudeQuota = () => invoke<ProviderQuota>("check_claude_quota");

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong. Try again.";
}
