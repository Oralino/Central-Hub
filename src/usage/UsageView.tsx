// Usage tab (T-015): token totals, API-billed spend, account quota meters, and
// per-provider horizontal bars. Plan, quota, local, and API-billed usage are never combined.
import { useLatestRequest } from "../components/useLatestRequest";
import { useCallback, useEffect, useMemo, useState } from "react";
import type {
  BillingKind,
  ProviderQuota,
  ProviderUsageSummary,
  QuotaPool,
  QuotaStatus,
  UsagePeriod,
  UsageSummary,
} from "./api";
import { errorText } from "./api";
import { api } from "./client";
import { Icon, ProviderChip, SectionHeader } from "../ui";

const PERIODS: { id: UsagePeriod; label: string }[] = [
  { id: "today", label: "Today" },
  { id: "week", label: "7 days" },
  { id: "month", label: "30 days" },
  { id: "all", label: "All time" },
];

const TOAST_MS = 3000;

interface ProviderVisual {
  label: string;
  barClass: string;
  isFreeGateway?: boolean;
}

function providerVisual(provider: string, billing?: BillingKind): ProviderVisual {
  const key = provider.toLowerCase().replace(/[^a-z0-9]/g, "");
  switch (key) {
    case "claudecode":
    case "claude":
      return {
        label: billing === "apiBilled" ? "Anthropic API $" : "Claude Code",
        barClass: "bg-provider-claude",
      };
    case "anthropic":
    case "anthropicapi":
      return {
        label: "Anthropic API $",
        barClass: "bg-provider-claude",
      };
    case "antigravity":
    case "agy":
      return {
        label: "Antigravity",
        barClass: "bg-provider-antigravity",
      };
    case "ollama":
      return {
        label: "Ollama",
        barClass: "bg-provider-ollama",
      };
    case "strata":
      return {
        label: "Strata",
        barClass: "bg-provider-strata",
      };
    case "freellm":
    case "freellmapi":
      return {
        label: "FreeLLMAPI",
        barClass: "bg-provider-freellm",
        isFreeGateway: true,
      };
    case "openai":
    case "openaiapi":
      return {
        label: "OpenAI API $",
        barClass: "bg-provider-codex",
      };
    case "codex":
    case "codexcli":
      return {
        label: "Codex",
        barClass: "bg-provider-codex",
      };
    default:
      return {
        label: provider,
        barClass: "bg-provider-codex",
      };
  }
}

function formatTokens(count: number): string {
  if (!Number.isFinite(count) || count <= 0) return "0";
  if (count >= 1_000_000) {
    const m = count / 1_000_000;
    return m >= 10 ? `${m.toFixed(1)}M` : `${m.toFixed(2)}M`;
  }
  if (count >= 1_000) {
    const k = count / 1_000;
    return k >= 100 ? `${Math.round(k)}k` : `${k.toFixed(1)}k`;
  }
  return String(Math.round(count));
}

function formatUsd(amount: number): string {
  if (!Number.isFinite(amount) || amount <= 0) return "$0.00";
  return `$${amount.toFixed(2)}`;
}

function clampPct(value: number | null): number | null {
  if (value === null || !Number.isFinite(value)) return null;
  return Math.max(0, Math.min(100, Math.round(value)));
}

function quotaStatusLabel(status: QuotaStatus): string {
  switch (status) {
    case "available":
      return "Available";
    case "notInstalled":
      return "Not installed";
    case "notSignedIn":
      return "Not signed in";
    case "unavailable":
      return "Unavailable";
  }
}

function billingLabel(row: ProviderUsageSummary, visual: ProviderVisual): string {
  if (row.billing === "apiBilled") {
    return `${formatUsd(row.costUsd ?? 0)} · API billed`;
  }
  if (visual.isFreeGateway) {
    return row.billing === "local" ? "Free gateway · Local" : "Free gateway · Quota";
  }
  switch (row.billing) {
    case "plan":
      return "Plan";
    case "quota":
      return "Quota";
    case "local":
      return "Local";
  }
}

