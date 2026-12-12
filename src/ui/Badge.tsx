// Badge and Delta (COMPONENTS.md "Badge"). Tinted tones carry state and always come with an icon
// or dot, so colour is never the only signal.
import type { ReactNode } from "react";
import { Icon, type IconName } from "./icons";
import { StatusDot, type Status } from "./StatusDot";

export type Tone = "neutral" | "accent" | "success" | "warning" | "danger";

const TONE: Record<Tone, string> = {
  neutral: "bg-surface-raised text-text-secondary border-line",
  accent: "bg-accent-tint text-accent border-transparent",
  success: "bg-success-tint text-success border-transparent",
  warning: "bg-warning-tint text-warning border-transparent",
  danger: "bg-danger-tint text-danger border-transparent",
};

export function Badge({
  tone = "neutral",
  icon,
  dot,
  mono,
  title,
  className = "",
  children,
}: {
  tone?: Tone;
  icon?: IconName;
  dot?: Status;
  mono?: boolean;
  title?: string;
  className?: string;
  children: ReactNode;
}) {
  return (
    <span
      title={title}
      className={`inline-flex h-5 shrink-0 items-center gap-1 rounded-sm border px-1.5 text-[11px] leading-none font-medium whitespace-nowrap tabular-nums ${
        mono ? "font-mono font-normal" : ""
      } ${TONE[tone]} ${className}`}
    >
      {dot && <StatusDot status={dot} />}
      {icon && <Icon name={icon} size={12} />}
      {children}
    </span>
  );
}

// A change pill: success when the change is good, danger when bad (a rising cost is bad).
export function Delta({ value, good, format }: { value: number; good: boolean; format?: (n: number) => string }) {
  const sign = value > 0 ? "+" : value < 0 ? "−" : "";
  const text = format ? format(Math.abs(value)) : `${Math.abs(value).toFixed(1)}%`;
  return <Badge tone={good ? "success" : "danger"}>{`${sign}${text}`}</Badge>;
}
