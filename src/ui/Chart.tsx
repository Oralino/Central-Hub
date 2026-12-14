// Chart (COMPONENTS.md "Chart", T-089): a bar, line or pie chart from a ```chart block, drawn as
// SVG in the theme's six chart colours (kept apart from the status colours). Category labels are
// thinned and cut so none overlap, and every chart has Copy image and Show data.
import { useEffect, useRef, useState } from "react";
import { fmt, labelPlan, niceScale, pieSlices, specTable, truncate, type ChartSpec } from "../files/charts";
import { svgToPng } from "../files/svgImage";
import { Button } from "./Button";
import { TableFrame, Td, Th } from "./TableFrame";
import { useToast } from "./Toast";

/** Marks of each series: the six chart colours in order (tokens --chart-1 to --chart-6). */
const SERIES: { fill: string; stroke: string; swatch: string; dash: string | undefined }[] = [
  { fill: "fill-chart-1", stroke: "stroke-chart-1", swatch: "bg-chart-1", dash: undefined },
  { fill: "fill-chart-2", stroke: "stroke-chart-2", swatch: "bg-chart-2", dash: "6 4" },
  { fill: "fill-chart-3", stroke: "stroke-chart-3", swatch: "bg-chart-3", dash: "2 3" },
  { fill: "fill-chart-4", stroke: "stroke-chart-4", swatch: "bg-chart-4", dash: "10 3 2 3" },
  { fill: "fill-chart-5", stroke: "stroke-chart-5", swatch: "bg-chart-5", dash: "1 4" },
  { fill: "fill-chart-6", stroke: "stroke-chart-6", swatch: "bg-chart-6", dash: "12 4" },
];

const PIE = SERIES.map((s) => s.fill);
const PIE_SWATCH = SERIES.map((s) => s.swatch);

function useWidth(ref: React.RefObject<HTMLElement | null>, fallback = 520) {
  const [w, setW] = useState(fallback);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setW(Math.max(240, Math.floor(e.contentRect.width))));
    ro.observe(el);
    return () => ro.disconnect();
  }, [ref]);
  return w;
}

export function Chart({ spec }: { spec: ChartSpec }) {
  const box = useRef<HTMLDivElement>(null);
  const svg = useRef<SVGSVGElement>(null);
  const toast = useToast();
  const width = useWidth(box);
  const [showData, setShowData] = useState(false);

  const copyImage = async () => {
    try {
      if (!svg.current) return;
      const bg = getComputedStyle(box.current!).getPropertyValue("--surface-card").trim() || "#111";
      const png = await svgToPng(svg.current, bg);
      await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
      toast.show({ tone: "success", message: "Chart copied as an image" });
    } catch {
      toast.show({ tone: "danger", message: "Couldn't copy the chart: Windows didn't allow the clipboard write." });
    }
  };

  const table = specTable(spec);
  const multi = spec.series.length > 1;
  return (
    <figure
      className="my-3 max-w-xl min-w-0 rounded-lg border border-line bg-surface-card p-4 font-sans"
      aria-label={spec.title ?? "Chart"}
    >
      {spec.title && <figcaption className="font-sans text-[14px] font-medium text-text">{spec.title}</figcaption>}
      {spec.subtitle && <p className="mt-0.5 font-sans text-[12px] text-text-muted">{spec.subtitle}</p>}
      <div ref={box} className="mt-3 min-w-0">
        {spec.type === "pie" ? (
          <Pie spec={spec} width={width} svgRef={svg} />
        ) : (
          <Bars spec={spec} width={width} svgRef={svg} />
        )}
      </div>
      {multi && spec.type !== "pie" && (
        <ul className="mt-2 flex flex-wrap gap-x-4 gap-y-1 font-sans text-[12px] text-text-secondary">
          {spec.series.map((s, i) => (
            <li key={s.name + i} className="flex items-center gap-1.5">
              <span className={`size-2 rounded-full ${SERIES[i % SERIES.length].swatch}`} aria-hidden />
              {s.name}
            </li>
          ))}
        </ul>
      )}
      <div className="mt-3 flex gap-1.5">
        <Button size="sm" variant="secondary" icon="copy" onClick={copyImage}>
          Copy image
        </Button>
        <Button
          size="sm"
          variant="secondary"
          icon="list"
          aria-pressed={showData}
          onClick={() => setShowData((v) => !v)}
        >
          {showData ? "Hide data" : "Show data"}
        </Button>
      </div>
      {showData && (
        <TableFrame className="mt-3">
          <thead>
            <tr>
              {table[0].map((h, i) => (
                <Th key={i} numeric={i > 0}>
                  {h || (spec.unit ?? "")}
                </Th>
              ))}
            </tr>
          </thead>
          <tbody>
            {table.slice(1).map((r, ri) => (
              <tr key={ri}>
                {r.map((c, ci) => (
                  <Td key={ci} numeric={ci > 0}>
                    {c}
                  </Td>
                ))}
              </tr>
            ))}
          </tbody>
        </TableFrame>
      )}
    </figure>
  );
}

