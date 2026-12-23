// Rail (COMPONENTS.md "Rail", T-151): the column of tool buttons at the window's right edge. Each
// button has its icon over its name, so nothing has to be guessed or cut short, and can carry a count
// or a live dot. A pressed button's panel is showing.
import type { PointerEvent, ReactNode } from "react";
import { Icon, type IconName } from "./icons";
import { StatusDot } from "./StatusDot";

/** Width of the rail, which panels beside it have to leave free. */
export const RAIL_WIDTH = 64;

export function Rail({
  children,
  className = "",
  "aria-label": ariaLabel,
}: {
  children: ReactNode;
  /** Where it sits in the page's grid. */
  className?: string;
  "aria-label": string;
}) {
  return (
    <nav
      aria-label={ariaLabel}
      style={{ width: RAIL_WIDTH }}
      className={`relative z-40 flex min-h-0 shrink-0 flex-col items-center gap-1 overflow-y-auto border-l border-line-strong bg-surface-sunk ${className}`}
    >
      {children}
    </nav>
  );
}

export function RailButton({
  icon,
  label,
  shortcut,
  pressed,
  count,
  live = false,
  detail,
  onClick,
  onPointerDown,
}: {
  /** An icon name, or a small graphic of 18px such as `ShareRing`. */
  icon: IconName | ReactNode;
  label: string;
  shortcut?: string;
  pressed: boolean;
  count?: number;
  live?: boolean;
  /** What the count, dot or graphic says, in words ("4 files changed"). Read out and in the tooltip. */
  detail?: string;
  onClick: () => void;
  onPointerDown?: (e: PointerEvent<HTMLButtonElement>) => void;
}) {
  const name = detail ? `${label}, ${detail}` : label;
  return (
    <button
      type="button"
      aria-pressed={pressed}
      aria-label={name}
      title={shortcut ? `${name} (${shortcut})` : name}
      onClick={onClick}
      onPointerDown={onPointerDown}
      className="relative flex h-[50px] w-14 shrink-0 cursor-pointer touch-none flex-col items-center justify-center gap-1 rounded-lg text-[11px] leading-none text-text-muted transition-colors duration-[120ms] outline-none hover:bg-surface-raised hover:text-text focus-visible:shadow-focus aria-pressed:bg-surface-raised aria-pressed:text-text"
    >
      {typeof icon === "string" ? <Icon name={icon as IconName} size={18} /> : icon}
      <span>{label}</span>
      {count ? (
        <span
          aria-hidden="true"
          className={`absolute top-0.5 grid h-4 min-w-4 place-items-center rounded-full border border-line-strong bg-surface-overlay font-mono text-[11px] leading-none text-text tabular-nums ${
            count > 9 ? "-right-1 px-0.5" : "right-0.5 px-1"
          }`}
        >
          {count > 99 ? "99+" : count}
        </span>
      ) : live ? (
        <span aria-hidden="true" className="absolute top-1.5 right-2.5 flex">
          <StatusDot status="running" />
        </span>
      ) : null}
    </button>
  );
}

/** A small ring that fills with a share (0 to 100), amber from 75 and red from 90. */
export function ShareRing({ pct, size = 18 }: { pct: number; size?: number }) {
  const around = 2 * Math.PI * 7;
  const tone = pct >= 90 ? "text-danger" : pct >= 75 ? "text-warning" : "";
  return (
    <svg width={size} height={size} viewBox="0 0 18 18" fill="none" aria-hidden="true" className="shrink-0">
      <circle cx="9" cy="9" r="7" strokeWidth="2.4" className="stroke-line-strong" />
      <circle
        cx="9"
        cy="9"
        r="7"
        strokeWidth="2.4"
        strokeLinecap="round"
        stroke="currentColor"
        strokeDasharray={`${(Math.min(100, Math.max(0, pct)) / 100) * around} ${around}`}
        transform="rotate(-90 9 9)"
        className={tone}
      />
    </svg>
  );
}
