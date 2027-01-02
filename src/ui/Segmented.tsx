// Segmented control (COMPONENTS.md "Segmented"): 2 to 6 mutually exclusive options. An option can
// start with a provider's logo (filters by tool) and can carry a marker (an amber icon with a word for screen readers), such as "waiting for you" on a tab.
import { Icon, type IconName } from "./icons";
import { ProviderLogo } from "./ProviderMark";
import type { Provider } from "../lib/providers";

export function Segmented<T extends string>({
  options,
  value,
  onChange,
  size = "md",
  fill = false,
  optionSuffix,
  ...rest
}: {
  options: { value: T; label: string; provider?: Provider; marker?: { icon: IconName; label: string } }[];
  value: T;
  onChange: (v: T) => void;
  size?: "md" | "sm";
  /** Stretch to the width of the container, the options sharing it equally (the model menu's tabs). */
  fill?: boolean;
  /** Read after each option's label by screen readers (e.g. the row's model), so options in a list of
   * groups have distinct names. */
  optionSuffix?: string;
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
            className={`inline-flex items-center gap-1.5 rounded-md whitespace-nowrap ${fill ? "flex-1" : ""} ${size === "sm" ? "h-[22px] px-2.5 text-[11px]" : "h-[26px] px-3 text-[12px]"} transition-colors duration-[120ms] ${
              on
                ? "bg-surface-raised text-text ring-1 ring-line-strong ring-inset"
                : "text-text-tertiary hover:text-text"
            }`}
          >
            {o.provider && <ProviderLogo provider={o.provider} />}
            {o.label}
            {optionSuffix && <span className="sr-only"> for {optionSuffix}</span>}
            {o.marker && (
              <>
                <Icon name={o.marker.icon} size={12} className="shrink-0 text-warning" />
                <span className="sr-only">{o.marker.label}</span>
              </>
            )}
          </button>
        );
      })}
    </div>
  );
}
