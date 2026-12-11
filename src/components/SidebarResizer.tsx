// Sidebar width (T-022): a drag handle on the sidebar's right edge, like Claude desktop.
// App.tsx owns the width (useSidebarWidth) and passes it to the grid; Sidebar.tsx renders
// the handle. 200 to 420 px, double-click resets to 240, arrow keys move it 16 px.
import { useEffect, useState, type KeyboardEvent, type PointerEvent } from "react";

const KEY = "hub.sidebar.width";
export const SIDEBAR_DEFAULT = 240;
const MIN = 200;
const MAX = 420;
const STEP = 16;

const clamp = (w: number) => Math.min(MAX, Math.max(MIN, Math.round(w)));

/** The remembered sidebar width and its setter (clamped, saved to localStorage). */
export function useSidebarWidth() {
  const [width, setWidth] = useState(() => {
    try {
      const saved = Number(localStorage.getItem(KEY));
      return saved ? clamp(saved) : SIDEBAR_DEFAULT;
    } catch {
      return SIDEBAR_DEFAULT;
    }
  });
  useEffect(() => {
    try {
      localStorage.setItem(KEY, String(width));
    } catch {
      // Storage off: the width still applies until the app closes.
    }
  }, [width]);
  return [width, (w: number) => setWidth(clamp(w))] as const;
}

/** The handle: an accessible vertical separator on the sidebar's right edge. */
export function SidebarResizer({ width, onWidth }: { width: number; onWidth: (w: number) => void }) {
  const [dragging, setDragging] = useState(false);

  // Pointer capture keeps the drag going when the cursor leaves the 6 px handle.
  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    setDragging(true);
  };
  const move = (e: PointerEvent<HTMLDivElement>) => {
    if (dragging) onWidth(e.clientX);
  };
  const up = (e: PointerEvent<HTMLDivElement>) => {
    if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
    setDragging(false);
  };
  const key = (e: KeyboardEvent<HTMLDivElement>) => {
    const by = { ArrowLeft: -STEP, ArrowRight: STEP }[e.key];
    if (by) {
      e.preventDefault();
      onWidth(width + by);
    } else if (e.key === "Home") {
      e.preventDefault();
      onWidth(SIDEBAR_DEFAULT);
    }
  };

  // While dragging, the whole window shows the resize cursor and text isn't selected.
  useEffect(() => {
    if (!dragging) return;
    const { cursor, userSelect } = document.body.style;
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
    return () => {
      document.body.style.cursor = cursor;
      document.body.style.userSelect = userSelect;
    };
  }, [dragging]);

  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize sidebar"
      aria-valuenow={width}
      aria-valuemin={MIN}
      aria-valuemax={MAX}
      aria-valuetext={`${width} pixels wide`}
      tabIndex={0}
      title="Drag to resize. Double-click or Home to reset."
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onDoubleClick={() => onWidth(SIDEBAR_DEFAULT)}
      onKeyDown={key}
      className="group absolute top-0 -right-[3px] z-10 h-full w-1.5 cursor-col-resize outline-none"
    >
      <span
        className={`mx-auto block h-full w-px transition-colors duration-[120ms] group-hover:bg-accent group-focus-visible:w-0.5 group-focus-visible:bg-accent ${dragging ? "bg-accent" : "bg-transparent"}`}
      />
    </div>
  );
}
