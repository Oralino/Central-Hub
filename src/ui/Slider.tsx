// Slider (COMPONENTS.md "Slider"): one number in a range, chosen by dragging or with the arrow
// keys. A native range input, so keyboard, touch and screen readers work as they do everywhere.
export function Slider({
  value,
  min,
  max,
  step = 1,
  onChange,
  onCommit,
  ...rest
}: {
  value: number;
  min: number;
  max: number;
  step?: number;
  onChange: (v: number) => void;
  /** Called with the final value when the thumb is released or a key press ends, for saving. */
  onCommit?: (v: number) => void;
  "aria-label": string;
}) {
  const pct = ((value - min) / (max - min)) * 100;
  return (
    <input
      type="range"
      min={min}
      max={max}
      step={step}
      value={value}
      aria-label={rest["aria-label"]}
      onChange={(e) => onChange(Number(e.target.value))}
      onPointerUp={(e) => onCommit?.(Number(e.currentTarget.value))}
      onKeyUp={(e) =>
        e.key.startsWith("Arrow") || e.key === "Home" || e.key === "End" || e.key.startsWith("Page")
          ? onCommit?.(Number(e.currentTarget.value))
          : undefined
      }
      style={{ ["--slider-fill" as string]: `${pct}%` }}
      className="ui-slider h-4 w-full cursor-pointer"
    />
  );
}
