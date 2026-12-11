// Switch and Checkbox (COMPONENTS.md "Toggle"). The label is part of the control.
import type { ReactNode } from "react";
import { Icon } from "./icons";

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
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className={`relative mt-px h-[18px] w-8 shrink-0 rounded-full border transition-colors duration-[120ms] ${
          checked ? "border-primary bg-primary" : "border-line-strong bg-surface-raised"
        }`}
      >
        <span
          className={`absolute top-[2px] size-3 rounded-full transition-[left] duration-[120ms] ${
            checked ? "left-[16px] bg-on-primary" : "left-[2px] bg-text-muted"
          }`}
        />
      </button>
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
