// ListRow (COMPONENTS.md "ListRow"): one selectable row in a dense list, such as a file in
// a tree, a changed file or a commit. Leading slot, label, trailing slot; selected rows get
// the raised surface and a left accent bar. `indent` steps 12px per level for trees. `detail`
// adds a muted second line (the row grows to fit it); `pointer` shows the pointer cursor.
import type { ReactNode } from "react";

export function ListRow({
  selected = false,
  indent = 0,
  lead,
  trail,
  title,
  onClick,
  onDoubleClick,
  mono = false,
  detail,
  pointer = false,
  children,
  "aria-expanded": ariaExpanded,
}: {
  selected?: boolean;
  indent?: number;
  lead?: ReactNode;
  trail?: ReactNode;
  title?: string;
  onClick?: () => void;
  onDoubleClick?: () => void;
  mono?: boolean;
  detail?: ReactNode;
  pointer?: boolean;
  children: ReactNode;
  "aria-expanded"?: boolean;
}) {
  return (
    <button
      type="button"
      title={title}
      aria-current={selected || undefined}
      aria-expanded={ariaExpanded}
      onClick={onClick}
      onDoubleClick={onDoubleClick}
      style={indent ? { paddingLeft: `${8 + indent * 12}px` } : undefined}
      className={`flex w-full min-w-0 items-center gap-2 rounded-sm border-l-2 pr-2 pl-2 text-left text-[12px] transition-colors duration-[120ms] ${
        detail !== undefined ? "min-h-10 py-1" : "h-7"
      } ${pointer ? "cursor-pointer" : ""} ${mono ? "font-mono" : ""} ${
        selected
          ? "border-l-accent bg-surface-raised text-text"
          : "border-l-transparent text-text-secondary hover:bg-surface-raised hover:text-text"
      }`}
    >
      {lead !== undefined && <span className="flex shrink-0 items-center text-text-tertiary">{lead}</span>}
      {detail !== undefined ? (
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="truncate">{children}</span>
          <span className="truncate text-[11px] text-text-muted">{detail}</span>
        </span>
      ) : (
        <span className="min-w-0 flex-1 truncate">{children}</span>
      )}
      {trail !== undefined && <span className="flex shrink-0 items-center gap-1.5">{trail}</span>}
    </button>
  );
}
