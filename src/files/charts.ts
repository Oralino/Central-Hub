// Chart blocks (T-089): the fenced ```chart format, its validation, and the geometry the SVG
// chart draws from. Pure, no imports, so `npm test` covers it with plain Node.
//
//   ```chart
//   {"type":"bar","title":"Failed webhooks per day","subtitle":"Last 7 days",
//    "labels":["Mon","Tue"],"series":[{"name":"Failed","values":[312,230]}]}
//   ```
// or, for one series, `"data":[{"label":"Mon","value":312}]`. `type` is bar, line or pie.

export type ChartType = "bar" | "line" | "pie";

export interface ChartSpec {
  type: ChartType;
  title?: string;
  subtitle?: string;
  unit?: string;
  labels: string[];
  series: { name: string; values: number[] }[];
}

export type ChartParse =
  | { ok: true; spec: ChartSpec }
  /** `table` is whatever could be read, shown instead of the chart with `reason` as a note. */
  | { ok: false; reason: string; table: string[][] | null };

export const MAX_POINTS = 60;
export const MAX_SERIES = 6;

function num(v: unknown): number {
  if (typeof v === "number") return v;
  if (typeof v === "string") return Number.parseFloat(v.replace(/[,\s$€£%]/g, ""));
  return NaN;
}

const str = (v: unknown) => (typeof v === "string" ? v : typeof v === "number" ? String(v) : "");

/** Rows of what a spec says, for the fallback table and "Show data". */
export function specTable(spec: Pick<ChartSpec, "labels" | "series">): string[][] {
  const head = ["", ...spec.series.map((s) => s.name)];
  const rows = spec.labels.map((l, i) => [
    l,
    ...spec.series.map((s) => (s.values[i] === undefined ? "" : String(s.values[i]))),
  ]);
  return [head, ...rows];
}

export function parseChart(source: string): ChartParse {
  let raw: unknown;
  try {
    raw = JSON.parse(source);
  } catch {
    return { ok: false, reason: "The chart block isn't valid JSON, so here is its text.", table: null };
  }
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return { ok: false, reason: "The chart block needs a JSON object with a type and data.", table: null };
  }
  const o = raw as Record<string, unknown>;
  const labels: string[] = [];
  const series: { name: string; values: number[] }[] = [];
  let bad = 0;

  if (Array.isArray(o.data)) {
    const values: number[] = [];
    for (const d of o.data) {
      const r = (d ?? {}) as Record<string, unknown>;
      labels.push(str(r.label ?? r.name ?? r.x));
      const n = num(r.value ?? r.y);
      if (!Number.isFinite(n)) bad++;
      values.push(n);
    }
    series.push({ name: str(o.name) || "Value", values });
  } else if (Array.isArray(o.labels) && Array.isArray(o.series)) {
    labels.push(...o.labels.map(str));
    for (const s of o.series) {
      const r = (s ?? {}) as Record<string, unknown>;
      const vals = Array.isArray(r.values) ? r.values : Array.isArray(r.data) ? r.data : [];
      const values = vals.map(num);
      bad += values.filter((n) => !Number.isFinite(n)).length;
      series.push({ name: str(r.name) || `Series ${series.length + 1}`, values });
    }
  } else {
    return { ok: false, reason: "The chart block has no data: give it `labels` and `series`, or `data`.", table: null };
  }

  const table = labels.length
    ? specTable({
        labels,
        series: series.map((s) => ({
          ...s,
          values: s.values.map((v) => (Number.isFinite(v) ? v : (undefined as unknown as number))),
        })),
      })
    : null;
  const fail = (reason: string) => ({ ok: false as const, reason, table });

  const type = o.type;
  if (type !== "bar" && type !== "line" && type !== "pie") {
    return fail(
      `The chart type must be bar, line or pie${typeof type === "string" ? `, not "${type}"` : ""}, so here is the table.`,
    );
  }
  if (!labels.length || !series.length) return fail("The chart has no data points, so here is what it contained.");
  if (labels.length > MAX_POINTS)
    return fail(`The chart has ${labels.length} points; at most ${MAX_POINTS} are drawn, so here is the table.`);
  if (series.length > MAX_SERIES)
    return fail(`The chart has ${series.length} series; at most ${MAX_SERIES} are drawn, so here is the table.`);
  if (bad) return fail("Some values aren't numbers, so here is the table instead of the chart.");
  if (series.some((s) => s.values.length !== labels.length)) {
    return fail("A series has a different number of values than there are labels, so here is the table.");
  }
  if (type === "pie") {
    if (series.length > 1) return fail("A pie chart takes one series, so here is the table.");
    if (series[0].values.some((v) => v < 0))
      return fail("A pie chart can't show negative values, so here is the table.");
    if (series[0].values.every((v) => v === 0)) return fail("Every value is zero, so there is no pie to draw.");
  }
  return {
    ok: true,
    spec: {
      type,
      ...(typeof o.title === "string" ? { title: o.title } : {}),
      ...(typeof o.subtitle === "string" ? { subtitle: o.subtitle } : {}),
      ...(typeof o.unit === "string" ? { unit: o.unit } : {}),
      labels,
      series,
    },
  };
}

