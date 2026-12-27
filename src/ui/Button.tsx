// Button (COMPONENTS.md "Button"): primary for the one action a region exists for, secondary,
// ghost for rows and toolbars, danger for stop/delete. Never a blue fill: blue means running.
// Hints show in a Tooltip, never the native title: `tooltip`, else `title`, else an icon-only
// button's aria-label.
import { forwardRef, type ButtonHTMLAttributes, type ReactNode } from "react";
import { Icon, type IconName } from "./icons";
import { Spinner } from "./Spinner";
import { Tooltip } from "./Tooltip";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";

export type ButtonProps = {
  variant?: ButtonVariant;
  size?: "touch" | "lg" | "md" | "sm";
  icon?: IconName;
  iconOnly?: boolean;
  /** Its action is running: shows a spinner and takes no clicks, so nothing is sent twice. It keeps the focus. */
  busy?: boolean;
  shortcut?: string;
  /** Hint shown on hover and keyboard focus. */
  tooltip?: ReactNode;
} & ButtonHTMLAttributes<HTMLButtonElement>;

const VARIANT: Record<ButtonVariant, string> = {
  primary: "border-primary bg-primary text-on-primary hover:border-text-secondary hover:bg-text-secondary",
  secondary: "border-line-strong bg-surface-raised text-text hover:bg-line-strong",
  ghost: "border-transparent bg-transparent text-text-secondary hover:bg-surface-raised hover:text-text",
  danger: "border-danger bg-danger-tint text-danger hover:bg-danger hover:text-on-primary",
};

export function buttonClass({
  variant = "secondary",
  size = "md",
  iconOnly = false,
}: Pick<ButtonProps, "variant" | "size" | "iconOnly"> = {}): string {
  const box =
    size === "touch"
      ? `h-11 rounded-lg text-[15px] ${iconOnly ? "w-11 justify-center" : "px-4"}`
      : size === "sm"
        ? `h-7 rounded-md text-[12px] ${iconOnly ? "w-7 justify-center" : "px-2.5"}`
        : size === "lg"
          ? `h-8.5 rounded-lg text-[13px] ${iconOnly ? "w-8.5 justify-center" : "px-2.5"}`
          : `h-8 rounded-md text-[13px] ${iconOnly ? "w-8 justify-center" : "px-3.5"}`;
  return (
    "inline-flex shrink-0 items-center gap-2 border font-medium whitespace-nowrap select-none " +
    "transition-[background-color,color,transform] duration-[120ms] ease-out active:translate-y-px " +
    "disabled:pointer-events-none disabled:opacity-40 aria-busy:text-text-tertiary " +
    `${box} ${VARIANT[variant]}`
  );
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  {
    variant = "secondary",
    size = "md",
    icon,
    iconOnly,
    busy,
    shortcut,
    tooltip,
    title,
    className = "",
    children,
    type,
    onClick,
    ...rest
  },
  ref,
) {
  const iconSize = size === "sm" ? 13 : size === "touch" ? 18 : size === "lg" ? 17 : 14;
  const hint = tooltip ?? title ?? (iconOnly ? rest["aria-label"] : undefined);
  return (
    <Tooltip content={hint}>
      <button
        ref={ref}
        type={type ?? "button"}
        aria-busy={busy || undefined}
        aria-disabled={busy || undefined}
        className={`${buttonClass({ variant, size, iconOnly })} ${className}`}
        {...rest}
        // preventDefault also stops a submit button, and Enter in its form, which clicks it.
        onClick={busy ? (e) => e.preventDefault() : onClick}
      >
        {busy ? <Spinner /> : icon ? <Icon name={icon} size={iconSize} className="shrink-0" /> : null}
        {!iconOnly && children}
        {shortcut && <Kbd>{shortcut}</Kbd>}
      </button>
    </Tooltip>
  );
});

export function Kbd({ children }: { children: string }) {
  return (
    <kbd className="rounded-sm border border-current/30 px-1.5 py-[3px] font-mono text-[10px] leading-none font-normal opacity-60">
      {children}
    </kbd>
  );
}
