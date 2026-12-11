// StatCard (COMPONENTS.md "StatCard"): one headline number with its label, and optionally a
// change, a progress bar against a limit, a trend line and one small action.
import type { ReactNode } from "react";
import { Icon, type IconName } from "./icons";
import { Sparkline } from "./Sparkline";

export function StatCard({
  label,
  icon,
  value,
  unit,
  delta,
  sub,
  subTone = "muted",
  bar,
  trend,
  action,
}: {
  label: string;
  icon?: IconName;
  value: ReactNode;
  unit?: string;
  delta?: ReactNode;
  sub?: ReactNode;
  subTone?: "muted" | "warning";
  /** Share of a whole or a limit, 0 to 100; `tone` picks the fill token. */
  bar?: { pct: number; tone: "text" | "accent" | "success" | "warning" | "danger" };
  trend?: number[];
  action?: ReactNode;
}) {
  return (
    <div className="flex min-w-0 flex-col gap-2.5 rounded-lg border border-line bg-surface-card p-4">
      {/* Fixed height, so a card with an action lines up with the cards beside it. */}
      <div className="flex h-5 items-center justify-between gap-2">
        <span className="truncate text-label text-text-tertiary">{label}</span>
        {action ?? (icon && <Icon name={icon} size={14} className="shrink-0 text-text-muted" />)}
      </div>
      <div className="flex items-end justify-between gap-3">
        <div className="flex min-w-0 items-baseline gap-1.5">
          <span className="truncate text-stat text-text">{value}</span>
          {unit && <span className="font-mono text-[12px] text-text-muted">{unit}</span>}
        </div>
        {trend && <Sparkline values={trend} />}
      </div>
      {bar && <StatBar {...bar} />}
      {(delta || sub) && (
        <div className="flex min-w-0 items-center gap-2 text-[12px]">
          {delta}
          {sub && (
            <span className={`truncate ${subTone === "warning" ? "text-warning" : "text-text-muted"}`}>{sub}</span>
          )}
        </div>
      )}
    </div>
  );
}

const BAR_FILL = {
  text: "bg-text",
  accent: "bg-accent",
  success: "bg-success",
  warning: "bg-warning",
  danger: "bg-danger",
} as const;

function StatBar({ pct, tone }: { pct: number; tone: keyof typeof BAR_FILL }) {
  return (
    <div className="h-[3px] overflow-hidden rounded-full bg-surface-raised" aria-hidden="true">
      <div
        className={`h-full rounded-full transition-[width] duration-300 ease-out ${BAR_FILL[tone]}`}
        style={{ width: `${Math.min(100, Math.max(0, pct))}%` }}
      />
    </div>
  );
}
