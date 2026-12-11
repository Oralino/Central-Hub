// EmptyState: icon, one line that says what is missing, the next step, and at most one action.
import type { ReactNode } from "react";
import { Icon, type IconName } from "./icons";

export function EmptyState({
  icon,
  title,
  children,
  action,
}: {
  icon: IconName;
  title: string;
  children?: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-col items-center gap-3 px-6 py-12 text-center">
      <span className="flex size-10 items-center justify-center rounded-lg border border-line bg-surface-card text-text-muted">
        <Icon name={icon} size={18} />
      </span>
      <div className="flex max-w-sm flex-col gap-1">
        <div className="text-[14px] font-medium text-text">{title}</div>
        {children && <div className="text-[13px] text-text-tertiary">{children}</div>}
      </div>
      {action}
    </div>
  );
}
