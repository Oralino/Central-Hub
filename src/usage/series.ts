// Groups the ledger's 15-minute buckets (UTC) into what the Usage charts show, in the PC's
// local time (T-041): token bars per hour (Today), per day (7 and 30 days, and All up to 60
// days) or per week (longer All ranges), and a weekday x hour heatmap of total tokens.
import type { TokenBucket } from "../ui";
import type { UsageBucket, UsagePeriod } from "./api";
import { todayStartMs } from "./api";

const PERIOD_DAYS: Record<Exclude<UsagePeriod, "today" | "all">, number> = { week: 7, month: 30 };
const ALL_DAYS_MAX = 60;

/** Monday first, as Windows shows weeks in most locales. */
export const WEEKDAY_LABELS = ["M", "T", "W", "T", "F", "S", "S"];
export const WEEKDAY_NAMES = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

export type UsageCharts = {
  bars: TokenBucket[];
  /** "by hour", "by day" or "by week", for the section header. */
  unit: "hour" | "day" | "week";
  /** 7 rows (Monday first) x 24 hours of input plus output tokens. */
  heat: number[][];
  busiest: { day: number; hour: number; tokens: number } | null;
  /** Buckets with any tokens, and how many buckets there are, for "12 of 30 days active". */
  activeBars: number;
};

const dayKey = (d: Date) => `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
const mondayIndex = (d: Date) => (d.getDay() + 6) % 7;
const shortDate = (d: Date) => d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
const longDate = (d: Date) => d.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" });
const hourText = (h: number) => `${String(h).padStart(2, "0")}:00`;

function startOfLocalDay(ms: number): Date {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate());
}

/** The local days from `first` through today, stepping by calendar day (DST-safe). */
function daysFrom(first: Date, now: Date): Date[] {
  const days: Date[] = [];
  const end = startOfLocalDay(now.getTime()).getTime();
  for (let d = new Date(first); d.getTime() <= end; d = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1)) {
    days.push(d);
  }
  return days;
}

export function buildUsageCharts(buckets: UsageBucket[], period: UsagePeriod, now = new Date()): UsageCharts {
  const heat = Array.from({ length: 7 }, () => Array<number>(24).fill(0));
  for (const b of buckets) {
    const d = new Date(b.startMs);
    heat[mondayIndex(d)][d.getHours()] += b.inputTokens + b.outputTokens;
  }
  let busiest: UsageCharts["busiest"] = null;
  heat.forEach((row, day) =>
    row.forEach((tokens, hour) => {
      if (tokens > 0 && (!busiest || tokens > busiest.tokens)) busiest = { day, hour, tokens };
    }),
  );

  const { bars, unit } = period === "today" ? hourBars(buckets, now) : dayOrWeekBars(buckets, period, now);
  const activeBars = bars.filter((b) => b.input + b.output > 0).length;
  return { bars, unit, heat, busiest, activeBars };
}

function hourBars(buckets: UsageBucket[], now: Date): { bars: TokenBucket[]; unit: "hour" } {
  const start = todayStartMs(now);
  const bars: TokenBucket[] = Array.from({ length: 24 }, (_, h) => ({
    label: hourText(h),
    title: `Today ${hourText(h)}`,
    input: 0,
    output: 0,
  }));
  for (const b of buckets) {
    if (b.startMs < start) continue;
    const bar = bars[new Date(b.startMs).getHours()];
    bar.input += b.inputTokens;
    bar.output += b.outputTokens;
  }
  return { bars, unit: "hour" };
}

function dayOrWeekBars(
  buckets: UsageBucket[],
  period: Exclude<UsagePeriod, "today">,
  now: Date,
): { bars: TokenBucket[]; unit: "day" | "week" } {
  const today = startOfLocalDay(now.getTime());
  const first =
    period === "all"
      ? startOfLocalDay(buckets.length > 0 ? Math.min(...buckets.map((b) => b.startMs)) : now.getTime())
      : new Date(today.getFullYear(), today.getMonth(), today.getDate() - PERIOD_DAYS[period] + 1);
  const days = daysFrom(first, now);

  const byDay = new Map<string, { input: number; output: number }>();
  for (const b of buckets) {
    const key = dayKey(new Date(b.startMs));
    const t = byDay.get(key) ?? { input: 0, output: 0 };
    t.input += b.inputTokens;
    t.output += b.outputTokens;
    byDay.set(key, t);
  }
  const dayBars: TokenBucket[] = days.map((d) => {
    const t = byDay.get(dayKey(d)) ?? { input: 0, output: 0 };
    return { label: d.getTime() === today.getTime() ? "Today" : shortDate(d), title: longDate(d), ...t };
  });
  if (period !== "all" || dayBars.length <= ALL_DAYS_MAX) return { bars: dayBars, unit: "day" };

  // Long "All" ranges: one bar per week, starting on the Monday of the first week.
  const weeks: TokenBucket[] = [];
  days.forEach((d, i) => {
    if (i === 0 || mondayIndex(d) === 0) {
      weeks.push({ label: shortDate(d), title: `Week of ${longDate(d)}`, input: 0, output: 0 });
    }
    const w = weeks[weeks.length - 1];
    w.input += dayBars[i].input;
    w.output += dayBars[i].output;
  });
  return { bars: weeks, unit: "week" };
}
