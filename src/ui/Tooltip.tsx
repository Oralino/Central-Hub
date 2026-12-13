// Tooltip (COMPONENTS.md "Tooltip"): a small floating label for a chart value, an icon-only
// button's name or a disabled control's reason. Shows after `delay` on hover and at once on
// keyboard focus, sits above its trigger (below when there's no room), and is rendered in a
// portal so scroll containers never clip it. The trigger gets `aria-describedby` while open.
import {
  cloneElement,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type FocusEvent,
  type MouseEvent,
  type ReactElement,
  type ReactNode,
  type Ref,
} from "react";
import { createPortal } from "react-dom";

const GAP = 6;
const EDGE = 8;

type TriggerProps = {
  ref?: Ref<HTMLElement>;
  onMouseEnter?: (e: MouseEvent<HTMLElement>) => void;
  onMouseLeave?: (e: MouseEvent<HTMLElement>) => void;
  onFocus?: (e: FocusEvent<HTMLElement>) => void;
  onBlur?: (e: FocusEvent<HTMLElement>) => void;
  "aria-describedby"?: string;
};

function setRef<T>(ref: Ref<T> | undefined, value: T | null) {
  if (typeof ref === "function") ref(value);
  else if (ref) (ref as { current: T | null }).current = value;
}

export function Tooltip({
  content,
  children,
  delay = 400,
  side = "top",
}: {
  content: ReactNode;
  /** One element that accepts a ref and mouse and focus handlers (a button, a div, an SVG rect). */
  children: ReactElement;
  /** Hover delay in ms; chart values use a short one. */
  delay?: number;
  /** Preferred side; flips when there's no room. */
  side?: "top" | "bottom";
}) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);
  const triggerRef = useRef<HTMLElement | null>(null);
  const tipRef = useRef<HTMLDivElement>(null);
  const timer = useRef<number | undefined>(undefined);

  const show = useCallback(
    (wait: number) => {
      window.clearTimeout(timer.current);
      if (wait <= 0) setOpen(true);
      else timer.current = window.setTimeout(() => setOpen(true), wait);
    },
    [setOpen],
  );
  const hide = useCallback(() => {
    window.clearTimeout(timer.current);
    setOpen(false);
    setPos(null);
  }, []);

  useEffect(() => () => window.clearTimeout(timer.current), []);

  // Place it once it has rendered and its size is known.
  useLayoutEffect(() => {
    if (!open || !triggerRef.current || !tipRef.current) return;
    const anchor = triggerRef.current.getBoundingClientRect();
    const tip = tipRef.current.getBoundingClientRect();
    const roomAbove = anchor.top - GAP - EDGE >= tip.height;
    const roomBelow = window.innerHeight - anchor.bottom - GAP - EDGE >= tip.height;
    const above = side === "top" ? roomAbove || !roomBelow : !roomBelow && roomAbove;
    const left = anchor.left + anchor.width / 2 - tip.width / 2;
    setPos({
      top: above ? anchor.top - GAP - tip.height : anchor.bottom + GAP,
      left: Math.min(Math.max(EDGE, left), window.innerWidth - tip.width - EDGE),
    });
  }, [open, side, content]);

  // Esc closes it; a scroll moves the trigger away, so close then too.
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") hide();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("scroll", hide, true);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("scroll", hide, true);
    };
  }, [open, hide]);

  if (content === null || content === undefined || content === "") return children;

  const props = children.props as TriggerProps;
  const trigger = cloneElement(children as ReactElement<TriggerProps>, {
    ref: (el: HTMLElement | null) => {
      triggerRef.current = el;
      setRef(props.ref, el);
    },
    onMouseEnter: (e) => {
      props.onMouseEnter?.(e);
      show(delay);
    },
    onMouseLeave: (e) => {
      props.onMouseLeave?.(e);
      hide();
    },
    onFocus: (e) => {
      props.onFocus?.(e);
      // Only keyboard focus shows it at once; a click's focus waits for the hover delay.
      if (e.currentTarget.matches(":focus-visible")) show(0);
    },
    onBlur: (e) => {
      props.onBlur?.(e);
      hide();
    },
    "aria-describedby": open ? [props["aria-describedby"], id].filter(Boolean).join(" ") : props["aria-describedby"],
  });

  return (
    <>
      {trigger}
      {open &&
        createPortal(
          <div
            ref={tipRef}
            id={id}
            role="tooltip"
            className="pointer-events-none fixed z-50 max-w-72 rounded-md border border-line-strong bg-surface-overlay px-2.5 py-1.5 text-[12px] wrap-anywhere text-text shadow-overlay"
            style={pos ? { top: pos.top, left: pos.left } : { top: 0, left: 0, visibility: "hidden" }}
          >
            {content}
          </div>,
          document.body,
        )}
    </>
  );
}

/** One row of a chart tooltip: the series swatch, its name and its value in mono. */
export function TooltipRow({ swatch, label, value }: { swatch: string; label: string; value: string }) {
  return (
    <div className="flex items-center gap-2">
      <span aria-hidden="true" className={`size-2 shrink-0 rounded-xs ${swatch}`} />
      <span className="flex-1 text-text-secondary">{label}</span>
      <span className="pl-4 font-mono text-text tabular-nums">{value}</span>
    </div>
  );
}

/** The muted time line at the top of a chart tooltip. */
export function TooltipTitle({ children }: { children: ReactNode }) {
  return <div className="mb-1 text-[11px] text-text-muted">{children}</div>;
}