function formatCheckedAt(date: Date | null): string {
  if (!date) return "Checking via claude & agy usage";
  const diffSec = Math.max(0, Math.floor((Date.now() - date.getTime()) / 1000));
  if (diffSec < 45) return "Checked just now · via claude & agy usage";
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `Checked ${mins}m ago · via claude & agy usage`;
  const hrs = Math.floor(mins / 60);
  return `Checked ${hrs}h ago · via claude & agy usage`;
}

function QuotaMeter({
  label,
  pct,
  resetText,
  barClass,
  warnLow,
}: {
  label: string;
  pct: number | null;
  resetText: string | null;
  barClass: string;
  warnLow?: boolean;
}) {
  const clamped = clampPct(pct);
  const isLow = Boolean(warnLow && clamped !== null && clamped <= 20);

  return (
    <div>
      <div className="mb-1 flex justify-between text-[11px]">
        <span className="text-text-secondary">{label}</span>
        <span className={`font-medium tabular-nums ${isLow ? "text-warning" : "text-text"}`}>
          {clamped !== null ? `${clamped}% left` : "—"}
        </span>
      </div>
      <div className="h-1.5 overflow-hidden rounded-full bg-line">
        <div
          className={`h-full rounded-full transition-[width] duration-300 ease-out ${isLow ? "bg-warning" : barClass}`}
          style={{ width: `${clamped ?? 0}%` }}
        />
      </div>
      {resetText && <div className="mt-0.5 truncate text-[11px] text-text-muted">{resetText}</div>}
    </div>
  );
}

function QuotaPoolCard({
  quota,
  pool,
}: {
  quota: ProviderQuota;
  pool: QuotaPool;
}) {
  const visual = providerVisual(quota.provider);
  const fivePct = clampPct(pool.fiveHourRemainingPct);
  const isLow = fivePct !== null && fivePct <= 20;
  const chipTitle =
    pool.name && pool.name.toLowerCase() !== visual.label.toLowerCase()
      ? `${visual.label} · ${pool.name}`
      : visual.label;
  const isPlan = quota.provider.toLowerCase().includes("claude");

  return (
    <div className="space-y-2.5 rounded-lg border border-line bg-surface-card p-3">
      <div className="flex items-center justify-between gap-2">
        <ProviderChip provider={quota.provider}>{chipTitle}</ProviderChip>
        {isLow ? (
          <span className="rounded-md bg-warning-tint px-1.5 py-0.5 text-[11px] font-medium text-warning">
            Low 5h
          </span>
        ) : (
          <span className="text-[11px] text-text-muted">{isPlan ? "Plan" : "Quota"}</span>
        )}
      </div>
      <QuotaMeter
        label="5-hour window"
        pct={pool.fiveHourRemainingPct}
        resetText={pool.fiveHourResets}
        barClass={visual.barClass}
        warnLow
      />
      <QuotaMeter
        label="Weekly window"
        pct={pool.weeklyRemainingPct}
        resetText={pool.weeklyResets}
        barClass={visual.barClass}
      />
    </div>
  );
}

function QuotaStatusCard({ quota }: { quota: ProviderQuota }) {
  const visual = providerVisual(quota.provider);
  return (
    <div className="space-y-2 rounded-lg border border-line bg-surface-card p-3">
      <div className="flex items-center justify-between gap-2">
        <ProviderChip provider={quota.provider}>{visual.label}</ProviderChip>
        <span className="text-[11px] text-text-muted">{quotaStatusLabel(quota.status)}</span>
      </div>
      <p className="text-[12px] text-text-muted">
        {quota.message ?? "Quota details are not available for this provider right now."}
      </p>
    </div>
  );
}

