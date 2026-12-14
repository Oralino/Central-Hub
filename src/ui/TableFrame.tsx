// TableFrame (COMPONENTS.md "TableFrame", T-089): the one look of a data table in a reply or in
// the file viewer. Cells wrap long words and paths, numbers sit right, the header stays put while
// the rows scroll, and a table wider than the column scrolls sideways inside its own frame.
// Optional Copy table and Download CSV buttons sit above it.
import type { ReactNode, ThHTMLAttributes, TdHTMLAttributes } from "react";
import { Button } from "./Button";

export function TableFrame({
  children,
  onCopy,
  onDownload,
  className = "my-3",
  tall = false,
}: {
  /** The `<tr>` rows (a `<thead>` and `<tbody>`). */
  children: ReactNode;
  onCopy?: () => void;
  onDownload?: () => void;
  className?: string;
  /** Fill the parent's height instead of stopping at 24rem (the file viewer). */
  tall?: boolean;
}) {
  return (
    <div className={`min-w-0 font-sans ${className}`}>
      {(onCopy || onDownload) && (
        <div className="mb-1.5 flex justify-end gap-1.5">
          {onCopy && (
            <Button size="sm" variant="secondary" icon="copy" onClick={onCopy}>
              Copy table
            </Button>
          )}
          {onDownload && (
            <Button size="sm" variant="secondary" icon="download" onClick={onDownload}>
              Download CSV
            </Button>
          )}
        </div>
      )}
      <div
        tabIndex={0}
        role="region"
        aria-label="Table"
        className={`overflow-auto rounded-lg border border-line bg-surface-card ${tall ? "max-h-full" : "max-h-96"}`}
      >
        <table className="w-full border-collapse font-sans text-[13px] leading-snug">{children}</table>
      </div>
    </div>
  );
}

export function Th({
  numeric,
  className = "",
  ...rest
}: ThHTMLAttributes<HTMLTableCellElement> & { numeric?: boolean }) {
  return (
    <th
      {...rest}
      className={`sticky top-0 z-10 max-w-80 min-w-24 border-b border-line bg-surface-card px-3 py-2 align-bottom text-[12px] font-normal wrap-anywhere text-text-muted ${numeric ? "text-right" : "text-left"} ${className}`}
    />
  );
}

export function Td({
  numeric,
  className = "",
  ...rest
}: TdHTMLAttributes<HTMLTableCellElement> & { numeric?: boolean }) {
  return (
    <td
      {...rest}
      className={`max-w-80 min-w-24 border-b border-line px-3 py-2.5 align-top wrap-anywhere ${numeric ? "text-right tabular-nums" : "text-left"} ${className}`}
    />
  );
}