/** Splits a Mermaid list `[a, "b, c", 3]` into its items, quotes removed. */
function mermaidList(raw: string): string[] {
  const out: string[] = [];
  const re = /\s*("([^"]*)"|[^,]+)\s*(,|$)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(raw)) && m[0] !== "") out.push((m[2] ?? m[1]).trim());
  return out;
}

/**
 * A Mermaid `xychart-beta` (T-121), which some models write for a chart, read as a ```chart spec so
 * every chat draws charts the same way. Bars and lines become series (a chart with any bar is a bar
 * chart). Null when it isn't an xychart with an x-axis list and at least one series.
 */
export function mermaidChart(source: string): ChartParse | null {
  const lines = source
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith("%%"));
  if (!lines.length || !/^xychart(-beta)?\b/i.test(lines[0])) return null;
  let title: string | undefined;
  let labels: string[] | null = null;
  let hasBar = false;
  const series: { name: string; values: unknown[] }[] = [];
  for (const l of lines.slice(1)) {
    const t = /^title\s+"?([^"]*)"?$/i.exec(l);
    if (t) title = t[1].trim();
    const x = /^x-axis\b.*\[(.*)\]\s*$/i.exec(l);
    if (x) labels = mermaidList(x[1]);
    const s = /^(bar|line)\b(?:\s+"([^"]*)")?\s*\[(.*)\]\s*$/i.exec(l);
    if (s) {
      if (s[1].toLowerCase() === "bar") hasBar = true;
      series.push({ name: s[2] ?? `Series ${series.length + 1}`, values: mermaidList(s[3]) });
    }
  }
  if (!labels || !series.length) return null;
  // One unnamed series: "Value", as a ```chart block's `data` form names it.
  if (series.length === 1 && /^Series \d+$/.test(series[0].name)) series[0].name = "Value";
  return parseChart(JSON.stringify({ type: hasBar ? "bar" : "line", title, labels, series }));
}

// ---------------------------------------------------------------------------------------
// Geometry

/** A round axis maximum and its tick values: 0 to `max` in 3 to 6 steps. */
export function niceScale(min: number, max: number): { lo: number; hi: number; ticks: number[] } {
  const lo = Math.min(0, min);
  let hi = Math.max(0, max);
  if (hi === lo) hi = lo + 1;
  const span = hi - lo;
  const rough = span / 4;
  const pow = 10 ** Math.floor(Math.log10(rough));
  const f = rough / pow;
  const step = (f <= 1 ? 1 : f <= 2 ? 2 : f <= 2.5 ? 2.5 : f <= 5 ? 5 : 10) * pow;
  const top = Math.ceil(hi / step) * step;
  const bottom = Math.floor(lo / step) * step;
  const ticks: number[] = [];
  for (let v = bottom; v <= top + step / 1000; v += step) ticks.push(Number(v.toPrecision(12)));
  return { lo: bottom, hi: top, ticks };
}

