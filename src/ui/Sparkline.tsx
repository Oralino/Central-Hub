// Sparkline (COMPONENTS.md "Charts"): a thin trend line, no axes. Grey by default; pass a token
// class (stroke-accent) only when the series means output or running.
export function Sparkline({
  values,
  width = 96,
  height = 28,
  className = "stroke-text-tertiary",
  label,
}: {
  values: number[];
  width?: number;
  height?: number;
  className?: string;
  label?: string;
}) {
  if (values.length < 2) return null;
  const max = Math.max(...values);
  const min = Math.min(...values);
  const span = max - min || 1;
  // Inset by the stroke so the line and its caps stay inside the box (and the card).
  const pad = 2;
  const step = (width - pad * 2) / (values.length - 1);
  const pts = values.map(
    (v, i) => `${(pad + i * step).toFixed(1)},${(height - pad - ((v - min) / span) * (height - pad * 2)).toFixed(1)}`,
  );
  return (
    <svg
      width={width}
      height={height}
      viewBox={`0 0 ${width} ${height}`}
      className="block max-w-full shrink-0 overflow-hidden"
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
    >
      <polyline
        points={pts.join(" ")}
        fill="none"
        strokeWidth={1.5}
        strokeLinejoin="round"
        strokeLinecap="round"
        className={className}
      />
    </svg>
  );
}

// SparkBars: small vertical bars for counts per bucket (jobs per day).
export function SparkBars({
  values,
  height = 28,
  className = "fill-text-muted",
  label,
}: {
  values: number[];
  height?: number;
  className?: string;
  label?: string;
}) {
  const max = Math.max(1, ...values);
  const w = 4;
  const gap = 2;
  const width = values.length * (w + gap) - gap;
  return (
    <svg
      width={width}
      height={height}
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
    >
      {values.map((v, i) => {
        const h = Math.max(2, (v / max) * height);
        return <rect key={i} x={i * (w + gap)} y={height - h} width={w} height={h} rx={1.5} className={className} />;
      })}
    </svg>
  );
}
