// Usage tab (T-015): token totals, API-billed spend, account quota meters, and
// per-provider horizontal bars. Plan, quota, local, and API-billed usage are never combined.
// T-042 adds tokens over time (TokenBars) and when the agents work (Heatmap).
import { useLatestRequest } from "../components/useLatestRequest";
import { useCallback, useEffect, useMemo, useState } from "react";
import { MemorySection } from "./MemorySection";
import type {
  BillingKind,
  ProviderQuota,
  ProviderUsageSummary,
  QuotaPool,
  QuotaStatus,
  UsageBucket,
  UsagePeriod,
  UsageSummary,
} from "./api";
import { buildUsageCharts, WEEKDAY_LABELS, WEEKDAY_NAMES, type UsageCharts } from "./series";
import { errorText, longWindowName } from "./api";
import { api } from "./client";
import { formatTokens, formatUsd } from "../lib/format";
import {
  Button,
  Callout,
  Heatmap,
  ProviderChip,
  SectionHeader,
  Segmented,
  StatCard,
  TokenBars,
  TokenBarsLegend,
  useToast,
} from "../ui";

const PERIODS: { value: UsagePeriod; label: string }[] = [
  { value: "today", label: "Today" },
  { value: "week", label: "7 days" },
  { value: "month", label: "30 days" },
  { value: "all", label: "All time" },
];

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

/** Summary tile for a plan with a 5-hour and weekly window (Claude Code, Codex); signInHint shows when no data. */
function planTile(quota: ProviderQuota | null, signInHint: string): { value: string; sub: string; warn: boolean } {
  if (!quota) return { value: "—", sub: "No quota data", warn: false };
  if (quota.status !== "available" || quota.pools.length === 0) {
    return { value: quotaStatusLabel(quota.status), sub: quota.message ?? signInHint, warn: false };
  }
  const pool = quota.pools[0];
  const five = clampPct(pool.fiveHourRemainingPct);
  const week = clampPct(pool.weeklyRemainingPct);
  return {
    value: five !== null ? `${five}% left` : week !== null ? `${week}% left` : "Available",
    sub:
      five !== null && week !== null
        ? `5-hour window · ${week}% ${longWindowName(pool)}`
        : five === null && week !== null
          ? `${longWindowName(pool) === "monthly" ? "Monthly" : "Weekly"} window`
          : (formatReset(pool.fiveHourResets) ?? "5-hour window"),
    warn: five !== null && five <= 20,
  };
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

// Reset times from Claude Code arrive as RFC 3339 UTC; show them in local time.
function formatReset(text: string | null): string | null {
  if (!text || !/^\d{4}-\d{2}-\d{2}T[\d:]+Z$/.test(text)) return text;
  const date = new Date(text);
  if (Number.isNaN(date.getTime())) return text;
  const when = date.toLocaleString(undefined, { weekday: "short", hour: "2-digit", minute: "2-digit" });
  return `Resets ${when}`;
}

function formatAsOf(ms: number): string {
  const mins = Math.floor(Math.max(0, Date.now() - ms) / 60_000);
  if (mins < 1) return "as of just now";
  if (mins < 60) return `as of ${mins}m ago`;
  return `as of ${Math.floor(mins / 60)}h ago`;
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
      {resetText && <div className="mt-0.5 truncate text-[11px] text-text-muted">{formatReset(resetText)}</div>}
    </div>
  );
}

interface CheckNow {
  checking: boolean;
  onCheck: () => void;
}

function CheckNowButton({ checking, onCheck }: CheckNow) {
  return (
    <Button variant="ghost" size="sm" icon="refresh" busy={checking} onClick={onCheck}>
      Check now
    </Button>
  );
}

