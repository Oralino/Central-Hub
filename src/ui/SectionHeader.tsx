// SectionHeader (COMPONENTS.md "SectionHeader"): uppercase label, hairline rule, optional meta
// and action. Screens group with these and space, not with nested boxes.
import type { ReactNode } from "react";

export function SectionHeader({
  title,
  meta,
  action,
  as: Tag = "h2",
  className = "",
}: {
  title: string;
  meta?: ReactNode;
  action?: ReactNode;
  as?: "h2" | "h3";
  className?: string;
}) {
  return (
    <div className={`flex items-center gap-3 ${className}`}>
      <Tag className="text-[11px] font-medium tracking-[.04em] whitespace-nowrap text-text-tertiary uppercase">{title}</Tag>
      <span aria-hidden="true" className="h-px flex-1 bg-line" />
      {meta && <span className="truncate text-[11px] whitespace-nowrap text-text-muted">{meta}</span>}
      {action}
    </div>
  );
}
