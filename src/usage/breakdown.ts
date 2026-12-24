// Turns the ledger's grouped series into the rows of "Where the tokens went" (T-157): one row per
// provider, model or chat. Pure, tested in tests/usage/breakdown.test.ts. Used by TokensSection.
import type { BillingKind, UsageGroupBy, UsageSeries } from "./api";

export interface UsageItem {
  id: string;
  /** The provider that did most of it: its logo and colour stand for the row. */
  provider: string;
  billing: BillingKind;
  /** The model or chat; null means the provider's own name is the row's name. */
  name: string | null;
  tokens: number;
  /** USD through API keys, null when none was billed. */
  costUsd: number | null;
  /** More than one way of paying (a chat that switched models). */
  mixed: boolean;
}

export const NO_CHAT_ID = "chat:other";

/** "claude-opus-5-6-20260101" as people say it, "Opus 5.6"; any other id as it was recorded. */
export function modelLabel(model: string): string {
  const m = /^claude-([a-z]+)-(\d+)(?:-(\d{1,2}))?(?:-\d{6,})?$/i.exec(model.trim());
  const name = m ? `${m[1]} ${m[2]}${m[3] ? `.${m[3]}` : ""}` : model.trim();
  // Claude Code records its aliases too ("opus").
  return m || /^(opus|sonnet|haiku|fable)$/i.test(name)
    ? name[0].toUpperCase() + name.slice(1)
    : name || "Unknown model";
}

export const providerItemId = (provider: string, billing: BillingKind) => `provider:${provider}:${billing}`;

function identify(g: UsageSeries["groups"][number], by: UsageGroupBy): { id: string; name: string | null } {
  if (by === "provider") return { id: providerItemId(g.provider, g.billing), name: null };
  if (by === "model") {
    const name = modelLabel(g.key);
    // The same model is recorded under several spellings ("GPT-6-Luna", "gpt-6-luna").
    return { id: `model:${g.provider}:${g.billing}:${name.toLowerCase()}`, name };
  }
  if (g.key.startsWith("job:")) return { id: g.key, name: g.title ?? `Job ${g.key.slice(4)}` };
  // Deleted chats and tokens spent outside a chat have no title: one row holds them all.
  return g.title ? { id: `chat:${g.key}`, name: g.title } : { id: NO_CHAT_ID, name: "Deleted and other chats" };
}

/** Rows with the most tokens first, and which row each of the series' groups belongs to. */
export function breakdown(series: UsageSeries, by: UsageGroupBy): { items: UsageItem[]; itemOf: string[] } {
  const perGroup = new Array<number>(series.groups.length).fill(0);
  for (const p of series.points) perGroup[p.group] += p.inputTokens + p.outputTokens;

  const items = new Map<string, UsageItem & { most: number }>();
  const itemOf = series.groups.map((g, i) => {
    const { id, name } = identify(g, by);
    const tokens = perGroup[i];
    const item = items.get(id);
    if (!item) {
      items.set(id, {
        id,
        provider: g.provider,
        billing: g.billing,
        name,
        tokens,
        costUsd: g.costUsd,
        mixed: false,
        most: tokens,
      });
      return id;
    }
    item.tokens += tokens;
    if (g.costUsd !== null) item.costUsd = (item.costUsd ?? 0) + g.costUsd;
    if (g.billing !== item.billing) item.mixed = true;
    if (tokens > item.most) Object.assign(item, { provider: g.provider, billing: g.billing, most: tokens });
    return id;
  });
  const sorted = [...items.values()]
    .map(({ most: _most, ...item }) => item)
    .sort((a, b) => b.tokens - a.tokens || a.id.localeCompare(b.id));
  return { items: sorted, itemOf };
}

/** How a row was paid: "$3.12", "plan", "quota", "local", or "mixed". Costs and plans are never added up. */
export function paidLabel(item: UsageItem, usd: (n: number) => string): string {
  if (item.mixed) return item.costUsd ? `${usd(item.costUsd)} +` : "mixed";
  return item.billing === "apiBilled" ? usd(item.costUsd ?? 0) : item.billing;
}
