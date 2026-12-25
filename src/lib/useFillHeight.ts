// Gives the last box of a page the height that is left in the window, so a log or a diff grows with it (T-161).
// Used by the Jobs tab's Activity (the output) and Review (the changes).
import { useLayoutEffect, useRef, useState, type RefObject } from "react";

/** The nearest ancestor that scrolls up and down. */
function findScroller(el: HTMLElement): HTMLElement | null {
  let cur = el.parentElement;
  while (cur) {
    const oy = getComputedStyle(cur).overflowY;
    if (oy === "auto" || oy === "scroll") return cur;
    cur = cur.parentElement;
  }
  return null;
}

/** The box's height in px: what is spare below it in the scrolling page, and at least `min`. Measured while visible. */
export function useFillHeight(box: RefObject<HTMLElement | null>, visible: boolean, min: number): number {
  const [height, setHeight] = useState(min);
  const applied = useRef(min);
  applied.current = height;

  useLayoutEffect(() => {
    const el = box.current;
    const scroller = el && findScroller(el);
    const content = scroller?.firstElementChild;
    if (!visible || !el || !scroller || !content) return;
    const measure = () => {
      // Nothing to measure while another tab is in front.
      if (scroller.clientHeight <= 0 || el.offsetHeight <= 0) return;
      const padding = parseFloat(getComputedStyle(scroller).paddingBottom) || 0;
      const bottom = scroller.getBoundingClientRect().top + scroller.clientTop + scroller.clientHeight - padding;
      const spare = bottom - (content.getBoundingClientRect().bottom + scroller.scrollTop);
      setHeight(Math.floor(Math.max(min, applied.current + spare)));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(scroller);
    observer.observe(content);
    return () => observer.disconnect();
  }, [box, visible, min]);

  return height;
}