function QuotaPoolCard({ quota, pool, check }: { quota: ProviderQuota; pool: QuotaPool; check?: CheckNow }) {
  const visual = providerVisual(quota.provider);
  const fivePct = clampPct(pool.fiveHourRemainingPct);
  const isLow = fivePct !== null && fivePct <= 20;
  const chipTitle =
    pool.name && pool.name.toLowerCase() !== visual.label.toLowerCase()
      ? `${visual.label} · ${pool.name}`
      : visual.label;
  const isPlan = ["claude", "codex"].some((p) => quota.provider.toLowerCase().includes(p));

  return (
    <div className="space-y-2.5 rounded-lg border border-line bg-surface-card p-3">
      <div className="flex items-center justify-between gap-2">
        <ProviderChip provider={quota.provider}>{chipTitle}</ProviderChip>
        {isLow ? (
          <span className="rounded-md bg-warning-tint px-1.5 py-0.5 text-[11px] font-medium text-warning">Low 5h</span>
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
        label={longWindowName(pool) === "monthly" ? "Monthly window" : "Weekly window"}
        pct={pool.weeklyRemainingPct}
        resetText={pool.weeklyResets}
        barClass={visual.barClass}
      />
      {check && (
        <div className="flex items-center justify-between gap-2">
          <span className="text-[11px] text-text-muted">{quota.asOfMs !== null ? formatAsOf(quota.asOfMs) : ""}</span>
          <CheckNowButton {...check} />
        </div>
      )}
    </div>
  );
}

function QuotaStatusCard({ quota, check }: { quota: ProviderQuota; check?: CheckNow }) {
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
      {check && <CheckNowButton {...check} />}
    </div>
  );
}

export default function UsageView() {
  const [period, setPeriod] = useState<UsagePeriod>("week");
  const [summary, setSummary] = useState<UsageSummary | null>(null);
  const [series, setSeries] = useState<{ period: UsagePeriod; buckets: UsageBucket[] } | null>(null);
  const [quotas, setQuotas] = useState<ProviderQuota[]>([]);
  const [loadingSummary, setLoadingSummary] = useState(true);
  const [refreshingQuotas, setRefreshingQuotas] = useState(false);
  const [summaryError, setSummaryError] = useState<string | null>(null);
  const [quotaError, setQuotaError] = useState<string | null>(null);
  const [checkingClaude, setCheckingClaude] = useState(false);
  const [checkedAt, setCheckedAt] = useState<Date | null>(null);
  const toast = useToast();
  const notify = useCallback(
    (message: string, tone: "success" | "info" = "success") => toast.show({ tone, message }),
    [toast],
  );

  // Only the newest load of each kind may update the view (quick period switches).
  const beginSummary = useLatestRequest();
  const beginQuotas = useLatestRequest();

  const loadSummary = useCallback(
    async (target: UsagePeriod) => {
      const current = beginSummary();
      setLoadingSummary(true);
      setSummaryError(null);
      try {
        const [next, buckets] = await Promise.all([api.getUsageSummary(target), api.getUsageSeries(target)]);
        if (!current()) return;
        setSummary(next);
        setSeries({ period: target, buckets });
      } catch (e) {
        if (current()) setSummaryError(errorText(e));
      } finally {
        if (current()) setLoadingSummary(false);
      }
    },
    [beginSummary],
  );

  const loadQuotas = useCallback(
    async (announce: boolean) => {
      const current = beginQuotas();
      setRefreshingQuotas(true);
      setQuotaError(null);
      try {
        // The Usage tab is where the owner wants current numbers: ask every provider (T-124).
        const next = await api.getProviderQuotas(api.ALL_QUOTA_REFRESH);
        if (!current()) return;
        setQuotas(next);
        setCheckedAt(new Date());
        if (announce) notify("Provider quotas refreshed.");
      } catch (e) {
        if (current()) setQuotaError(errorText(e));
      } finally {
        if (current()) setRefreshingQuotas(false);
      }
    },
    [beginQuotas, notify],
  );

  // "Check now" on the Claude Code card: a tiny claude run for a fresh reading. A failed
  // check keeps the old reading and shows why.
  const checkClaude = useCallback(async () => {
    setCheckingClaude(true);
    setQuotaError(null);
    try {
      const next = await api.checkClaudeQuota();
      if (next.status === "available") {
        setQuotas((prev) =>
          prev.some((q) => q.provider === next.provider)
            ? prev.map((q) => (q.provider === next.provider ? next : q))
            : [...prev, next],
        );
      } else {
        setQuotaError(next.message ?? "Claude Code didn't report quota.");
      }
    } catch (e) {
      setQuotaError(errorText(e));
    } finally {
      setCheckingClaude(false);
    }
  }, []);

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

  const charts = useMemo(() => (series ? buildUsageCharts(series.buckets, series.period) : null), [series]);
  const trend = useMemo(() => charts?.bars.map((b) => b.input + b.output), [charts]);

  const maxTokens = useMemo(() => {
    return sortedProviders.reduce((max, row) => Math.max(max, row.totalTokens), 0);
  }, [sortedProviders]);

  const claudeQuota = useMemo(() => quotas.find((q) => q.provider.toLowerCase().includes("claude")) ?? null, [quotas]);
  const agyQuota = useMemo(
    () =>
      quotas.find((q) => q.provider.toLowerCase().includes("antigravity") || q.provider.toLowerCase() === "agy") ??
      null,
    [quotas],
  );

  const codexQuota = useMemo(() => quotas.find((q) => q.provider.toLowerCase() === "codex") ?? null, [quotas]);

  const claudeTile = useMemo(() => planTile(claudeQuota, "Sign in to Claude Code to check plan limits"), [claudeQuota]);
  const codexTile = useMemo(() => planTile(codexQuota, "Sign in to Codex to check plan limits"), [codexQuota]);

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
      const value = pcts
        .slice(0, 2)
        .map((p) => (p !== null ? `${p}%` : "—"))
        .join(" / ");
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
    <main data-area="chat" className="relative flex min-h-0 flex-col bg-bg">
      <header className="flex h-14 shrink-0 items-center justify-between gap-3 border-b border-line px-6">
        <h1 className="text-title text-text">Usage</h1>
        <div className="flex items-center gap-2">
          <Segmented size="sm" aria-label="Usage period" options={PERIODS} value={period} onChange={setPeriod} />
          <Button size="sm" icon="refresh" busy={refreshingQuotas} onClick={() => loadQuotas(true)}>
            Refresh quotas
          </Button>
        </div>
      </header>

      <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-5 py-4">
        {summaryError && <Callout tone="warning">Could not load usage summary: {summaryError}</Callout>}
        {summary?.warning && <Callout tone="warning">{summary.warning}</Callout>}

        <section className="grid grid-cols-2 gap-3 lg:grid-cols-4 2xl:grid-cols-5" aria-label="Usage summary">
          <StatCard
            label="Total tokens"
            value={loadingSummary && !summary ? "…" : formatTokens(summary?.tokens.totalTokens ?? 0)}
            sub={
              summary
                ? `${formatTokens(summary.tokens.inputTokens)} in · ${formatTokens(summary.tokens.outputTokens)} out`
                : "Input and output tokens"
            }
            trend={trend}
          />
          <StatCard
            label="API-billed cost"
            value={loadingSummary && !summary ? "…" : formatUsd(summary?.apiCostUsd ?? 0)}
            sub="API keys only · plan excluded"
          />
          <StatCard
            label="Claude Code plan"
            value={claudeTile.value}
            sub={claudeTile.sub}
            subTone={claudeTile.warn ? "warning" : "muted"}
          />
          <StatCard
            label="Antigravity quota"
            value={agyTile.value}
            sub={agyTile.sub}
            subTone={agyTile.warn ? "warning" : "muted"}
          />
          <StatCard
            label="Codex plan"
            value={codexTile.value}
            sub={codexTile.sub}
            subTone={codexTile.warn ? "warning" : "muted"}
          />
        </section>

        <ActivityCharts charts={charts} loading={loadingSummary} />

        <section className="space-y-2.5">
          <SectionHeader title="Account quotas" meta={formatCheckedAt(checkedAt)} />

          {quotaError && <Callout tone="warning">Could not check account quotas: {quotaError}</Callout>}

          {quotas.length === 0 && !refreshingQuotas ? (
            <div className="rounded-lg border border-line bg-surface-card px-3.5 py-4 text-[12px] text-text-muted">
              No account quota sources reported. Install or sign in to Claude Code, Antigravity or Codex to view live
              windows.
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
              {quotas.map((quota) => {
                const check =
                  quota.provider.toLowerCase().includes("claude") && quota.status !== "notInstalled"
                    ? { checking: checkingClaude, onCheck: checkClaude }
                    : undefined;
                return quota.status === "available" && quota.pools.length > 0 ? (
                  quota.pools.map((pool) => (
                    <QuotaPoolCard key={`${quota.provider}:${pool.name}`} quota={quota} pool={pool} check={check} />
                  ))
                ) : (
                  <QuotaStatusCard key={quota.provider} quota={quota} check={check} />
                );
              })}
            </div>
          )}
        </section>

        <MemorySection />

        <section className="space-y-2.5">
          <SectionHeader
            title="Tokens by provider"
            meta="Plan, quota, local, and API-billed spend are never combined"
          />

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
                    <div className="text-right text-[12px] text-text-secondary tabular-nums">
                      {formatTokens(row.totalTokens)}
                    </div>
                    <div
                      className={`text-right text-[11px] ${
                        isApi ? "font-medium text-text tabular-nums" : "text-text-muted"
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
                  Plan:{" "}
                  <strong className="font-medium text-text-secondary tabular-nums">
                    {formatTokens(summary.byBilling.plan.totalTokens)}
                  </strong>
                </span>
                <span>
                  Quota:{" "}
                  <strong className="font-medium text-text-secondary tabular-nums">
                    {formatTokens(summary.byBilling.quota.totalTokens)}
                  </strong>
                </span>
                <span>
                  Local:{" "}
                  <strong className="font-medium text-text-secondary tabular-nums">
                    {formatTokens(summary.byBilling.local.totalTokens)}
                  </strong>
                </span>
                <span>
                  API-billed:{" "}
                  <strong className="font-medium text-text tabular-nums">
                    {formatTokens(summary.byBilling.apiBilled.tokens.totalTokens)} (
                    {formatUsd(summary.byBilling.apiBilled.costUsd)})
                  </strong>
                </span>
              </div>
            )}
          </div>
        </section>
      </div>
    </main>
  );
}

const UNIT_TITLE = { hour: "Tokens by hour", day: "Tokens by day", week: "Tokens by week" } as const;
const UNIT_NOUN = { hour: "hours", day: "days", week: "weeks" } as const;

/** Tokens over time beside when the agents work (DESIGN.md "Usage", mockup 06-usage). */
function ActivityCharts({ charts, loading }: { charts: UsageCharts | null; loading: boolean }) {
  if (!charts) {
    return (
      <div className="rounded-lg border border-line bg-surface-card px-3.5 py-5 text-[12px] text-text-muted">
        {loading ? "Loading usage…" : "No usage recorded for this period."}
      </div>
    );
  }
  const { bars, unit, heat, busiest, activeBars } = charts;
  const total = bars.reduce((sum, b) => sum + b.input + b.output, 0);
  const meta =
    activeBars > 0
      ? `${activeBars} of ${bars.length} ${UNIT_NOUN[unit]} with agents · ${formatTokens(total / activeBars)} per active ${unit}`
      : "No usage recorded for this period";

  return (
    <div className="grid grid-cols-1 gap-x-8 gap-y-5 xl:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
      <section className="flex min-w-0 flex-col gap-3">
        <SectionHeader title={UNIT_TITLE[unit]} meta={meta} />
        <TokenBarsLegend />
        <TokenBars buckets={bars} label={UNIT_TITLE[unit]} />
      </section>
      <section className="flex min-w-0 flex-col gap-3">
        <SectionHeader title="When they work" meta="Input and output tokens by local hour" />
        <Heatmap
          values={heat}
          rowLabels={WEEKDAY_LABELS}
          rowNames={WEEKDAY_NAMES}
          formatValue={(v) => `${formatTokens(v)} tokens`}
          label="Tokens by weekday and hour"
        />
        <p className="text-[12px] text-text-muted">
          {busiest ? (
            <>
              Busiest:{" "}
              <span className="font-mono text-text-secondary">
                {WEEKDAY_NAMES[busiest.day]} {String(busiest.hour).padStart(2, "0")}:00
              </span>
              {" · "}
              <span className="font-mono text-text-secondary">{formatTokens(busiest.tokens)} tokens</span>
            </>
          ) : (
            "No agent activity in this period."
          )}
        </p>
      </section>
    </div>
  );
}
