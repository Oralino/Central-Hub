// In-memory mock for browser preview (npm run dev). Real usage data comes from Rust.
import type { ProviderQuota, ProviderUsageSummary, TokenTotals, UsagePeriod, UsageSummary } from "./api";

const MOCK_PROVIDERS: Record<UsagePeriod, ProviderUsageSummary[]> = {
  today: [
    {
      provider: "claudeCode",
      billing: "plan",
      inputTokens: 82400,
      outputTokens: 20000,
      cacheReadTokens: 34000,
      totalTokens: 102400,
      costUsd: null,
    },
    {
      provider: "antigravity",
      billing: "quota",
      inputTokens: 36200,
      outputTokens: 8600,
      cacheReadTokens: 11200,
      totalTokens: 44800,
      costUsd: null,
    },
    {
      provider: "ollama",
      billing: "local",
      inputTokens: 31400,
      outputTokens: 6800,
      cacheReadTokens: 0,
      totalTokens: 38200,
      costUsd: null,
    },
    {
      provider: "freellm",
      billing: "quota",
      inputTokens: 21800,
      outputTokens: 4600,
      cacheReadTokens: 0,
      totalTokens: 26400,
      costUsd: null,
    },
    {
      provider: "strata",
      billing: "local",
      inputTokens: 16200,
      outputTokens: 3200,
      cacheReadTokens: 0,
      totalTokens: 19400,
      costUsd: null,
    },
    {
      provider: "anthropic",
      billing: "apiBilled",
      inputTokens: 10800,
      outputTokens: 2800,
      cacheReadTokens: 2400,
      totalTokens: 13600,
      costUsd: 0.48,
    },
  ],
  week: [
    {
      provider: "claudeCode",
      billing: "plan",
      inputTokens: 508400,
      outputTokens: 104000,
      cacheReadTokens: 184000,
      totalTokens: 612400,
      costUsd: null,
    },
    {
      provider: "ollama",
      billing: "local",
      inputTokens: 251100,
      outputTokens: 51000,
      cacheReadTokens: 0,
      totalTokens: 302100,
      costUsd: null,
    },
    {
      provider: "antigravity",
      billing: "quota",
      inputTokens: 244000,
      outputTokens: 50000,
      cacheReadTokens: 62000,
      totalTokens: 294000,
      costUsd: null,
    },
    {
      provider: "freellm",
      billing: "quota",
      inputTokens: 124500,
      outputTokens: 26300,
      cacheReadTokens: 0,
      totalTokens: 150800,
      costUsd: null,
    },
    {
      provider: "strata",
      billing: "local",
      inputTokens: 97400,
      outputTokens: 19000,
      cacheReadTokens: 0,
      totalTokens: 116400,
      costUsd: null,
    },
    {
      provider: "anthropic",
      billing: "apiBilled",
      inputTokens: 61200,
      outputTokens: 13600,
      cacheReadTokens: 14500,
      totalTokens: 74800,
      costUsd: 3.12,
    },
    {
      provider: "openai",
      billing: "apiBilled",
      inputTokens: 18400,
      outputTokens: 4200,
      cacheReadTokens: 0,
      totalTokens: 22600,
      costUsd: 0.72,
    },
  ],
  month: [
    {
      provider: "claudeCode",
      billing: "plan",
      inputTokens: 2210000,
      outputTokens: 430000,
      cacheReadTokens: 790000,
      totalTokens: 2640000,
      costUsd: null,
    },
    {
      provider: "antigravity",
      billing: "quota",
      inputTokens: 1150000,
      outputTokens: 230000,
      cacheReadTokens: 280000,
      totalTokens: 1380000,
      costUsd: null,
    },
    {
      provider: "ollama",
      billing: "local",
      inputTokens: 820000,
      outputTokens: 160000,
      cacheReadTokens: 0,
      totalTokens: 980000,
      costUsd: null,
    },
    {
      provider: "freellm",
      billing: "quota",
      inputTokens: 510000,
      outputTokens: 105000,
      cacheReadTokens: 0,
      totalTokens: 615000,
      costUsd: null,
    },
    {
      provider: "strata",
      billing: "local",
      inputTokens: 410000,
      outputTokens: 80000,
      cacheReadTokens: 0,
      totalTokens: 490000,
      costUsd: null,
    },
    {
      provider: "anthropic",
      billing: "apiBilled",
      inputTokens: 222000,
      outputTokens: 46000,
      cacheReadTokens: 52000,
      totalTokens: 268000,
      costUsd: 11.45,
    },
    {
      provider: "openai",
      billing: "apiBilled",
      inputTokens: 68000,
      outputTokens: 14000,
      cacheReadTokens: 0,
      totalTokens: 82000,
      costUsd: 2.75,
    },
  ],
  all: [
    {
      provider: "claudeCode",
      billing: "plan",
      inputTokens: 4310000,
      outputTokens: 810000,
      cacheReadTokens: 1520000,
      totalTokens: 5120000,
      costUsd: null,
    },
    {
      provider: "antigravity",
      billing: "quota",
      inputTokens: 2290000,
      outputTokens: 450000,
      cacheReadTokens: 540000,
      totalTokens: 2740000,
      costUsd: null,
    },
    {
      provider: "ollama",
      billing: "local",
      inputTokens: 1550000,
      outputTokens: 300000,
      cacheReadTokens: 0,
      totalTokens: 1850000,
      costUsd: null,
    },
    {
      provider: "freellm",
      billing: "quota",
      inputTokens: 960000,
      outputTokens: 190000,
      cacheReadTokens: 0,
      totalTokens: 1150000,
      costUsd: null,
    },
    {
      provider: "strata",
      billing: "local",
      inputTokens: 745000,
      outputTokens: 145000,
      cacheReadTokens: 0,
      totalTokens: 890000,
      costUsd: null,
    },
    {
      provider: "anthropic",
      billing: "apiBilled",
      inputTokens: 390000,
      outputTokens: 80000,
      cacheReadTokens: 94000,
      totalTokens: 470000,
      costUsd: 21.3,
    },
    {
      provider: "openai",
      billing: "apiBilled",
      inputTokens: 120000,
      outputTokens: 25000,
      cacheReadTokens: 0,
      totalTokens: 145000,
      costUsd: 5.6,
    },
  ],
};

