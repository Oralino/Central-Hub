import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { DOCK_DEFAULT_HEIGHT } from "./dockFormat";

const STEP = 16;

/**
 * The drag handle on the top edge of the Terminals dock (T-094): an accessible horizontal separator.
 * Dragging up makes the dock taller; arrow keys move it by 16px and Home resets it.
 */
export function DockResizer({ height, onHeight }: { height: number; onHeight: (h: number) => void }) {
  const [dragging, setDragging] = useState(false);
  const start = useRef({ y: 0, h: 0 });
  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    start.current = { y: e.clientY, h: height };
    setDragging(true);
  };
  const move = (e: PointerEvent<HTMLDivElement>) => {
    if (dragging) onHeight(start.current.h + (start.current.y - e.clientY));
  };
  const up = (e: PointerEvent<HTMLDivElement>) => {
    if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
    setDragging(false);
  };
  const key = (e: KeyboardEvent<HTMLDivElement>) => {
    const by = { ArrowUp: STEP, ArrowDown: -STEP }[e.key];
    if (by) {
      e.preventDefault();
      onHeight(height + by);
    } else if (e.key === "Home") {
      e.preventDefault();
      onHeight(DOCK_DEFAULT_HEIGHT);
    }
  };
  useEffect(() => {
    if (!dragging) return;
    const { cursor, userSelect } = document.body.style;
    document.body.style.cursor = "row-resize";
    document.body.style.userSelect = "none";
    return () => {
      document.body.style.cursor = cursor;
      document.body.style.userSelect = userSelect;
    };
  }, [dragging]);
  return (
    <div
      role="separator"
      aria-orientation="horizontal"
      aria-label="Resize the Terminals dock"
      aria-valuenow={height}
      aria-valuetext={`${height} pixels tall`}
      tabIndex={0}
      title="Drag to resize. Double-click or Home to reset."
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onDoubleClick={() => onHeight(DOCK_DEFAULT_HEIGHT)}
      onKeyDown={key}
      className="group absolute -top-[3px] left-0 z-10 flex h-1.5 w-full cursor-row-resize items-center outline-none"
    >
      <span
        className={`block h-px w-full transition-colors duration-[120ms] group-hover:bg-accent group-focus-visible:h-0.5 group-focus-visible:bg-accent ${dragging ? "bg-accent" : "bg-transparent"}`}
      />
    </div>
  );
}
