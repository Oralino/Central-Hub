// SectionHeader (COMPONENTS.md "SectionHeader"): uppercase label, hairline rule, optional meta
// and action. Screens group with these and space, not with nested boxes.
// With `onToggle` the title becomes a button with a chevron that collapses the section body
// (Extensions tab); the caller owns the state and hides the body it names in `controls`.
import type { ReactNode } from "react";
import { Icon } from "./icons";

export function SectionHeader({
  title,
  meta,
  action,
  as: Tag = "h2",
  className = "",
  collapsed = false,
  onToggle,
  controls,
}: {
  title: string;
  meta?: ReactNode;
  action?: ReactNode;
  as?: "h2" | "h3";
  className?: string;
  collapsed?: boolean;
  onToggle?: () => void;
  controls?: string;
}) {
  return (
    <div className={`flex items-center gap-3 ${className}`}>
      <Tag className="text-label whitespace-nowrap text-text-tertiary">
        {onToggle ? (
          <button
            type="button"
            onClick={onToggle}
            aria-expanded={!collapsed}
            aria-controls={collapsed ? undefined : controls}
            className="-mx-1 flex cursor-pointer items-center gap-1.5 rounded-xs px-1 uppercase outline-none hover:text-text focus-visible:shadow-focus"
          >
            <Icon name={collapsed ? "chev-r" : "chev-d"} size={12} />
            {title}
          </button>
        ) : (
          title
        )}
      </Tag>
      <span aria-hidden="true" className="h-px flex-1 bg-line" />
      {meta && <span className="truncate text-[11px] whitespace-nowrap text-text-muted">{meta}</span>}
      {action}
    </div>
  );
}