const MOCK_QUOTAS: ProviderQuota[] = [
  {
    provider: "claudeCode",
    status: "available",
    pools: [
      {
        name: "Claude Code",
        fiveHourRemainingPct: 68,
        weeklyRemainingPct: 81,
        fiveHourResets: "Resets in 2h 14m",
        weeklyResets: "Resets Thu 00:00",
      },
    ],
    message: null,
    asOfMs: Date.now() - 4 * 60_000,
  },
  {
    provider: "antigravity",
    status: "available",
    pools: [
      {
        name: "Gemini pool",
        fiveHourRemainingPct: 84,
        weeklyRemainingPct: 92,
        fiveHourResets: "Neon, Carbon, Hydrogen",
        weeklyResets: "Resets Mon 00:00",
      },
      {
        name: "Claude/GPT pool",
        fiveHourRemainingPct: 18,
        weeklyRemainingPct: 54,
        fiveHourResets: "Resets in 1h 05m",
        weeklyResets: "Resets Mon 00:00",
      },
    ],
    message: null,
    asOfMs: null,
  },
];

function summarize(period: UsagePeriod, byProvider: ProviderUsageSummary[]): UsageSummary {
  let inputTokens = 0;
  let outputTokens = 0;
  let cacheReadTokens = 0;
  let totalTokens = 0;
  const totals = (): TokenTotals => ({ inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, totalTokens: 0 });
  const plan = totals();
  const quota = totals();
  const local = totals();
  const apiTokens = totals();
  let apiCostUsd = 0;
  const addTo = (t: TokenTotals, row: ProviderUsageSummary) => {
    t.inputTokens += row.inputTokens;
    t.outputTokens += row.outputTokens;
    t.cacheReadTokens += row.cacheReadTokens;
    t.totalTokens += row.totalTokens;
  };

  for (const row of byProvider) {
    inputTokens += row.inputTokens;
    outputTokens += row.outputTokens;
    cacheReadTokens += row.cacheReadTokens;
    totalTokens += row.totalTokens;
    if (row.billing === "plan") addTo(plan, row);
    else if (row.billing === "quota") addTo(quota, row);
    else if (row.billing === "local") addTo(local, row);
    else if (row.billing === "apiBilled") {
      addTo(apiTokens, row);
      apiCostUsd += row.costUsd ?? 0;
    }
  }

  return {
    period,
    tokens: { inputTokens, outputTokens, cacheReadTokens, totalTokens },
    apiCostUsd: Math.round(apiCostUsd * 100) / 100,
    byBilling: {
      plan,
      quota,
      local,
      apiBilled: {
        tokens: apiTokens,
        costUsd: Math.round(apiCostUsd * 100) / 100,
      },
    },
    byProvider: byProvider.map((p) => ({ ...p })),
    warning: null,
  };
}

export async function getUsageSummary(period: UsagePeriod): Promise<UsageSummary> {
  return summarize(period, MOCK_PROVIDERS[period]);
}

export async function getProviderQuotas(): Promise<ProviderQuota[]> {
  return MOCK_QUOTAS.map((q) => ({
    ...q,
    pools: q.pools.map((p) => ({ ...p })),
  }));
}

export async function checkClaudeQuota(): Promise<ProviderQuota> {
  const claude = MOCK_QUOTAS[0];
  return { ...claude, pools: claude.pools.map((p) => ({ ...p })), asOfMs: Date.now() };
}
