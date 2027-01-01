// Switch and Checkbox (COMPONENTS.md "Toggle"). The label is part of the control.
import type { ReactNode } from "react";
import { Icon } from "./icons";

/** Shared pill track and thumb classes for `Toggle` and decorative switches like `MenuSwitch`. */
export function SwitchTrack({
  checked,
  disabled,
  status,
  busy,
}: {
  checked: boolean;
  disabled?: boolean;
  status?: boolean;
  busy?: boolean;
}) {
  const on = status ? "border-success bg-success" : "border-primary bg-primary";
  return (
    <span
      aria-hidden="true"
      className={`relative inline-block h-4.5 w-8 shrink-0 rounded-full border transition-colors duration-150 motion-reduce:transition-none ${
        busy
          ? "border-accent bg-accent"
          : `${disabled ? "opacity-50" : ""} ${checked ? on : "border-line-strong bg-surface-raised"}`
      }`}
    >
      <span
        className={`absolute top-0.5 left-0.5 size-3 rounded-full transition-transform duration-150 motion-reduce:transition-none ${
          checked ? "translate-x-3.5 bg-on-primary" : "bg-text-muted"
        }`}
      />
    </span>
  );
}

// The bare switch control. Use it alone with `aria-label` when the row already shows the label.
// `status` (T-041) is for a switch that shows something's state rather than a setting: on is
// success green, and `busy` (loading or unloading) is accent blue and can't be clicked; the
// caller shows the progress in words beside it.
export function Toggle({
  checked,
  onChange,
  disabled,
  status,
  busy,
  ...rest
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
  status?: boolean;
  busy?: boolean;
  "aria-label"?: string;
  title?: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-busy={busy || undefined}
      aria-label={rest["aria-label"]}
      title={rest.title}
      disabled={disabled || busy}
      onClick={() => onChange(!checked)}
      className={`inline-flex shrink-0 rounded-full ${busy ? "cursor-progress" : "disabled:opacity-50"}`}
    >
      <SwitchTrack checked={checked} status={status} busy={busy} />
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
      <span className="flex h-lh items-center">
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
