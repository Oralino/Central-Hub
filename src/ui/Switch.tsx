// Switch and Checkbox (COMPONENTS.md "Toggle"). The label is part of the control.
import type { ReactNode } from "react";
import { Icon } from "./icons";

// The bare switch control. Use it alone with `aria-label` when the row already shows the label.
export function Toggle({
  checked,
  onChange,
  disabled,
  ...rest
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
  "aria-label"?: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={rest["aria-label"]}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative h-[18px] w-8 shrink-0 rounded-full border transition-colors duration-[120ms] disabled:opacity-50 ${
        checked ? "border-primary bg-primary" : "border-line-strong bg-surface-raised"
      }`}
    >
      <span
        aria-hidden="true"
        className={`absolute top-[2px] left-[2px] size-3 rounded-full transition-transform duration-[120ms] ${
          checked ? "translate-x-[14px] bg-on-primary" : "bg-text-muted"
        }`}
      />
    </button>
  );
}

// A switch with its label and optional hint beside it.
export function Switch({
  checked,
  onChange,
  label,
  hint,
  disabled,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label: ReactNode;
  hint?: ReactNode;
  disabled?: boolean;
}) {
  return (
    <label className={`flex items-start gap-3 ${disabled ? "opacity-50" : "cursor-pointer"}`}>
      <span className="mt-px">
        <Toggle checked={checked} onChange={onChange} disabled={disabled} />
      </span>
      <span className="flex flex-col gap-0.5">
        <span className="text-text">{label}</span>
        {hint && <span className="text-[11px] text-text-muted">{hint}</span>}
      </span>
    </label>
  );
}

export function Checkbox({
  checked,
  onChange,
  label,
  disabled,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label: ReactNode;
  disabled?: boolean;
}) {
  return (
    <label className={`inline-flex items-center gap-2 ${disabled ? "opacity-50" : "cursor-pointer"}`}>
      <input
        type="checkbox"
        className="peer sr-only"
        checked={checked}
        disabled={disabled}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span
        aria-hidden="true"
        className={`flex size-4 items-center justify-center rounded-xs border peer-focus-visible:shadow-focus ${
          checked ? "border-primary bg-primary text-on-primary" : "border-line-strong bg-surface-sunk"
        }`}
      >
        {checked && <Icon name="check" size={12} strokeWidth={2.2} />}
      </span>
      <span className="text-text">{label}</span>
    </label>
  );
}
