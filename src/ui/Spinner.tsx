// Small busy indicator for buttons and refresh actions; stops spinning with reduced motion.
export function Spinner({ size = 12 }: { size?: number }) {
  return (
    <span
      aria-hidden="true"
      style={{ width: size, height: size }}
      className="inline-block shrink-0 animate-spin rounded-full border-2 border-line-strong border-t-text motion-reduce:animate-none"
    />
  );
}
