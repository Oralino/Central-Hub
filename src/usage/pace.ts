// How far each plan window is used and whether it lasts until it resets (T-157). Pure, so it is
// tested in tests/usage/pace.test.ts. Used by PlanLimits (Usage tab) and Home's Plans box.
import type { ProviderQuota, QuotaPool } from "./api";

/** "plan" is a window of no known length: Grok's, when it names no period or one not listed (T-230). */
export type WindowKind = "5h" | "week" | "month" | "plan";

export interface PlanWindow {
  kind: WindowKind;
  /** Whole percent used, 0 to 100. */
  used: number;
  /** The reset as the provider gave it: an ISO time or the CLI's own words. */
  resets: string | null;
  /** The reset as a time; null when the provider gave only words. */
  resetMs: number | null;
  /** The provider's own word for a "plan" window ("daily"); absent when it gave none. */
  word?: string;
}

export interface PlanLimit {
  key: string;
  /** The quota command's provider id. */
  provider: string;
  /** The pool's own name when the provider has several ("Gemini"), else null. */
  pool: string | null;
  five: PlanWindow | null;
  /** The week, the month on Codex's free plan, or Grok's plan period. */
  long: PlanWindow | null;
}

const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;
const LENGTH_MS: Record<Exclude<WindowKind, "plan">, number> = { "5h": 300 * MINUTE, week: 7 * DAY, month: 30 * DAY };
export const WINDOW_NAME: Record<WindowKind, string> = {
  "5h": "5-hour window",
  week: "weekly window",
  month: "monthly window",
  plan: "plan window",
};
/** A window's name for a sentence or a label, by the provider's word when it has one. */
export const windowName = (w: PlanWindow): string => (w.word ? `${w.word} window` : WINDOW_NAME[w.kind]);

/** A whole percentage from 0 to 100, so the colour always agrees with the number shown. */
export const clampPct = (v: number | null): number | null =>
  v === null || !Number.isFinite(v) ? null : Math.round(Math.max(0, Math.min(100, v)));

/** Amber from 75% used, red from 90%, the same everywhere a plan is shown. */
export function usedLevel(used: number): "ok" | "warning" | "danger" {
  return used >= 90 ? "danger" : used >= 75 ? "warning" : "ok";
}

/** Only an ISO time is read as a time: Date.parse also accepts loose words and guesses. */
function isoMs(raw: string | null): number | null {
  if (!raw || !/^\d{4}-\d{2}-\d{2}T/.test(raw)) return null;
  const ms = Date.parse(raw);
  return Number.isNaN(ms) ? null : ms;
}

function windowOf(kind: WindowKind, remaining: number | null, resets: string | null): PlanWindow | null {
  const left = clampPct(remaining);
  return left === null ? null : { kind, used: 100 - left, resets, resetMs: isoMs(resets) };
}

/** A pool's long window; `longWindow` says whether it is a week (the default), a month or other. */
function longWindowOf(p: QuotaPool): PlanWindow | null {
  const name = p.longWindow || "weekly";
  const kind = name === "weekly" ? "week" : name === "monthly" ? "month" : "plan";
  const window = windowOf(kind, p.weeklyRemainingPct, p.weeklyResets);
  return window && kind === "plan" && name !== "plan" ? { ...window, word: name } : window;
}

/** One limit per plan or model pool that reported a window, Claude Code first (as on Home). */
export function planLimits(quotas: ProviderQuota[]): PlanLimit[] {
  const limits = quotas
    .filter((q) => q.status === "available")
    .flatMap((q) =>
      q.pools.map((p): PlanLimit => ({
        key: `${q.provider}:${p.name}`,
        provider: q.provider,
        pool: q.pools.length > 1 ? p.name.replace(/\s*pool$/i, "") : null,
        five: windowOf("5h", p.fiveHourRemainingPct, p.fiveHourResets),
        long: longWindowOf(p),
      })),
    )
    .filter((l) => l.five || l.long);
  const rank = (l: PlanLimit) => (/^claude/i.test(l.provider) ? 0 : 1);
  return limits.sort((a, b) => rank(a) - rank(b));
}

export const windowsOf = (l: PlanLimit): PlanWindow[] => [l.five, l.long].filter((w) => w !== null);

/** Percent of the window's time that has passed; null without a reset time still ahead. */
export function timeGone(w: PlanWindow, now: number): number | null {
  if (w.kind === "plan" || w.resetMs === null || w.resetMs <= now) return null;
  const gone = 1 - (w.resetMs - now) / LENGTH_MS[w.kind];
  return Math.round(Math.max(0, Math.min(1, gone)) * 100);
}

/**
 * When the window fills at its average rate so far: a time, "lasts" when it resets first, or null
 * when that can't be told (no reset time, or under a tenth of the window has passed).
 */
export function fillsAt(w: PlanWindow, now: number): number | "lasts" | null {
  if (w.kind === "plan" || w.resetMs === null || w.resetMs <= now) return null;
  const passed = LENGTH_MS[w.kind] - (w.resetMs - now);
  if (passed < LENGTH_MS[w.kind] * 0.1) return null;
  if (w.used === 0) return "lasts";
  const at = now + ((100 - w.used) * passed) / w.used;
  return at < w.resetMs ? at : "lasts";
}

/** The window closest to its limit over all plans. */
export function closest(limits: PlanLimit[]): { limit: PlanLimit; window: PlanWindow } | null {
  let top: { limit: PlanLimit; window: PlanWindow } | null = null;
  for (const limit of limits)
    for (const window of windowsOf(limit)) if (!top || window.used > top.window.used) top = { limit, window };
  return top;
}

const time = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

/** A length in as few words as it needs: "13m", "2h 14m", "3 days". */
export function span(ms: number): string {
  const mins = Math.max(1, Math.round(ms / MINUTE));
  if (mins >= 48 * 60) return `${Math.round(mins / 1440)} days`;
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  return [h > 0 && `${h}h`, (m > 0 || h === 0) && `${m}m`].filter(Boolean).join(" ");
}

/** A moment for a sentence: "7:06 PM" within a day, "Sat 8:15 AM" within a week, else "Jan 13". */
export function moment(ms: number, now: number): string {
  if (ms - now < DAY) return time(ms);
  const at = new Date(ms);
  if (ms - now >= 7 * DAY) return at.toLocaleDateString([], { month: "short", day: "numeric" });
  return `${at.toLocaleDateString([], { weekday: "short" })} ${time(ms)}`;
}

/** A reset in as few words as it needs: "in 2h 14m" within a day, else as `moment`; the CLI's own
 * "Resets in 2h" is kept as "in 2h", and text that isn't a time gives null. */
export function resetShort(raw: string | null, now: number): string | null {
  if (!raw) return null;
  const ms = isoMs(raw);
  if (ms === null) return /^resets\s+/i.test(raw) ? raw.replace(/^resets\s+/i, "") : null;
  if (Math.round((ms - now) / MINUTE) <= 0) return "any moment now";
  return ms - now < DAY ? `in ${span(ms - now)}` : moment(ms, now);
}
