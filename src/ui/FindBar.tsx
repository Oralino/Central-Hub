// FindBar (COMPONENTS.md "FindBar"): the small floating bar for finding text on a page, at the
// top right of its area. A field, "2 of 5", previous, next and close. Enter goes to the next
// match, Shift+Enter to the previous, Esc closes. The parent decides what is searched.
import { useEffect, useRef } from "react";
import { Button } from "./Button";
import { Icon } from "./icons";

export function FindBar({
  value,
  onChange,
  current,
  total,
  onStep,
  onClose,
  label = "Find in chat",
  className = "",
}: {
  value: string;
  onChange: (v: string) => void;
  /** Zero-based index of the current match; -1 when there is none. */
  current: number;
  total: number;
  onStep: (dir: 1 | -1) => void;
  onClose: () => void;
  label?: string;
  className?: string;
}) {
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);
  const none = value !== "" && total === 0;
  return (
    <div
      role="search"
      className={`flex items-center gap-1.5 rounded-xl border border-line-strong bg-surface-overlay py-1.5 pr-2 pl-3 shadow-overlay ${className}`}
    >
      <Icon name="search" size={13} className="shrink-0 text-text-muted" />
      <input
        ref={input}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            onStep(e.shiftKey ? -1 : 1);
          } else if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            onClose();
          }
        }}
        aria-label={label}
        placeholder="Find"
        spellCheck={false}
        className="w-[170px] bg-transparent px-1.5 text-[13px] text-text outline-none placeholder:text-text-muted focus-visible:shadow-none!"
      />
      <span
        className={`min-w-12 text-right font-mono text-[11px] tabular-nums ${none ? "text-danger" : "text-text-muted"}`}
        role="status"
        aria-live="polite"
      >
        {value === "" ? "" : total === 0 ? "No matches" : `${current + 1} of ${total}`}
      </span>
      <Button
        variant="ghost"
        size="sm"
        iconOnly
        icon="chev-u"
        aria-label="Previous match"
        disabled={total === 0}
        onClick={() => onStep(-1)}
      />
      <Button
        variant="ghost"
        size="sm"
        iconOnly
        icon="chev-d"
        aria-label="Next match"
        disabled={total === 0}
        onClick={() => onStep(1)}
      />
      <Button variant="ghost" size="sm" iconOnly icon="x" aria-label="Close find" onClick={onClose} />
    </div>
  );
}
