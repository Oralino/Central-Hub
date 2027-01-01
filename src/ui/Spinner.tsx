// Small busy indicator for buttons and refresh actions; stops spinning with reduced motion.
// Drawn as an SVG with an inner spinning arc so the element's bounds stay size x size while turning.
export function Spinner({ size = 12 }: { size?: number }) {
  const half = size / 2;
  const r = half - 1;
  const c = 2 * Math.PI * r;
  return (
    <svg
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      fill="none"
      aria-hidden="true"
      className="inline-block shrink-0"
    >
      <circle cx={half} cy={half} r={r} className="stroke-line-strong" strokeWidth={2} />
      <circle
        cx={half}
        cy={half}
        r={r}
        strokeWidth={2}
        strokeDasharray={`${c / 4} ${c}`}
        className="origin-center animate-spin stroke-text motion-reduce:animate-none"
      />
    </svg>
  );
}