export default function UsageView() {
  const [period, setPeriod] = useState<UsagePeriod>("week");
  const [summary, setSummary] = useState<UsageSummary | null>(null);
  const [quotas, setQuotas] = useState<ProviderQuota[]>([]);
  const [loadingSummary, setLoadingSummary] = useState(true);
  const [refreshingQuotas, setRefreshingQuotas] = useState(false);
  const [summaryError, setSummaryError] = useState<string | null>(null);
  const [quotaError, setQuotaError] = useState<string | null>(null);
  const [checkedAt, setCheckedAt] = useState<Date | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  useEffect(() => {
    if (!toast) return;
    const timer = setTimeout(() => setToast(null), TOAST_MS);
    return () => clearTimeout(timer);
  }, [toast]);

  // Only the newest load of each kind may update the view (quick period switches).
  const beginSummary = useLatestRequest();
  const beginQuotas = useLatestRequest();

  const loadSummary = useCallback(
    async (target: UsagePeriod) => {
      const current = beginSummary();
      setLoadingSummary(true);
      setSummaryError(null);
      try {
        const next = await api.getUsageSummary(target);
        if (current()) setSummary(next);
      } catch (e) {
        if (current()) setSummaryError(errorText(e));
      } finally {
        if (current()) setLoadingSummary(false);
      }
    },
    [beginSummary],
  );

  const loadQuotas = useCallback(
    async (notify: boolean) => {
      const current = beginQuotas();
      setRefreshingQuotas(true);
      setQuotaError(null);
      try {
        const next = await api.getProviderQuotas();
        if (!current()) return;
        setQuotas(next);
        setCheckedAt(new Date());
        if (notify) setToast("Provider quotas refreshed.");
      } catch (e) {
        if (current()) setQuotaError(errorText(e));
      } finally {
        if (current()) setRefreshingQuotas(false);
      }
    },
    [beginQuotas],
  );

  useEffect(() => {
    loadSummary(period);
  }, [period, loadSummary]);

  useEffect(() => {
    loadQuotas(false);
  }, [loadQuotas]);

  const sortedProviders = useMemo(() => {
    if (!summary) return [];
    return [...summary.byProvider].sort((a, b) => b.totalTokens - a.totalTokens);
  }, [summary]);

  const maxTokens = useMemo(() => {
    return sortedProviders.reduce((max, row) => Math.max(max, row.totalTokens), 0);
  }, [sortedProviders]);

  const claudeQuota = useMemo(
    () => quotas.find((q) => q.provider.toLowerCase().includes("claude")) ?? null,
    [quotas],
  );
  const agyQuota = useMemo(
    () => quotas.find((q) => q.provider.toLowerCase().includes("antigravity") || q.provider.toLowerCase() === "agy") ?? null,
    [quotas],
  );

  const claudeTile = useMemo(() => {
    if (!claudeQuota) return { value: "—", sub: "No quota data", warn: false };
    if (claudeQuota.status !== "available" || claudeQuota.pools.length === 0) {
      return {
        value: quotaStatusLabel(claudeQuota.status),
        sub: claudeQuota.message ?? "Sign in to Claude Code to check plan limits",
        warn: false,
      };
    }
    const pool = claudeQuota.pools[0];
    const five = clampPct(pool.fiveHourRemainingPct);
    const week = clampPct(pool.weeklyRemainingPct);
    return {
      value: five !== null ? `${five}% left` : week !== null ? `${week}% weekly` : "Available",
      sub:
        week !== null
          ? `5-hour window · ${week}% weekly`
          : pool.fiveHourResets ?? "5-hour window",
      warn: five !== null && five <= 20,
    };
  }, [claudeQuota]);

  const agyTile = useMemo(() => {
    if (!agyQuota) return { value: "—", sub: "No quota data", warn: false };
    if (agyQuota.status !== "available" || agyQuota.pools.length === 0) {
      return {
        value: quotaStatusLabel(agyQuota.status),
        sub: agyQuota.message ?? "Sign in to Antigravity to check quota",
        warn: false,
      };
    }
    const pcts = agyQuota.pools.map((p) => clampPct(p.fiveHourRemainingPct));
    const valid = pcts.filter((p): p is number => p !== null);
    const hasLow = valid.some((p) => p <= 20);
    if (pcts.length >= 2) {
      const value = pcts.slice(0, 2).map((p) => (p !== null ? `${p}%` : "—")).join(" / ");
      return {
        value,
        sub: "Gemini / Claude 5h remaining",
        warn: hasLow,
      };
    }
    const first = pcts[0];
    return {
      value: first !== null ? `${first}% left` : "Available",
      sub: agyQuota.pools[0].name || "5-hour remaining",
      warn: hasLow,
    };
  }, [agyQuota]);

  return (
    <main className="relative flex min-h-0 flex-col bg-bg">
      <header className="flex h-14 shrink-0 items-center justify-between gap-3 border-b border-line px-6">
        <h1 className="text-[15px] font-semibold tracking-[-.01em] text-text">Usage</h1>
        <div className="flex items-center gap-2">
          <div
            className="inline-flex gap-0.5 rounded-lg border border-line bg-surface-sunk p-[3px] text-[12px]"
            role="group"
            aria-label="Usage period"
          >
            {PERIODS.map((p) => {
              const active = p.id === period;
              return (
                <button
                  key={p.id}
                  type="button"
                  aria-pressed={active}
                  onClick={() => setPeriod(p.id)}
                  className={
                    active
                      ? "rounded-md bg-surface-raised px-2.5 py-0.5 text-text ring-1 ring-line-strong ring-inset"
                      : "rounded-md px-2.5 py-0.5 text-text-tertiary transition-colors duration-[120ms] hover:text-text"
                  }
                >
                  {p.label}
                </button>
              );
            })}
          </div>
          <button
            type="button"
            onClick={() => loadQuotas(true)}
            className="inline-flex h-7 items-center gap-1.5 rounded-lg border border-line-strong px-2.5 text-[12px] text-text transition-colors duration-[120ms] hover:bg-surface-raised"
          >
            <Icon name="refresh" size={14} className={refreshingQuotas ? "animate-spin motion-reduce:animate-none" : ""} />
            Refresh quotas
          </button>
        </div>
      </header>

      <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-5 py-4">
        {summaryError && (
          <div className="rounded-lg bg-warning-tint px-3 py-2 text-[12px] text-warning" role="alert">
            Could not load usage summary: {summaryError}
          </div>
        )}
        {summary?.warning && (
          <div className="rounded-lg bg-warning-tint px-3 py-2 text-[12px] text-warning" role="alert">
            {summary.warning}
          </div>
        )}

        <section className="grid grid-cols-2 gap-3 lg:grid-cols-4" aria-label="Usage summary">
          <div className="flex flex-col gap-2 rounded-lg border border-line bg-surface-card p-4">
            <div className="text-[11px] font-medium tracking-[.04em] text-text-tertiary uppercase">Total tokens</div>
            <div className="text-[28px] leading-none font-light tracking-[-.02em] text-text tabular-nums">
              {loadingSummary && !summary ? "…" : formatTokens(summary?.tokens.totalTokens ?? 0)}
            </div>
            <div className="mt-0.5 text-[11px] tabular-nums text-text-muted">
              {summary
                ? `${formatTokens(summary.tokens.inputTokens)} in · ${formatTokens(summary.tokens.outputTokens)} out`
                : "Input and output tokens"}
            </div>
          </div>

          <div className="flex flex-col gap-2 rounded-lg border border-line bg-surface-card p-4">
            <div className="text-[11px] font-medium tracking-[.04em] text-text-tertiary uppercase">API-billed cost</div>
            <div className="text-[28px] leading-none font-light tracking-[-.02em] text-text tabular-nums">
              {loadingSummary && !summary ? "…" : formatUsd(summary?.apiCostUsd ?? 0)}
            </div>
            <div className="mt-0.5 text-[11px] text-text-muted">API keys only · plan excluded</div>
          </div>

          <div className="flex flex-col gap-2 rounded-lg border border-line bg-surface-card p-4">
            <div className="text-[11px] font-medium tracking-[.04em] text-text-tertiary uppercase">Claude Code plan</div>
            <div className="text-[28px] leading-none font-light tracking-[-.02em] text-text tabular-nums">{claudeTile.value}</div>
            <div className={`mt-0.5 truncate text-[11px] ${claudeTile.warn ? "text-warning" : "text-text-muted"}`}>
              {claudeTile.sub}
            </div>
          </div>

          <div className="flex flex-col gap-2 rounded-lg border border-line bg-surface-card p-4">
            <div className="text-[11px] font-medium tracking-[.04em] text-text-tertiary uppercase">Antigravity quota</div>
            <div className="text-[28px] leading-none font-light tracking-[-.02em] text-text tabular-nums">{agyTile.value}</div>
            <div className={`mt-0.5 truncate text-[11px] ${agyTile.warn ? "text-warning" : "text-text-muted"}`}>
              {agyTile.sub}
            </div>
          </div>
        </section>

        <section className="space-y-2.5">
          <SectionHeader title="Account quotas" meta={formatCheckedAt(checkedAt)} />

          {quotaError && (
            <div className="rounded-lg bg-warning-tint px-3 py-2 text-[12px] text-warning" role="alert">
              Could not check account quotas: {quotaError}
            </div>
          )}

          {quotas.length === 0 && !refreshingQuotas ? (
            <div className="rounded-lg border border-line bg-surface-card px-3.5 py-4 text-[12px] text-text-muted">
              No account quota sources reported. Install or sign in to Claude Code or Antigravity to view live windows.
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
              {quotas.map((quota) =>
                quota.status === "available" && quota.pools.length > 0 ? (
                  quota.pools.map((pool) => (
                    <QuotaPoolCard key={`${quota.provider}:${pool.name}`} quota={quota} pool={pool} />
                  ))
                ) : (
                  <QuotaStatusCard key={quota.provider} quota={quota} />
                ),
              )}
            </div>
          )}
        </section>

        <section className="space-y-2.5">
          <SectionHeader title="Tokens by provider" meta="Plan, quota, local, and API-billed spend are never combined" />

          <div className="divide-y divide-line rounded-lg border border-line bg-surface-card">
            {sortedProviders.length === 0 ? (
              <div className="px-3.5 py-5 text-[12px] text-text-muted">
                {loadingSummary ? "Loading usage…" : "No usage recorded for this period."}
              </div>
            ) : (
              sortedProviders.map((row) => {
                const visual = providerVisual(row.provider, row.billing);
                const pct =
                  maxTokens > 0 && row.totalTokens > 0
                    ? Math.max(4, Math.round((row.totalTokens / maxTokens) * 100))
                    : 0;
                const isApi = row.billing === "apiBilled";
                return (
                  <div
                    key={`${row.provider}:${row.billing}`}
                    className="grid grid-cols-[152px_minmax(0,1fr)_74px_144px] items-center gap-3 px-3.5 py-2.5"
                  >
                    <div>
                      <ProviderChip provider={row.provider}>{visual.label}</ProviderChip>
                    </div>
                    <div className="h-2 overflow-hidden rounded-full border border-line bg-surface-card">
                      <div
                        className={`h-full rounded-full transition-[width] duration-300 ease-out ${visual.barClass}`}
                        style={{ width: `${pct}%` }}
                      />
                    </div>
                    <div className="text-right text-[12px] tabular-nums text-text-secondary">
                      {formatTokens(row.totalTokens)}
                    </div>
                    <div
                      className={`text-right text-[11px] ${
                        isApi ? "font-medium tabular-nums text-text" : "text-text-muted"
                      }`}
                    >
                      {billingLabel(row, visual)}
                    </div>
                  </div>
                );
              })
            )}

            {summary && sortedProviders.length > 0 && (
              <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 bg-surface-card px-3.5 py-2 text-[11px] text-text-muted">
                <span>
                  Plan: <strong className="font-medium tabular-nums text-text-secondary">{formatTokens(summary.byBilling.plan.totalTokens)}</strong>
                </span>
                <span>
                  Quota: <strong className="font-medium tabular-nums text-text-secondary">{formatTokens(summary.byBilling.quota.totalTokens)}</strong>
                </span>
                <span>
                  Local: <strong className="font-medium tabular-nums text-text-secondary">{formatTokens(summary.byBilling.local.totalTokens)}</strong>
                </span>
                <span>
                  API-billed:{" "}
                  <strong className="font-medium tabular-nums text-text">
                    {formatTokens(summary.byBilling.apiBilled.tokens.totalTokens)} ({formatUsd(summary.byBilling.apiBilled.costUsd)})
                  </strong>
                </span>
              </div>
            )}
          </div>
        </section>
      </div>

      {toast && (
        <div
          role="status"
          aria-live="polite"
          className="fixed right-4 bottom-4 z-40 flex items-center gap-2 rounded-lg border border-line-strong bg-surface-overlay px-3 py-2 text-[12px] text-text shadow-overlay"
        >
          <span className="size-[7px] rounded-full bg-success" />
          <span>{toast}</span>
        </div>
      )}
    </main>
  );
}