function Bars({
  spec,
  width,
  svgRef,
}: {
  spec: ChartSpec;
  width: number;
  svgRef: React.RefObject<SVGSVGElement | null>;
}) {
  const isLine = spec.type === "line";
  const k = spec.series.length;
  const n = spec.labels.length;
  const all = spec.series.flatMap((s) => s.values);
  const scale = niceScale(Math.min(...all), Math.max(...all));
  const slotGuess = (width - 16) / n;
  const longestValue = Math.max(...all.map((v) => fmt(v).length));
  const valueLabels = !isLine && k === 1 && slotGuess >= longestValue * 6.8 + 6;
  const yAxis = isLine || !valueLabels;
  const left = yAxis ? 12 + Math.max(...scale.ticks.map((t) => fmt(t).length)) * 6.6 : 8;
  const right = 8;
  const top = valueLabels ? 22 : 10;
  const bottom = 28;
  const height = 220;
  const pw = width - left - right;
  const ph = height - top - bottom;
  const y = (v: number) => top + ph - ((v - scale.lo) / (scale.hi - scale.lo)) * ph;
  const zero = y(0);
  const slot = pw / n;
  const plan = labelPlan(spec.labels, pw);
  const inset = isLine ? Math.min(14, slot / 2) : 0;
  const lx = (i: number) =>
    isLine
      ? left + inset + (n === 1 ? (pw - 2 * inset) / 2 : (i * (pw - 2 * inset)) / (n - 1))
      : left + slot * (i + 0.5);

  return (
    <svg
      ref={svgRef}
      width={width}
      height={height}
      role="img"
      aria-label={spec.title ?? "Chart"}
      className="block max-w-full"
    >
      {yAxis &&
        scale.ticks.map((t) => (
          <g key={t}>
            <line x1={left} x2={width - right} y1={y(t)} y2={y(t)} className="stroke-chart-grid" strokeWidth={1} />
            <text x={left - 6} y={y(t) + 4} textAnchor="end" className="fill-text-muted font-mono" fontSize={11}>
              {fmt(t)}
            </text>
          </g>
        ))}
      <line x1={left} x2={width - right} y1={zero} y2={zero} className="stroke-line-strong" strokeWidth={1} />
      {!isLine &&
        spec.series.map((s, si) => {
          const group = Math.min(slot * 0.72, 56 * k);
          const bw = (group - (k - 1) * 3) / k;
          return s.values.map((v, i) => {
            const x = lx(i) - group / 2 + si * (bw + 3);
            const top0 = Math.min(y(v), zero);
            const h = Math.max(Math.abs(zero - y(v)), v === 0 ? 0 : 1);
            return (
              <g key={`${si}-${i}`}>
                <rect x={x} y={top0} width={bw} height={h} rx={3} className={SERIES[si % SERIES.length].fill}>
                  <title>{`${spec.labels[i]}: ${fmt(v)}${spec.unit ? ` ${spec.unit}` : ""}`}</title>
                </rect>
                {valueLabels && (
                  <text
                    x={x + bw / 2}
                    y={(v >= 0 ? top0 : top0 + h) + (v >= 0 ? -6 : 14)}
                    textAnchor="middle"
                    className="fill-text font-mono"
                    fontSize={11}
                  >
                    {fmt(v)}
                  </text>
                )}
              </g>
            );
          });
        })}
      {isLine &&
        spec.series.map((s, si) => {
          const pts = s.values.map((v, i) => [lx(i), y(v)] as const);
          const st = SERIES[si % SERIES.length];
          return (
            <g key={si}>
              <path
                d={pts.map(([px, py], i) => `${i ? "L" : "M"} ${px.toFixed(1)} ${py.toFixed(1)}`).join(" ")}
                fill="none"
                strokeWidth={2}
                strokeLinejoin="round"
                strokeDasharray={st.dash}
                className={st.stroke}
              />
              {n <= 40 &&
                pts.map(([px, py], i) => (
                  <circle key={i} cx={px} cy={py} r={3} className={`${st.fill} stroke-surface-card`} strokeWidth={1.5}>
                    <title>{`${s.name}, ${spec.labels[i]}: ${fmt(s.values[i])}${spec.unit ? ` ${spec.unit}` : ""}`}</title>
                  </circle>
                ))}
            </g>
          );
        })}
      {spec.labels.map((l, i) =>
        i % plan.step === 0 ? (
          <text key={i} x={lx(i)} y={height - 8} textAnchor="middle" className="fill-text-muted" fontSize={12}>
            <title>{l}</title>
            {truncate(l, plan.maxChars)}
          </text>
        ) : null,
      )}
    </svg>
  );
}

