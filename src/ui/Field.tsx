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

/** For text that has to stay as typed (commands, addresses, names, keys): without these a phone's
 * keyboard turns `npx` into `Npx` (T-214). Spread onto the input. */
export const exactText = {
  autoCapitalize: "none",
  autoCorrect: "off",
  autoComplete: "off",
  spellCheck: false,
} as const;

export const textareaClass =
  "w-full rounded-md border border-line-strong bg-surface-sunk px-2.5 py-2 text-[13px] text-text " +
  "placeholder:text-text-muted outline-none focus:border-accent focus:shadow-focus disabled:opacity-50";

/** The ids and ARIA attributes a control needs to belong to its FormField. */
export type FieldControlProps = {
  id: string;
  "aria-describedby"?: string;
  "aria-invalid"?: true;
};

/**
 * Label above, hint or error below, for any control: an input, select, textarea or a row of
 * controls. The render prop receives the id and ARIA wiring for the control.
 */
export function FormField({
  label,
  hint,
  error,
  id,
  children,
}: {
  label: string;
  hint?: ReactNode;
  error?: string;
  id?: string;
  children: (control: FieldControlProps) => ReactNode;
}) {
  const auto = useId();
  const fieldId = id ?? auto;
  const noteId = `${fieldId}-note`;
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={fieldId} className="text-[12px] text-text-secondary">
        {label}
      </label>
      {children({
        id: fieldId,
        "aria-describedby": error || hint ? noteId : undefined,
        "aria-invalid": error ? true : undefined,
      })}
      {(error || hint) && (
        <div id={noteId} className={`text-[11px] ${error ? "text-danger" : "text-text-muted"}`}>
          {error ?? hint}
        </div>
      )}
    </div>
  );
}

export type FieldProps = {
  label: string;
  hint?: ReactNode;
  error?: string;
  mono?: boolean;
} & InputHTMLAttributes<HTMLInputElement>;

/** A text input with its label: the common case of FormField. */
export function Field({ label, hint, error, mono, id, className = "", ...rest }: FieldProps) {
  return (
    <FormField label={label} hint={hint} error={error} id={id}>
      {(control) => <input {...control} className={`${inputClass({ mono })} ${className}`} {...rest} />}
    </FormField>
  );
}
