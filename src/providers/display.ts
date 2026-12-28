// Pure formatting and status helpers shared by the API providers page, model menu, roster and chats
// (T-193). Keeps state words, clock times, context-window labels and router model parsing consistent.
import type { Status } from "../ui";
import type {
  ApiRoutingMode,
  AutoItemView,
  Compression,
  EntryView,
  KeyView,
  OwnLimit,
  ProviderState,
  QuotaBudget,
  QuotaBudgetRow,
  QuotaEntryView,
  QuotaLimit,
  RankingRow,
} from "./api";

export const OPEN_VIEW_EVENT = "hub:open-view";

/** Asks App to switch to the API providers page (e.g. from the empty model menu). */
export function openProvidersView(): void {
  window.dispatchEvent(new CustomEvent<string>(OPEN_VIEW_EVENT, { detail: "providers" }));
}

/** Local clock time for check stamps and retry-after cooldowns, e.g. "7:12 PM". */
export function formatClockTime(ms: number | null | undefined): string {
  if (!ms || !Number.isFinite(ms)) return "";
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

/** When something was checked: "7:04 PM" today, "Dec 27, 7:04 PM" before, as results outlive a restart. */
export function formatCheckedAt(ms: number | null | undefined, now = Date.now()): string {
  const time = formatClockTime(ms);
  if (!time || !ms) return "";
  const date = new Date(ms);
  if (date.toDateString() === new Date(now).toDateString()) return time;
  return `${date.toLocaleDateString("en-US", { month: "short", day: "numeric" })}, ${time}`;
}

/** Short context-window label for model rows and the model menu, e.g. "1M" or "128K". */
export function formatContextWindow(tokens: number | null | undefined): string {
  if (!tokens || tokens <= 0) return "";
  if (tokens >= 1_000_000) {
    const m = tokens / 1_000_000;
    return `${Number.isInteger(m) ? m : m.toFixed(1).replace(/\.0$/, "")}M`;
  }
  if (tokens >= 1_000) return `${Math.round(tokens / 1_000)}K`;
  return String(tokens);
}

/** Turns a catalog field key like "account_id" into a sentence-case label ("Account ID"). */
export function fieldLabel(key: string): string {
  if (key === "account_id") return "Account ID";
  const words = key
    .split(/[_-]+/)
    .filter(Boolean)
    .map((w, i) => {
      const lower = w.toLowerCase();
      if (lower === "id" || lower === "url" || lower === "api") return lower.toUpperCase();
      return i === 0 ? lower[0].toUpperCase() + lower.slice(1) : lower;
    });
  return words.join(" ") || key;
}

/** Maps a provider/key/auto state to the hub StatusDot status token. */
export function providerStateStatus(state: ProviderState): Status {
  switch (state) {
    case "working":
      return "done";
    case "limited":
      return "review";
    case "failed":
      return "failed";
    case "unchecked":
      return "idle";
    case "off":
      return "queued";
  }
}

/** One-line status summary for an added provider row. */
export function entryStatusText(entry: EntryView): string {
  if (!entry.enabled || entry.state === "off") return "Off";
  if (entry.state === "failed") return entry.detail || "Key refused";
  if (entry.state === "limited") {
    const back = formatClockTime(entry.retryAt);
    return back ? `Limit reached, back at ${back}` : entry.detail || "Limit reached";
  }
  if (entry.state === "unchecked") return entry.detail || "Not checked yet";
  const models = `${entry.modelsOn} ${entry.modelsOn === 1 ? "model" : "models"} on`;
  return entry.keys.length > 1 ? `${models}, ${entry.keys.length} keys` : models;
}

/** One-line status text for one key row inside ProviderDetails. */
export function keyStatusText(key: KeyView): string {
  if (!key.enabled || key.state === "off") return "Off";
  if (key.state === "failed") return key.detail || "Key refused";
  if (key.state === "limited") {
    const back = formatClockTime(key.retryAt);
    return back ? `Limit reached, back at ${back}` : key.detail || "Limit reached";
  }
  if (key.state === "unchecked") return key.detail || "Not checked yet";
  return "Working";
}

/** One-line status text for one row on the Central API manual order list. */
export function autoStatusText(item: AutoItemView): string {
  if (!item.enabled || item.state === "off") return "Off";
  if (item.state === "failed") return item.detail || "Key refused";
  if (item.state === "limited") {
    const back = formatClockTime(item.retryAt);
    return back ? `Back at ${back}` : item.detail || "Limit reached";
  }
  if (item.next) return "Next";
  if (item.state === "unchecked") return item.detail || "Not checked";
  return "Ready";
}

/** Splits a router model id ("google/gemini-3.5-flash" or "auto") into provider id and model name. */
export function parseRouterModel(model: string): { entryId: string | null; modelName: string } {
  const trimmed = model.trim();
  if (!trimmed || trimmed.toLowerCase() === "auto") return { entryId: null, modelName: "Central API" };
  const slash = trimmed.indexOf("/");
  if (slash <= 0) return { entryId: null, modelName: trimmed };
  return { entryId: trimmed.slice(0, slash), modelName: trimmed.slice(slash + 1) };
}

/** Whether a ranking row can answer requests right now (limited, failed and off rows sit dimmed at the end). */
export function canRankingRowAnswer(row: Pick<RankingRow, "state">): boolean {
  return row.state === "working" || row.state === "unchecked";
}

/** Converts a 0 to 1 ranking share into a whole 0 to 100 number and bar value, or "None"/"New" when absent. */
export function formatRankingMetric(
  share: number | null,
  kind: "quality" | "reliability" | "speed",
): { text: string; value: number } {
  if (share === null || !Number.isFinite(share)) {
    return { text: kind === "quality" ? "None" : "New", value: 0 };
  }
  const value = Math.round(Math.min(1, Math.max(0, share)) * 100);
  return { text: String(value), value };
}

/** Converts a 0 to 1 overall score share into a whole 0 to 100 display string. */
export function formatRankingScore(share: number): string {
  if (!Number.isFinite(share)) return "0";
  return String(Math.round(Math.min(1, Math.max(0, share)) * 100));
}

/**
 * Picks the StatusDot status and words for a Central API ranking row in T-195 priority order:
 * Next, limited ("Back at ..."), failed detail, low quota (<20%), unknown quality, unmeasured, Ready.
 */
export function rankingRowState(
  row: Pick<RankingRow, "next" | "state" | "detail" | "retryAt" | "quotaLeft" | "quality" | "reliability" | "speed">,
): { status: Status; text: string } {
  if (row.next) return { status: "done", text: "Next" };
  if (row.state === "limited") {
    const back = formatClockTime(row.retryAt);
    return { status: "review", text: back ? `Back at ${back}` : row.detail || "Limit reached" };
  }
  if (row.state === "failed") return { status: "failed", text: row.detail || "Key refused" };
  if (row.state === "off") return { status: "queued", text: "Off" };
  if (row.quotaLeft !== null && Number.isFinite(row.quotaLeft) && row.quotaLeft < 0.2) {
    const pct = Math.round(Math.min(1, Math.max(0, row.quotaLeft)) * 100);
    return { status: "review", text: `${pct}% of its quota left` };
  }
  if (row.quality === null) return { status: "queued", text: "No public quality score" };
  if (row.reliability === null || row.speed === null) return { status: "queued", text: "Not measured yet" };
  return { status: "done", text: "Ready" };
}

/** Explanation line under the ranking table naming the active mode's score weights. */
export function rankingWeightsNote(mode: "best" | "fastest"): string {
  const source =
    " Quality is from Artificial Analysis tests, else Design Arena votes, both in OpenRouter's public model list.";
  if (mode === "fastest") {
    return (
      "Score combines public quality (15%), your reliability (25%) and speed (60%) over the last 7 days, reduced for models that often fail or have less than 20% quota left." +
      source
    );
  }
  return (
    "Score combines public quality (50%), your reliability (30%) and speed (20%) over the last 7 days, reduced for models that often fail or have less than 20% quota left." +
    source
  );
}

/** Headline ("Next: <model>") and mode description shown at the top of the Central API tab. */
export function rankingHeadline(
  mode: ApiRoutingMode,
  rows: readonly RankingRow[],
  auto: readonly AutoItemView[],
): { title: string; subtitle: string } {
  if (mode === "order") {
    const next = auto.find((a) => a.next)?.model ?? null;
    return {
      title: next ? `Next: ${next}` : "No model ready right now",
      subtitle:
        "Choose Central API as the model and it uses the first one here with quota left. Drag or use the arrow keys to change the order.",
    };
  }
  const next = rows.find((r) => r.next)?.model ?? null;
  return {
    title: next ? `Next: ${next}` : "No model ready right now",
    subtitle:
      "Choose Central API as the model and it uses the one with the highest score that can answer. A chat stays on its model.",
  };
}

/** Most recent `checkedAt` timestamp across all entries, or null when none has been checked. */
export function latestCheckedAt(entries: readonly EntryView[]): number | null {
  let latest: number | null = null;
  for (const e of entries) {
    if (e.checkedAt && (latest === null || e.checkedAt > latest)) latest = e.checkedAt;
  }
  return latest;
}

/** Number of entries whose state is `failed`, for the sidebar amber badge. */
export function failedEntryCount(entries: readonly EntryView[]): number {
  return entries.filter((e) => e.state === "failed").length;
}

/** The Compression tab's headline and sentence. Tokens are an estimate: about 4 characters each. */
export function compressionSummary({ savedChars, sentChars }: Compression): { title: string; detail: string } {
  const all = savedChars + sentChars;
  if (all === 0) return { title: "Nothing sent yet", detail: "Savings show up here once you use an API provider." };
  const tokens = (chars: number) => formatContextWindow(Math.round(chars / 4)) || "0";
  const share = (savedChars / all) * 100;
  const pct = share > 0 && share < 1 ? "Under 1%" : `${Math.round(share)}%`;
  return {
    title: `${pct} less sent so far`,
    detail: `About ${tokens(savedChars)} of ${tokens(all)} tokens left out.`,
  };
}

export type QuotaRange = "today" | "30d";

const DAY_MS = 24 * 60 * 60 * 1000;

/** Start timestamp for the Quota tab's range: local midnight for Today, or 30 days ago. */
export function quotaSinceMs(range: QuotaRange, now = Date.now()): number {
  if (range === "30d") return now - 30 * DAY_MS;
  const d = new Date(now);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

/** Comma-separated whole-number count for requests on the Quota tab, e.g. "1,000". */
export function formatQuotaCount(n: number): string {
  return Math.max(0, Math.round(n)).toLocaleString("en-US");
}

/** Compact token count matching the Quota mockup ("18k", "410k", "1.2M", "2.7M"). */
export function formatQuotaTokens(n: number): string {
  const v = Math.max(0, Math.round(n));
  if (v >= 999_500_000) return `${(v / 1_000_000_000).toFixed(1).replace(/\.0$/, "")}B`;
  if (v >= 999_500) return `${(v / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
  if (v >= 10_000) return `${Math.round(v / 1_000)}k`;
  if (v >= 1_000) return `${(v / 1_000).toFixed(1).replace(/\.0$/, "")}k`;
  return String(v);
}

/** Formats a quota reset or block timestamp: clock time under 24 h ("3:00 AM"), else a short date. */
export function formatResetTime(ms: number | null | undefined, now = Date.now()): string {
  if (!ms || !Number.isFinite(ms)) return "";
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) return "";
  if (ms - now < DAY_MS) return formatClockTime(ms);
  return date.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

export type QuotaMetricKind = "requests" | "tokens";

export interface QuotaMetricDisplay {
  lead: string;
  rest: string;
  exhaustedText: string;
  bar: { value: number; max: number; ariaLabel: string } | null;
}

/**
 * Formats one requests or tokens cell on the Quota tab (provider, key or model row).
 * Handles Today vs 30 days, provider vs owner limits, limit=0, perModel, and clamping bars at 100%.
 */
export function quotaMetricDisplay(
  kind: QuotaMetricKind,
  count: number,
  limit: QuotaLimit | null,
  options: { showLimits: boolean; perModel?: boolean },
): QuotaMetricDisplay {
  const fmt = kind === "tokens" ? formatQuotaTokens : formatQuotaCount;
  const unitFor = (n: number) =>
    kind === "tokens" ? (n === 1 ? "token" : "tokens") : n === 1 ? "request" : "requests";

  if (!options.showLimits) {
    return { lead: fmt(count), rest: unitFor(count), exhaustedText: "", bar: null };
  }

  if (limit !== null && limit.limit === 0) {
    if (count > 0) {
      return { lead: fmt(count), rest: `${unitFor(count)}, not in this plan`, exhaustedText: "", bar: null };
    }
    return { lead: "", rest: "not in this plan", exhaustedText: "", bar: null };
  }

  if (limit !== null && limit.limit > 0) {
    const lead = fmt(limit.used);
    const monthNote = limit.period === "month" ? " this month" : "";
    const ownerNote = limit.source === "owner" ? ", your limit" : "";
    const exhausted = limit.used >= limit.limit;
    const rest = `of ${fmt(limit.limit)} ${unitFor(limit.limit)}${monthNote}${ownerNote}`;
    const exhaustedText = exhausted ? ", used up" : "";
    const labelPrefix = kind === "tokens" ? "Tokens" : "Requests";
    return {
      lead,
      rest,
      exhaustedText,
      bar: {
        value: Math.min(limit.limit, Math.max(0, limit.used)),
        max: limit.limit,
        ariaLabel: `${labelPrefix}: ${lead} ${rest}${exhaustedText}`,
      },
    };
  }

  const reason = options.perModel ? "limits per model" : "no limit given";
  return { lead: fmt(count), rest: `${unitFor(count)}, ${reason}`, exhaustedText: "", bar: null };
}

export interface QuotaSummary {
  title: string;
  detail: string;
}

/** The Quota tab's headline and the sentence under it; what is left is `QuotaBudget`'s. */
export function quotaSummary(entries: readonly QuotaEntryView[], range: QuotaRange): QuotaSummary {
  let totalTokens = 0;
  let totalRequests = 0;
  let usedProviders = 0;

  for (const e of entries) {
    totalTokens += e.tokens;
    totalRequests += e.requests;
    if (e.requests > 0 || e.tokens > 0) usedProviders++;
  }

  const periodWord = range === "today" ? "today" : "in 30 days";
  const nothingUsed = totalTokens === 0 && totalRequests === 0;
  const title = nothingUsed
    ? `Nothing used ${periodWord}`
    : `${formatQuotaTokens(totalTokens)} ${totalTokens === 1 ? "token" : "tokens"} used ${periodWord}`;

  const parts: string[] = [];
  if (!nothingUsed) {
    parts.push(
      `${formatQuotaCount(totalRequests)} ${totalRequests === 1 ? "request" : "requests"} over ${usedProviders} ${usedProviders === 1 ? "provider" : "providers"}.`,
    );
  }

  if (parts.length === 0) {
    parts.push("Requests and tokens show up here once you use an API provider.");
  }

  return {
    title,
    detail: parts.join(" "),
  };
}

/** Parses an optional whole number above 0 from the "Set a limit" dialog inputs. */
export function parsePositiveWholeNumber(raw: string): { value: number | null; error: string | null } {
  const trimmed = raw.trim();
  if (!trimmed) return { value: null, error: null };
  const cleaned = trimmed.replace(/[,_\s]/g, "");
  if (!/^\d+$/.test(cleaned)) return { value: null, error: "Enter a whole number above 0." };
  const n = Number(cleaned);
  if (!Number.isSafeInteger(n) || n <= 0) return { value: null, error: "Enter a whole number above 0." };
  return { value: n, error: null };
}

/** Inserts, updates or removes one model's OwnLimit while keeping "All models" (null) first. */
export function mergeOwnLimit(existing: readonly OwnLimit[], draft: OwnLimit): OwnLimit[] {
  const target = draft.model?.trim() ? draft.model.trim() : null;
  const rest = existing.filter((l) => (l.model?.trim() || null) !== target);
  const next =
    draft.requests !== null || draft.tokens !== null
      ? [...rest, { model: target, requests: draft.requests, tokens: draft.tokens }]
      : rest;
  return next.sort((a, b) => {
    if (a.model === null && b.model !== null) return -1;
    if (a.model !== null && b.model === null) return 1;
    return (a.model ?? "").localeCompare(b.model ?? "");
  });
}

/** One-line summary of an owner-defined daily limit for the "Set a limit" dialog list. */
export function formatOwnLimitSummary(limit: OwnLimit): string {
  const parts: string[] = [];
  if (limit.requests !== null) {
    parts.push(`${formatQuotaCount(limit.requests)} ${limit.requests === 1 ? "request" : "requests"}/day`);
  }
  if (limit.tokens !== null) {
    parts.push(`${formatQuotaTokens(limit.tokens)} ${limit.tokens === 1 ? "token" : "tokens"}/day`);
  }
  return parts.join(", ");
}

export type BudgetPeriod = "today" | "month";

/** What a budget row stands for. */
export function budgetRowName(row: Pick<QuotaBudgetRow, "covers">): string {
  if (row.covers === "freeModels") return "All free models";
  return row.covers === "key" ? "All models" : row.covers.model;
}

/** The headline of the tokens left: "576k tokens left", "73% of 785k, 209k used". */
export function budgetTotal(rows: readonly QuotaBudgetRow[], period: BudgetPeriod): { lead: string; rest: string } {
  const used = rows.reduce((n, r) => n + r[period].used, 0);
  const left = rows.reduce((n, r) => n + r[period].left, 0);
  const all = used + left;
  // An estimate anywhere makes the sum one; so does counting the days to come.
  const about = left > 0 && (period === "month" || rows.some((r) => r.basis === "estimate" && r[period].left > 0));
  // Never "100%" once something was used, nor "0%" while something is left.
  const exact = all > 0 ? (100 * left) / all : 0;
  const pct = left > 0 && exact < 1 ? "under 1" : used > 0 && exact > 99 ? "over 99" : String(Math.round(exact));
  return {
    lead: `${about ? "About " : ""}${formatQuotaTokens(left)} ${left === 1 ? "token" : "tokens"} left`,
    rest: `${pct}% of ${formatQuotaTokens(all)}, ${formatQuotaTokens(used)} used`,
  };
}

/** What a whole month gives over all limits, used or not. */
export function budgetFullMonth(rows: readonly QuotaBudgetRow[]): string {
  return formatQuotaTokens(rows.reduce((n, r) => n + r.fullMonth, 0));
}

/** One provider's switched-on models whose limit isn't known. */
export function unknownText({ entryName, models }: QuotaBudget["unknownBy"][number]): string {
  const more = models === 1 ? "1 more model" : `${formatQuotaCount(models)} more models`;
  return `${entryName}: ${more} you can use, limit not known yet`;
}

/** The amounts of one budget row. */
export function budgetRowText(
  row: QuotaBudgetRow,
  period: BudgetPeriod,
  now: number,
): { left: string; requests: string; usedUp: string } {
  if (period === "today" && row[period].left === 0) {
    const back = formatResetTime(row.backAt, now);
    return { left: "", requests: "", usedUp: back ? `Used up, back at ${back}` : "Used up" };
  }
  const { used, left } = row[period];
  const about = row.basis === "estimate" ? "about " : "";
  const r = period === "today" ? row.requests : null;
  return {
    left: `${about}${formatQuotaTokens(left)} of ${formatQuotaTokens(used + left)}`,
    requests: r ? `${formatQuotaCount(r.left)} of ${formatQuotaCount(r.used + r.left)} requests` : "",
    usedUp: "",
  };
}

/** Where the numbers come from and what they leave out. */
export function budgetNote(budget: QuotaBudget): string {
  const has = (basis: QuotaBudgetRow["basis"]) => budget.rows.some((r) => r.basis === basis);
  const parts: string[] = [];
  if (has("published")) {
    const date = new Date(`${budget.checked}T12:00:00`);
    const day = Number.isNaN(date.getTime())
      ? budget.checked
      : date.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
    parts.push(`Limits a provider hasn't told Central are from its own page, checked ${day}.`);
  }
  if (has("estimate"))
    parts.push(
      '"About" is an estimate: requests count as what you use per request, or as a short chat of 1,000 tokens.',
    );
  if (budget.rows.some((r) => r.entryId === "cloudflare" && typeof r.covers === "string"))
    parts.push("Cloudflare's daily neurons are turned into tokens by its price per model.");
  if (budget.unknown > 0)
    parts.push(
      budget.unknown === 1
        ? "1 more model has no known limit and isn't counted."
        : `${formatQuotaCount(budget.unknown)} more models have no known limit and aren't counted.`,
    );
  if (budget.notInPlan > 0)
    parts.push(budget.notInPlan === 1 ? "1 isn't in your plan." : `${budget.notInPlan} aren't in your plan.`);
  return parts.join(" ");
}
