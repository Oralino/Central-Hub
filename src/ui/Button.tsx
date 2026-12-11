// Button (COMPONENTS.md "Button"): primary for the one action a region exists for, secondary,
// ghost for rows and toolbars, danger for stop/delete. Never a blue fill: blue means running.
import { forwardRef, type ButtonHTMLAttributes } from "react";
import { Icon, type IconName } from "./icons";
import { Spinner } from "./Spinner";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";

export type ButtonProps = {
  variant?: ButtonVariant;
  size?: "md" | "sm";
  icon?: IconName;
  iconOnly?: boolean;
  busy?: boolean;
  shortcut?: string;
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
    size === "sm"
      ? `h-7 rounded-md text-[12px] ${iconOnly ? "w-7 justify-center" : "px-2.5"}`
      : `h-8 rounded-md text-[13px] ${iconOnly ? "w-8 justify-center" : "px-3.5"}`;
  return (
    "inline-flex shrink-0 items-center gap-2 border font-medium whitespace-nowrap select-none " +
    "transition-[background-color,color,transform] duration-[120ms] ease-out active:translate-y-px " +
    "disabled:pointer-events-none disabled:opacity-40 aria-busy:text-text-tertiary " +
    `${box} ${VARIANT[variant]}`
  );
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = "secondary", size = "md", icon, iconOnly, busy, shortcut, className = "", children, type, ...rest },
  ref,
) {
  const iconSize = size === "sm" ? 13 : 14;
  return (
    <button
      ref={ref}
      type={type ?? "button"}
      aria-busy={busy || undefined}
      className={`${buttonClass({ variant, size, iconOnly })} ${className}`}
      {...rest}
    >
      {busy ? <Spinner /> : icon ? <Icon name={icon} size={iconSize} className="shrink-0" /> : null}
      {!iconOnly && children}
      {shortcut && <Kbd>{shortcut}</Kbd>}
    </button>
  );
});

export function Kbd({ children }: { children: string }) {
  return (
    <kbd className="rounded-sm border border-current/30 px-1.5 py-[3px] font-mono text-[10px] leading-none font-normal opacity-60">
      {children}
    </kbd>
  );
}
