// Segmented control (COMPONENTS.md "Segmented"): 2 to 5 mutually exclusive options.
export function Segmented<T extends string>({
  options,
  value,
  onChange,
  size = "md",
  fill = false,
  ...rest
}: {
  options: { value: T; label: string }[];
  value: T;
  onChange: (v: T) => void;
  size?: "md" | "sm";
  /** Stretch to the width of the container, the options sharing it equally (the model menu's tabs). */
  fill?: boolean;
  "aria-label": string;
}) {
  return (
    <div
      role="group"
      aria-label={rest["aria-label"]}
      className={`gap-0.5 rounded-lg border border-line bg-surface-sunk p-[3px] ${fill ? "flex w-full" : "inline-flex shrink-0"}`}
    >
      {options.map((o) => {
        const on = o.value === value;
        return (
          <button
            key={o.value}
            type="button"
            aria-pressed={on}
            onClick={() => onChange(o.value)}
            className={`rounded-md whitespace-nowrap ${fill ? "flex-1" : ""} ${size === "sm" ? "h-[22px] px-2.5 text-[11px]" : "h-[26px] px-3 text-[12px]"} transition-colors duration-[120ms] ${
              on
                ? "bg-surface-raised text-text ring-1 ring-line-strong ring-inset"
                : "text-text-tertiary hover:text-text"
            }`}
          >
            {o.label}
          </button>
        );
      })}
    </div>
  );
}
