// Contract between the Usage tab and the Rust `usage` module (T-015).
// Mirrors src-tauri/src/usage/model.rs and src-tauri/src/usage/mod.rs.
import { invoke } from "@tauri-apps/api/core";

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
}

export interface ProviderQuota {
  provider: string;
  status: QuotaStatus;
  pools: QuotaPool[];
  message: string | null;
  /** When the reading was taken (ms since epoch); only Claude Code's is a stored reading. */
  asOfMs: number | null;
}

export const getUsageSummary = (period: UsagePeriod) => invoke<UsageSummary>("get_usage_summary", { period });

export const getProviderQuotas = () => invoke<ProviderQuota[]>("get_provider_quotas");

/** Runs a tiny Claude Code request for a fresh quota reading (spends a few plan tokens). */
export const checkClaudeQuota = () => invoke<ProviderQuota>("check_claude_quota");

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong. Try again.";
}
