// Pure formatting and status helpers shared by the API providers page, model menu, roster and chats
// (T-193). Keeps state words, clock times, context-window labels and router model parsing consistent.
import type { Status } from "../ui";
import type { AutoItemView, Compression, EntryView, KeyView, ProviderState } from "./api";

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

/** One-line status text for one row on the Auto order screen. */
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
  if (!trimmed || trimmed.toLowerCase() === "auto") return { entryId: null, modelName: "Auto" };
  const slash = trimmed.indexOf("/");
  if (slash <= 0) return { entryId: null, modelName: trimmed };
  return { entryId: trimmed.slice(0, slash), modelName: trimmed.slice(slash + 1) };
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
