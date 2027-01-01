// In-memory mock for browser preview (npm run dev). Real usage data comes from Rust.
import type {
  ProviderQuota,
  ProviderUsageSummary,
  QuotaRefresh,
  TokenTotals,
  UsageGroup,
  UsageGroupBy,
  UsagePeriod,
  UsageSeries,
  UsageSummary,
} from "./api";
import { todayStartMs } from "./api";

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

/** An ISO reset `minutes` from now, as the providers report it. */
const resetIn = (minutes: number) => new Date(Date.now() + minutes * 60_000).toISOString();

const MOCK_QUOTAS: ProviderQuota[] = [
  {
    provider: "claudeCode",
    status: "available",
    pools: [
      {
        name: "Claude Code",
        fiveHourRemainingPct: 68,
        weeklyRemainingPct: 81,
        fiveHourResets: resetIn(134),
        weeklyResets: resetIn(5600),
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
        fiveHourResets: resetIn(180),
        weeklyResets: resetIn(4900),
      },
      {
        name: "Claude/GPT pool",
        fiveHourRemainingPct: 18,
        weeklyRemainingPct: 54,
        fiveHourResets: resetIn(65),
        weeklyResets: resetIn(4900),
      },
    ],
    message: null,
    asOfMs: null,
  },
  {
    provider: "codex",
    status: "available",
    pools: [
      {
        name: "Codex",
        fiveHourRemainingPct: 74,
        weeklyRemainingPct: 38,
        fiveHourResets: resetIn(205),
        weeklyResets: resetIn(3000),
      },
    ],
    message: null,
    asOfMs: Date.now() - 2 * 60_000,
  },
  {
    provider: "grok",
    status: "available",
    pools: [
      {
        name: "Grok",
        fiveHourRemainingPct: null,
        weeklyRemainingPct: 76.5,
        fiveHourResets: null,
        weeklyResets: resetIn(9000),
        longWindow: "plan",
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

export async function getProviderQuotas(_refresh: QuotaRefresh[] = []): Promise<ProviderQuota[]> {
  return MOCK_QUOTAS.map((q) => ({
    ...q,
    pools: q.pools.map((p) => ({ ...p })),
  }));
}

export async function checkClaudeQuota(): Promise<ProviderQuota> {
  const claude = MOCK_QUOTAS[0];
  return { ...claude, pools: claude.pools.map((p) => ({ ...p })), asOfMs: Date.now() };
}

const QUARTER_MS = 15 * 60 * 1000;
const PERIOD_DAYS: Record<UsagePeriod, number> = { today: 0, week: 6, month: 29, all: 75 };

/** Models and chats behind each provider, with their share of its tokens. */
const MOCK_SPLIT: Record<"model" | "chat", Record<string, [key: string, title: string | null, share: number][]>> = {
  model: {
    claudeCode: [
      ["claude-opus-5-6", null, 0.55],
      ["claude-sonnet-5-6", null, 0.35],
      ["claude-haiku-5-5", null, 0.1],
    ],
    antigravity: [
      ["Gemini 4 Neon", null, 0.7],
      ["Claude Sonnet 5.5", null, 0.3],
    ],
    ollama: [["qwen38-27b-64k:latest", null, 1]],
    freellm: [["auto", null, 1]],
    strata: [["qwen2.5-7b-instruct", null, 1]],
    anthropic: [["claude-sonnet-5-6", null, 1]],
    openai: [["gpt-5.6-sol", null, 1]],
  },
  chat: {
    claudeCode: [
      ["c1", "Fix billing webhook", 0.42],
      ["c2", "Refactor auth middleware", 0.31],
      ["c3", "Usage export", 0.17],
      ["gone", null, 0.1],
    ],
    antigravity: [
      ["c4", "Marketplace page plan", 0.64],
      ["c1", "Fix billing webhook", 0.36],
    ],
    ollama: [["c5", "Rename test fixtures", 1]],
    freellm: [["c6", "Summarise release notes", 1]],
    strata: [["c7", "Classify log lines", 1]],
    anthropic: [["job:42", "Migrate billing tables", 1]],
    openai: [["c8", "Compare schema options", 1]],
  },
};

/** Busy weekday afternoons and evenings, quiet nights, a lighter weekend; repeatable, and adding up
 * to the period's provider totals above. */
export async function getUsageSeries(period: UsagePeriod, by: UsageGroupBy): Promise<UsageSeries> {
  const now = Date.now();
  const today = new Date(todayStartMs());
  const since = new Date(today.getFullYear(), today.getMonth(), today.getDate() - PERIOD_DAYS[period]).getTime();
  const times: { t: number; weight: number }[] = [];
  for (let t = Math.ceil(since / QUARTER_MS) * QUARTER_MS; t <= now; t += QUARTER_MS) {
    const d = new Date(t);
    const hour = d.getHours();
    const weekend = d.getDay() === 0 || d.getDay() === 6;
    const busy = hour >= 9 && hour <= 23 ? (hour >= 14 && hour <= 20 ? 1 : 0.45) : 0.04;
    times.push({ t, weight: busy * (weekend ? 0.4 : 1) });
  }
  const groups: UsageGroup[] = [];
  const points: UsageSeries["points"] = [];
  MOCK_PROVIDERS[period].forEach((row, r) => {
    const split = by === "provider" ? [["", null, 1] as const] : MOCK_SPLIT[by][row.provider];
    split.forEach(([key, title, share], k) => {
      const group = groups.length;
      const costUsd = row.costUsd === null ? null : row.costUsd * share;
      groups.push({ provider: row.provider, billing: row.billing, key, title, costUsd });
      const weights = times.map(({ weight }, i) => {
        const seed = Math.sin((i + 1) * (r * 7 + k * 3 + 1)) * 10_000;
        const noise = seed - Math.floor(seed);
        return noise > weight ? 0 : weight * (0.3 + noise);
      });
      const sum = weights.reduce((a, b) => a + b, 0) || 1;
      weights.forEach((w, i) => {
        if (w === 0) return;
        const part = (w / sum) * share;
        points.push({
          startMs: times[i].t,
          group,
          inputTokens: Math.round(row.inputTokens * part),
          outputTokens: Math.round(row.outputTokens * part),
        });
      });
    });
  });
  points.sort((a, b) => a.startMs - b.startMs);
  return { groups, points };
}
