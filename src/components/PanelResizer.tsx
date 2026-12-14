import { useEffect, useState, type KeyboardEvent, type PointerEvent } from "react";

const STEP = 16;

/**
 * The drag handle on the left edge of a right-hand panel (T-077): an accessible vertical
 * separator. The panel sits against the window's right edge, so its width is the distance from
 * the cursor to that edge.
 */
export function PanelResizer({
  label,
  width,
  min,
  max,
  initial,
  onWidth,
}: {
  label: string;
  width: number;
  min: number;
  max: number;
  initial: number;
  onWidth: (w: number) => void;
}) {
  const [dragging, setDragging] = useState(false);
  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    setDragging(true);
  };
  const move = (e: PointerEvent<HTMLDivElement>) => {
    if (dragging) onWidth(window.innerWidth - e.clientX);
  };
  const up = (e: PointerEvent<HTMLDivElement>) => {
    if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
    setDragging(false);
  };
  const key = (e: KeyboardEvent<HTMLDivElement>) => {
    const by = { ArrowLeft: STEP, ArrowRight: -STEP }[e.key];
    if (by) {
      e.preventDefault();
      onWidth(width + by);
    } else if (e.key === "Home") {
      e.preventDefault();
      onWidth(initial);
    }
  };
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
      aria-label={label}
      aria-valuenow={width}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuetext={`${width} pixels wide`}
      tabIndex={0}
      title="Drag to resize. Double-click or Home to reset."
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onDoubleClick={() => onWidth(initial)}
      onKeyDown={key}
      className="group absolute top-0 -left-[3px] z-10 h-full w-1.5 cursor-col-resize outline-none"
    >
      <span
        className={`mx-auto block h-full w-px transition-colors duration-[120ms] group-hover:bg-accent group-focus-visible:w-0.5 group-focus-visible:bg-accent ${dragging ? "bg-accent" : "bg-transparent"}`}
      />
    </div>
  );
}
