// Field (COMPONENTS.md "Field"): label above, hint or error below. `inputClass` styles bare
// inputs, selects and textareas where a full Field does not fit (toolbars, table cells).
import { useId, type InputHTMLAttributes, type ReactNode } from "react";

export function inputClass({ mono = false, size = "md" }: { mono?: boolean; size?: "md" | "sm" } = {}): string {
  return (
    "w-full rounded-md border border-line-strong bg-surface-sunk text-text placeholder:text-text-muted " +
    "outline-none transition-[border-color,box-shadow] duration-[120ms] focus:border-accent focus:shadow-focus " +
    "disabled:opacity-50 aria-invalid:border-danger " +
    (size === "sm" ? "h-7 px-2 text-[12px] " : "h-[34px] px-2.5 text-[13px] ") +
    (mono ? "font-mono text-[12px]" : "font-sans")
  );
}

export const textareaClass =
  "w-full rounded-md border border-line-strong bg-surface-sunk px-2.5 py-2 text-[13px] text-text " +
  "placeholder:text-text-muted outline-none focus:border-accent focus:shadow-focus disabled:opacity-50";

export type FieldProps = {
  label: string;
  hint?: ReactNode;
  error?: string;
  mono?: boolean;
} & InputHTMLAttributes<HTMLInputElement>;

export function Field({ label, hint, error, mono, id, className = "", ...rest }: FieldProps) {
  const auto = useId();
  const fieldId = id ?? auto;
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={fieldId} className="text-[12px] text-text-secondary">
        {label}
      </label>
      <input
        id={fieldId}
        aria-invalid={error ? true : undefined}
        aria-describedby={error || hint ? `${fieldId}-hint` : undefined}
        className={`${inputClass({ mono })} ${className}`}
        {...rest}
      />
      {(error || hint) && (
        <div id={`${fieldId}-hint`} className={`text-[11px] ${error ? "text-danger" : "text-text-muted"}`}>
          {error ?? hint}
        </div>
      )}
    </div>
  );
}
