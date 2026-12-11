// StatCard (COMPONENTS.md "StatCard"): one headline number with label, change and trend.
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
  trend,
}: {
  label: string;
  icon?: IconName;
  value: ReactNode;
  unit?: string;
  delta?: ReactNode;
  sub?: ReactNode;
  trend?: number[];
}) {
  return (
    <div className="flex min-w-0 flex-col gap-3 rounded-lg border border-line bg-surface-card p-4">
      <div className="flex items-center justify-between gap-2">
        <span className="text-[11px] font-medium tracking-[.04em] text-text-tertiary uppercase">{label}</span>
        {icon && <Icon name={icon} size={14} className="text-text-muted" />}
      </div>
      <div className="flex items-end justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1.5">
          <div className="flex items-baseline gap-1.5">
            <span className="text-[28px] leading-none font-light tracking-[-.02em] text-text tabular-nums">{value}</span>
            {unit && <span className="font-mono text-[12px] text-text-muted">{unit}</span>}
          </div>
          {(delta || sub) && (
            <div className="flex items-center gap-2 text-[12px] text-text-muted">
              {delta}
              {sub && <span className="truncate">{sub}</span>}
            </div>
          )}
        </div>
        {trend && <Sparkline values={trend} />}
      </div>
    </div>
  );
}
