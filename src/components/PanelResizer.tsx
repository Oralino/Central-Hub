import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent, type RefObject } from "react";

const STEP = 16;
const SPLIT_STEP = 0.04;
/** Released below this share of the minimum width, the panel hides. */
const SHUT_SHARE = 0.6;

/**
 * The drag handle on the left edge of a right-hand panel (T-077): an accessible vertical
 * separator. The panel ends `offset` pixels from the window's right edge (the rail beside it), so its
 * width is the distance from the cursor to there. Letting go far below the minimum width hides it.
 */
export function PanelResizer({
  label,
  width,
  min,
  max,
  offset = 0,
  onWidth,
  onShut,
}: {
  label: string;
  width: number;
  min: number;
  max: number;
  offset?: number;
  /** Null resets to the default width. */
  onWidth: (w: number | null) => void;
  onShut: () => void;
}) {
  const [dragging, setDragging] = useState(false);
  // The width before the drag, so a panel dragged shut comes back at a useful size.
  const startWidth = useRef(width);
  const widthAt = (e: PointerEvent) => window.innerWidth - offset - e.clientX;
  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    startWidth.current = width;
    setDragging(true);
  };
  const move = (e: PointerEvent<HTMLDivElement>) => {
    if (dragging) onWidth(widthAt(e));
  };
  const up = (e: PointerEvent<HTMLDivElement>) => {
    // On release, not while dragging: hiding the panel mid-drag would take the handle with it.
    if (dragging && e.type === "pointerup" && widthAt(e) < min * SHUT_SHARE) {
      onWidth(startWidth.current);
      onShut();
    }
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
      onWidth(null);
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
      onDoubleClick={() => onWidth(null)}
      onKeyDown={key}
      className="group absolute top-0 -left-[3px] z-10 h-full w-1.5 cursor-col-resize outline-none"
    >
      <span
        className={`mx-auto block h-full w-px transition-colors duration-[120ms] group-hover:bg-accent group-focus-visible:w-0.5 group-focus-visible:bg-accent ${dragging ? "bg-accent" : "bg-transparent"}`}
      />
    </div>
  );
}

/**
 * Horizontal divider between the side panel's top and lower halves (T-151): pointer-captured drag,
 * arrow keys in 4% steps, and double-click or Home to reset to the default share.
 */
export function SplitResizer({
  split,
  min,
  max,
  containerRef,
  onSplit,
}: {
  split: number;
  min: number;
  max: number;
  containerRef: RefObject<HTMLDivElement | null>;
  /** Null resets to the default split share. */
  onSplit: (next: number | null) => void;
}) {
  const [dragging, setDragging] = useState(false);

  const shareAt = (e: PointerEvent) => {
    const rect = containerRef.current?.getBoundingClientRect();
    if (!rect || rect.height <= 0) return split;
    return (e.clientY - rect.top) / rect.height;
  };
  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    setDragging(true);
  };
  const move = (e: PointerEvent<HTMLDivElement>) => {
    if (dragging) onSplit(shareAt(e));
  };
  const up = (e: PointerEvent<HTMLDivElement>) => {
    if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
    setDragging(false);
  };
  const key = (e: KeyboardEvent<HTMLDivElement>) => {
    const by = { ArrowUp: -SPLIT_STEP, ArrowDown: SPLIT_STEP }[e.key];
    if (by) {
      e.preventDefault();
      onSplit(split + by);
    } else if (e.key === "Home") {
      e.preventDefault();
      onSplit(null);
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

  const pct = Math.round(split * 100);
  return (
    <div
      role="separator"
      aria-orientation="horizontal"
      aria-label="Resize the two halves"
      aria-valuenow={pct}
      aria-valuemin={Math.round(min * 100)}
      aria-valuemax={Math.round(max * 100)}
      aria-valuetext={`${pct}% for the top half`}
      tabIndex={0}
      title="Drag to resize. Double-click or Home to reset."
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onDoubleClick={() => onSplit(null)}
      onKeyDown={key}
      className="group relative z-10 col-start-1 row-start-4 -my-1 flex h-2 cursor-row-resize touch-none items-center outline-none"
    >
      <span
        className={`block w-full transition-colors duration-150 group-hover:h-0.5 group-hover:bg-accent group-focus-visible:h-0.5 group-focus-visible:bg-accent ${dragging ? "h-0.5 bg-accent" : "h-px bg-line-strong"}`}
      />
    </div>
  );
}
