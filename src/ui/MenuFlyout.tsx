// MenuFlyout (COMPONENTS.md "MenuFlyout"): a second list beside an open Menu, opened from one of
// its rows (the model menu's provider rows). It is drawn inside the menu's own element, so
// clicks in it count as clicks in the menu, but positioned against the window, to the right of the
// menu and level with the row. Pair it with the Menu's `reserveRight` so the menu shifts left.
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

const GAP = 6;
const EDGE = 8;

export function MenuFlyout({
  anchor,
  width,
  label,
  children,
}: {
  /** The row it opened from; the flyout lines up with it. */
  anchor: HTMLElement | null;
  width: number;
  /** Accessible name. */
  label: string;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ top: number; left: number; maxHeight: number } | null>(null);

  useLayoutEffect(() => {
    if (!anchor) return;
    const place = () => {
      const menu = anchor.closest<HTMLElement>('[role="menu"]');
      const box = ref.current;
      if (!menu || !box) return;
      const m = menu.getBoundingClientRect();
      const a = anchor.getBoundingClientRect();
      const height = box.scrollHeight;
      const maxHeight = window.innerHeight - 2 * EDGE;
      const shown = Math.min(height, maxHeight);
      const top = Math.min(Math.max(EDGE, a.top - 8), window.innerHeight - EDGE - shown);
      setPos({ top, left: m.right + GAP, maxHeight });
    };
    place();
    // The menu shifts left when the flyout opens, a frame after this renders: measure again.
    const frame = requestAnimationFrame(() => requestAnimationFrame(place));
    window.addEventListener("resize", place);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("resize", place);
    };
  }, [anchor, children]);

  return (
    <div
      ref={ref}
      role="group"
      aria-label={label}
      onKeyDown={(e) => {
        // Left arrow goes back to the row that opened this list.
        if (e.key === "ArrowLeft") {
          e.preventDefault();
          e.stopPropagation();
          anchor?.querySelector<HTMLElement>("button")?.focus();
        }
      }}
      style={{
        width,
        top: pos?.top ?? 0,
        left: pos?.left ?? 0,
        maxHeight: pos?.maxHeight,
        visibility: pos ? "visible" : "hidden",
      }}
      className="fixed z-50 overflow-y-auto rounded-lg border border-line-strong bg-surface-overlay p-1 shadow-overlay"
    >
      {children}
    </div>
  );
}
