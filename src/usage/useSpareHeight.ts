// How much taller the Usage chart can be before the page scrolls (T-157). Used by TokensSection.
import { useLayoutEffect, useRef, useState, type RefObject } from "react";

/** Marks the scrolling area and the page inside it; set by UsageView. */
export const SCROLL_ATTR = "data-usage-scroll";

/**
 * The height left under the page, 0 to `max`, given to the chart in `column`. Beside the column sits
 * the list of rows: its length is left out, so "Show more" doesn't resize the chart. Off while
 * `enabled` is false (a chart that sets its own height).
 */
export function useSpareHeight(column: RefObject<HTMLElement | null>, max: number, enabled: boolean): number {
  const [extra, setExtra] = useState(0);
  // What the page is laid out with now, so a measurement can be corrected for it.
  const applied = useRef(extra);
  applied.current = extra;

  useLayoutEffect(() => {
    const col = column.current;
    const grid = col?.parentElement;
    const scroller = col?.closest<HTMLElement>(`[${SCROLL_ATTR}]`);
    const page = scroller?.firstElementChild as HTMLElement | null | undefined;
    if (!enabled || !col || !grid || !scroller || !page) return;
    const measure = () => {
      const list = col.nextElementSibling as HTMLElement | null;
      const beside = list !== null && list.offsetTop === col.offsetTop;
      const needed = page.offsetHeight - (beside ? grid.offsetHeight - col.offsetHeight : 0);
      const style = getComputedStyle(scroller);
      const room = scroller.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom);
      setExtra(Math.floor(Math.min(max, Math.max(0, applied.current + room - needed))));
    };
    measure();
    const observer = new ResizeObserver(measure);
    for (const el of [scroller, page, col]) observer.observe(el);
    return () => observer.disconnect();
  }, [column, max, enabled]);

  return extra;
}