function Pie({
  spec,
  width,
  svgRef,
}: {
  spec: ChartSpec;
  width: number;
  svgRef: React.RefObject<SVGSVGElement | null>;
}) {
  const values = spec.series[0].values;
  const size = 168;
  const slices = pieSlices(spec.labels, values, size / 2, size / 2, size / 2 - 2);
  const colorOf = (i: number) => i % PIE.length;
  const side = width >= 420;
  return (
    <div className={`flex gap-5 ${side ? "flex-row items-center" : "flex-col items-start"}`}>
      <svg
        ref={svgRef}
        width={size}
        height={size}
        role="img"
        aria-label={spec.title ?? "Pie chart"}
        className="block shrink-0"
      >
        {slices.length === 1 ? (
          <circle cx={size / 2} cy={size / 2} r={size / 2 - 2} className={PIE[0]} />
        ) : (
          slices.map((s, i) => (
            <path
              key={i}
              d={s.path}
              className={`${PIE[colorOf(spec.labels.indexOf(s.label) < 0 ? i : spec.labels.indexOf(s.label))]} stroke-surface-card`}
              strokeWidth={2}
            >
              <title>{`${s.label}: ${fmt(s.value)} (${Math.round(s.share * 100)}%)`}</title>
            </path>
          ))
        )}
      </svg>
      <ul className="min-w-0 flex-1 space-y-1 font-sans text-[12px]">
        {spec.labels.map((l, i) => {
          const share = values[i] / values.reduce((a, b) => a + b, 0);
          return (
            <li key={i} className="flex items-baseline gap-2">
              <span className={`size-2 shrink-0 translate-y-px rounded-full ${PIE_SWATCH[colorOf(i)]}`} aria-hidden />
              <span className="min-w-0 flex-1 truncate text-text-secondary" title={l}>
                {l}
              </span>
              <span className="font-mono text-text">{fmt(values[i])}</span>
              <span className="w-9 text-right font-mono text-text-muted">{Math.round(share * 100)}%</span>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