/** Compact numbers for labels: 1204 -> 1,204; 12400 -> 12.4k; 0.5 -> 0.5. */
export function fmt(n: number): string {
  const a = Math.abs(n);
  if (a >= 1_000_000) return `${trimZero((n / 1_000_000).toFixed(1))}M`;
  if (a >= 10_000) return `${trimZero((n / 1000).toFixed(1))}k`;
  if (Number.isInteger(n)) return n.toLocaleString("en-US");
  return trimZero(n.toFixed(a < 1 ? 2 : 1));
}

const trimZero = (s: string) => s.replace(/\.0+$|(\.\d*?)0+$/, "$1");

/**
 * Which category labels to draw so none overlap: every `step`-th, as wide as a slot allows.
 * `slot` is the width available to one label in px, `charPx` the width of one character.
 */
export function labelPlan(labels: string[], width: number, charPx = 7): { step: number; maxChars: number } {
  const n = Math.max(1, labels.length);
  const slot = width / n;
  const longest = labels.reduce((m, l) => Math.max(m, l.length), 1);
  const need = Math.min(longest, 12) * charPx + 8;
  const step = Math.max(1, Math.ceil(need / Math.max(slot, 1)));
  const maxChars = Math.max(3, Math.floor((slot * step - 8) / charPx));
  return { step, maxChars };
}

export function truncate(s: string, max: number): string {
  return s.length <= max ? s : `${s.slice(0, Math.max(1, max - 1))}…`;
}

export interface Slice {
  label: string;
  value: number;
  share: number;
  /** SVG path of the slice, centred at (cx, cy). */
  path: string;
  /** Where its label sits, just outside the ring. */
  mid: { x: number; y: number; anchor: "start" | "end" | "middle" };
  start: number;
  end: number;
}

/** Slices of a pie (or ring when `inner` > 0), starting at 12 o'clock, clockwise. */
export function pieSlices(labels: string[], values: number[], cx: number, cy: number, r: number, inner = 0): Slice[] {
  const total = values.reduce((a, b) => a + b, 0);
  if (total <= 0) return [];
  let angle = -Math.PI / 2;
  const pt = (a: number, rad: number) => [cx + rad * Math.cos(a), cy + rad * Math.sin(a)] as const;
  const out: Slice[] = [];
  values.forEach((v, i) => {
    if (v <= 0) return;
    const share = v / total;
    const a0 = angle;
    const a1 = angle + share * Math.PI * 2;
    angle = a1;
    const mid = (a0 + a1) / 2;
    const [x0, y0] = pt(a0, r);
    const [x1, y1] = pt(Math.min(a1, a0 + Math.PI * 2 - 1e-4), r);
    const large = a1 - a0 > Math.PI ? 1 : 0;
    const outer = `M ${x0.toFixed(2)} ${y0.toFixed(2)} A ${r} ${r} 0 ${large} 1 ${x1.toFixed(2)} ${y1.toFixed(2)}`;
    let path: string;
    if (inner > 0) {
      const [ix1, iy1] = pt(Math.min(a1, a0 + Math.PI * 2 - 1e-4), inner);
      const [ix0, iy0] = pt(a0, inner);
      path = `${outer} L ${ix1.toFixed(2)} ${iy1.toFixed(2)} A ${inner} ${inner} 0 ${large} 0 ${ix0.toFixed(2)} ${iy0.toFixed(2)} Z`;
    } else path = `${outer} L ${cx} ${cy} Z`;
    const [mx, my] = pt(mid, r + 12);
    const cos = Math.cos(mid);
    out.push({
      label: labels[i] ?? "",
      value: v,
      share,
      path,
      mid: { x: mx, y: my, anchor: Math.abs(cos) < 0.25 ? "middle" : cos > 0 ? "start" : "end" },
      start: a0,
      end: a1,
    });
  });
  return out;
}
