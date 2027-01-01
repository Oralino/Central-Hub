// Usage tab (T-015, redesigned in T-157): plan limits and tokens on one page, memory on its own.
// Holds the loading; the parts are PlanLimits, TokensSection and MemorySection. Plan use and
// API-billed cost are never added into one number.
import { useCallback, useEffect, useRef, useState } from "react";
import { useLatestRequest } from "../components/useLatestRequest";
import { formatAge } from "../lib/time";
import { useNow } from "../lib/useNow";
import { Button, Segmented, toProvider } from "../ui";
import type { ProviderQuota, UsageGroupBy, UsagePeriod } from "./api";
import { errorText } from "./api";
import { providerItemId } from "./breakdown";
import { api } from "./client";
import { MemorySection } from "./MemorySection";
import { PlanLimits } from "./PlanLimits";
import { TokensSection, type UsageData } from "./TokensSection";
import { SCROLL_ATTR } from "./useSpareHeight";

type UsageTab = "overview" | "memory";

export default function UsageView() {
  const [tab, setTab] = useState<UsageTab>("overview");
  const [period, setPeriod] = useState<UsagePeriod>("week");
  const [by, setBy] = useState<UsageGroupBy>("provider");
  const [selected, setSelected] = useState<string | null>(null);
  const [data, setData] = useState<UsageData | null>(null);
  const [loading, setLoading] = useState(true);
  const [tokensError, setTokensError] = useState<string | null>(null);
  const [quotas, setQuotas] = useState<ProviderQuota[]>([]);
  const [checkingQuotas, setCheckingQuotas] = useState(true);
  const [quotaError, setQuotaError] = useState<string | null>(null);
  const [checkingClaude, setCheckingClaude] = useState(false);
  const [checkedAt, setCheckedAt] = useState<number | null>(null);
  const now = useNow(30_000);
  const tokensRef = useRef<HTMLDivElement>(null);

  // Only the newest load of each kind may update the view (quick period switches).
  const beginTokens = useLatestRequest();
  const beginQuotas = useLatestRequest();

  const loadTokens = useCallback(async () => {
    const current = beginTokens();
    setLoading(true);
    setTokensError(null);
    try {
      const [summary, series] = await Promise.all([api.getUsageSummary(period), api.getUsageSeries(period, by)]);
      if (current()) setData({ period, by, summary, series });
    } catch (e) {
      if (current()) setTokensError(errorText(e));
    } finally {
      if (current()) setLoading(false);
    }
  }, [beginTokens, period, by]);

  const loadQuotas = useCallback(async () => {
    const current = beginQuotas();
    setCheckingQuotas(true);
    setQuotaError(null);
    try {
      // The Usage tab is where the owner wants current numbers: ask every provider (T-124).
      const next = await api.getProviderQuotas(api.ALL_QUOTA_REFRESH);
      if (!current()) return;
      setQuotas(next);
      setCheckedAt(Date.now());
    } catch (e) {
      if (current()) setQuotaError(errorText(e));
    } finally {
      if (current()) setCheckingQuotas(false);
    }
  }, [beginQuotas]);

  // "Check now" on Claude Code: a tiny claude run for a fresh reading. A failed check keeps the
  // old reading and shows why.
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
        setQuotaError(next.message ?? "Claude Code didn't report its limits.");
      }
    } catch (e) {
      setQuotaError(errorText(e));
    } finally {
      setCheckingClaude(false);
    }
  }, []);

  useEffect(() => {
    void loadTokens();
  }, [loadTokens]);
  useEffect(() => {
    void loadQuotas();
  }, [loadQuotas]);

  /** The provider's own row in the breakdown: its plan or quota use, not its API-key use. */
  const planRow = (provider: string) =>
    data?.summary.byProvider.find(
      (r) => r.billing !== "apiBilled" && r.totalTokens > 0 && toProvider(r.provider) === toProvider(provider),
    );
  const showTokens = (provider: string) => {
    const row = planRow(provider);
    if (!row) return;
    setBy("provider");
    setSelected(providerItemId(row.provider, row.billing));
    const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    tokensRef.current?.scrollIntoView({ behavior: calm ? "auto" : "smooth", block: "nearest" });
  };

  const age = checkedAt === null ? null : formatAge(checkedAt, now);
  const checked = checkingQuotas
    ? "Checking limits…"
    : age && (age === "now" ? "Limits checked just now" : `Limits checked ${age} ago`);

  return (
    <main data-area="chat" className="relative flex min-h-0 flex-col bg-bg">
      <header className="flex h-14 shrink-0 items-center gap-3.5 border-b border-line px-4 sm:px-6">
        <h1 className="text-title text-text">Usage</h1>
        <Segmented
          size="sm"
          aria-label="Usage view"
          options={[
            { value: "overview", label: "Overview" },
            { value: "memory", label: "Memory" },
          ]}
          value={tab}
          onChange={setTab}
        />
        {tab === "overview" && (
          <div className="ml-auto flex min-w-0 items-center gap-2">
            <span className="truncate text-[11px] text-text-muted" aria-live="polite">
              {checked}
            </span>
            <Button
              variant="ghost"
              size="sm"
              icon="refresh"
              iconOnly
              aria-label="Refresh usage"
              busy={checkingQuotas}
              onClick={() => {
                void loadQuotas();
                void loadTokens();
              }}
            />
          </div>
        )}
      </header>

      <div {...{ [SCROLL_ATTR]: "" }} className="min-h-0 flex-1 overflow-y-auto px-4 pt-5 pb-5 sm:px-6">
        <div className="@container mx-auto flex max-w-400 flex-col gap-7">
          {tab === "memory" ? (
            <MemorySection />
          ) : (
            <>
              <PlanLimits
                quotas={quotas}
                loading={checkingQuotas}
                error={quotaError}
                checkingClaude={checkingClaude}
                onCheckClaude={checkClaude}
                hasTokens={(p) => planRow(p) !== undefined}
                onShowTokens={showTokens}
              />
              <div ref={tokensRef}>
                <TokensSection
                  data={data}
                  loading={loading}
                  error={tokensError}
                  period={period}
                  onPeriod={setPeriod}
                  by={by}
                  onBy={(b) => {
                    setBy(b);
                    setSelected(null);
                  }}
                  selected={selected}
                  onSelect={setSelected}
                />
              </div>
            </>
          )}
        </div>
      </div>
    </main>
  );
}
