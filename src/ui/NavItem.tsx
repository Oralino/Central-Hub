// NavItem (COMPONENTS.md "NavItem"): 30px sidebar row, icon or status dot, label, optional count.
import type { ReactNode } from "react";
import { Icon, type IconName } from "./icons";
import { StatusDot, type Status } from "./StatusDot";

export function NavItem({
  icon,
  status,
  label,
  current,
  badge,
  onClick,
  title,
  expanded,
}: {
  icon?: IconName;
  status?: Status;
  label: ReactNode;
  current?: boolean;
  badge?: ReactNode;
  onClick?: () => void;
  title?: string;
  /** For a row that folds the rows below it: adds a chevron at the end. */
  expanded?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={title}
      aria-expanded={expanded}
      aria-current={current ? "page" : undefined}
      className={`flex h-[30px] w-full items-center gap-2.5 rounded-md px-2 text-left transition-colors duration-[120ms] ${
        current ? "bg-surface-raised text-text" : "text-text-tertiary hover:bg-surface-raised hover:text-text"
      }`}
    >
      {icon && <Icon name={icon} size={16} className="shrink-0" />}
      {!icon && status && (
        <span className="flex w-4 shrink-0 justify-center">
          <StatusDot status={status} />
        </span>
      )}
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {badge && <span className="sr-only">, </span>}
      {badge}
      {expanded !== undefined && <Icon name={expanded ? "chev-d" : "chev-r"} size={12} className="shrink-0" />}
    </button>
  );
}
