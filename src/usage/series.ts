// Groups the ledger's 15-minute points (UTC) into what the Usage charts show, in the PC's local
// time (T-042, T-157): one slot per hour (Today), day (7 and 30 days, and All up to 60 days) or
// week (longer All ranges), and a weekday x hour heatmap. Used by TokensSection.
import type { UsagePeriod, UsagePoint } from "./api";

const PERIOD_DAYS: Record<Exclude<UsagePeriod, "today" | "all">, number> = { week: 7, month: 30 };
const ALL_DAYS_MAX = 60;

/** Monday first, as Windows shows weeks in most locales. */
export const WEEKDAY_LABELS = ["M", "T", "W", "T", "F", "S", "S"];
export const WEEKDAY_NAMES = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

export interface Slot {
  /** Axis label ("Nov 25", "14:00"). */
  label: string;
  /** Tooltip heading ("Tue, Nov 25"). */
  title: string;
  input: number;
  output: number;
  /** Tokens by row of the breakdown. */
  byItem: Map<string, number>;
}

export type SlotUnit = "hour" | "day" | "week";

const dayKey = (d: Date) => `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
const mondayIndex = (d: Date) => (d.getDay() + 6) % 7;
const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
const shortDate = (d: Date) => d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
const longDate = (d: Date) => d.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" });
const hourText = (h: number) => `${String(h).padStart(2, "0")}:00`;
const slot = (label: string, title: string): Slot => ({ label, title, input: 0, output: 0, byItem: new Map() });

/** The local days from `first` through today, stepping by calendar day (DST-safe). */
function daysFrom(first: Date, now: Date): Date[] {
  const days: Date[] = [];
  const end = startOfDay(now).getTime();
  for (let d = first; d.getTime() <= end; d = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1)) days.push(d);
  return days;
}

/** The empty slots of a period and the slot each moment falls in (undefined: outside it). */
function layout(points: UsagePoint[], period: UsagePeriod, now: Date) {
  const today = startOfDay(now);
  if (period === "today") {
    const slots = Array.from({ length: 24 }, (_, h) => slot(hourText(h), `Today ${hourText(h)}`));
    const at = (d: Date) => (d.getTime() >= today.getTime() ? slots[d.getHours()] : undefined);
    return { slots, unit: "hour" as SlotUnit, at };
  }
  const first =
    period === "all"
      ? startOfDay(new Date(points.reduce((min, p) => Math.min(min, p.startMs), now.getTime())))
      : new Date(today.getFullYear(), today.getMonth(), today.getDate() - PERIOD_DAYS[period] + 1);
  const days = daysFrom(first, now);
  const byWeek = period === "all" && days.length > ALL_DAYS_MAX;
  const slots: Slot[] = [];
  const byDay = new Map<string, Slot>();
  days.forEach((d, i) => {
    const isToday = d.getTime() === today.getTime();
    if (!byWeek) {
      const short = period === "week" ? d.toLocaleDateString(undefined, { weekday: "short" }) : shortDate(d);
      slots.push(slot(isToday ? "Today" : short, longDate(d)));
    } else if (i === 0 || mondayIndex(d) === 0) slots.push(slot(shortDate(d), `Week of ${longDate(d)}`));
    byDay.set(dayKey(d), slots[slots.length - 1]);
  });
  return { slots, unit: (byWeek ? "week" : "day") as SlotUnit, at: (d: Date) => byDay.get(dayKey(d)) };
}

/** Fills the period's slots; `itemOf` names the breakdown row of each group (`breakdown`). */
export function buildSlots(
  points: UsagePoint[],
  itemOf: string[],
  period: UsagePeriod,
  now = new Date(),
): { slots: Slot[]; unit: SlotUnit } {
  const { slots, unit, at } = layout(points, period, now);
  for (const p of points) {
    const s = at(new Date(p.startMs));
    if (!s) continue;
    s.input += p.inputTokens;
    s.output += p.outputTokens;
    const id = itemOf[p.group];
    s.byItem.set(id, (s.byItem.get(id) ?? 0) + p.inputTokens + p.outputTokens);
  }
  return { slots, unit };
}

/** 7 rows (Monday first) x 24 hours of tokens, for one breakdown row or all of them, and the peak. */
export function buildHeat(points: UsagePoint[], itemOf: string[], only: string | null) {
  const heat = Array.from({ length: 7 }, () => Array<number>(24).fill(0));
  for (const p of points) {
    if (only !== null && itemOf[p.group] !== only) continue;
    const d = new Date(p.startMs);
    heat[mondayIndex(d)][d.getHours()] += p.inputTokens + p.outputTokens;
  }
  let busiest: { day: number; hour: number; tokens: number } | null = null;
  for (let day = 0; day < 7; day++)
    for (let hour = 0; hour < 24; hour++) {
      const tokens = heat[day][hour];
      if (tokens > (busiest?.tokens ?? 0)) busiest = { day, hour, tokens };
    }
  return { heat, busiest };
}
