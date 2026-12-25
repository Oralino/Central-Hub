// State of the side panel (T-151): one column showing one or two tools, picked on the rail or from
// each half's header. Open state, widths and split share persist in localStorage; the lower half is
// session-only and never equals the top tool. In a narrow window the panel slides over the chat and
// starts closed. Used by App; the pure layout rules live in panelTools.ts.
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
} from "react";
import { NEW_CHAT_OWNER } from "../artifacts/store";
import {
  clampSplit,
  clampWidth,
  closeBelow as closeBelowLayout,
  defaultWidth,
  openTool,
  pressRailTool,
  readSplit,
  readWidths,
  setBelowTool,
  setTopTool,
  SPLIT_DEFAULT,
  swapHalves,
  widthFor,
  type PanelTool,
} from "./panelTools";

const OPEN_KEY = "hub.panel.open";
const WIDTHS_KEY = "hub.panel.widths";
const SPLIT_KEY = "hub.panel.split";
/** Widths from before T-151, read once as a starting point. */
const OLD_ACTIVITY_WIDTH_KEY = "hub.panel.width";
const OLD_SIDE_WIDTH_KEY = "hub.panel.sideWidth";
/** Below this window width the panel no longer fits beside the chat and slides over it. */
const DOCK_MIN_WINDOW = 1200;
/** Minimum pointer movement (px) before a rail press becomes a drag onto the panel. */
const DRAG_THRESHOLD = 6;

/** The key a chat with no id yet (a new chat) uses; its state moves to the chat once it exists. */
export const NEW_CHAT_KEY = NEW_CHAT_OWNER;

const read = (key: string): string | null => {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
};
const save = (key: string, value: string) => {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Storage can be unavailable; the setting still applies until the app closes.
  }
};

export type PanelMode = "docked" | "overlay";
export type DropZone = "top" | "below";

export interface RailDragState {
  tool: PanelTool;
  x: number;
  y: number;
  zone: DropZone | null;
}

export interface PanelState {
  /** How the panel is showing, or null when it is hidden. */
  mode: PanelMode | null;
  tool: PanelTool;
  below: PanelTool | null;
  split: number;
  setSplit: (s: number | null) => void;
  width: number;
  setWidth: (w: number | null) => void;
  /** Rail press: removes a shown tool, or replaces the top half. */
  pressTool: (tool: PanelTool) => void;
  /** Owner action (file link, Review): keeps the tool in the lower half if already there, else top. */
  show: (tool: PanelTool) => void;
  /** Switches the top half (swapping if the tool is currently below). */
  setTop: (tool: PanelTool) => void;
  /** Switches or opens the lower half (swapping if the tool is currently on top). */
  setBelow: (tool: PanelTool) => void;
  /** Swaps the top and lower halves. */
  swap: () => void;
  /** Closes the lower half. */
  closeBelow: () => void;
  /** Shows or hides the panel, keeping its tool(s). */
  toggle: () => void;
  hide: () => void;
}

export function usePanel(): PanelState {
  const [open, setOpen] = useState(() => read(OPEN_KEY) !== "0");
  // Always Overview at launch, so starting Central never starts a shell or a web page.
  const [tools, setTools] = useState<{ tool: PanelTool; below: PanelTool | null }>({ tool: "overview", below: null });
  const [split, setSplitState] = useState(() => readSplit(read(SPLIT_KEY)));
  const [overlay, setOverlay] = useState(false);
  const [widths, setWidths] = useState(() =>
    readWidths(read(WIDTHS_KEY), read(OLD_ACTIVITY_WIDTH_KEY), read(OLD_SIDE_WIDTH_KEY)),
  );
  const [narrow, setNarrow] = useState(() => window.innerWidth < DOCK_MIN_WINDOW);

  useEffect(() => {
    const query = window.matchMedia(`(max-width: ${DOCK_MIN_WINDOW - 1}px)`);
    const update = () => {
      setNarrow(query.matches);
      setOverlay(false);
    };
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, []);

  const setShown = useCallback(
    (shown: boolean) => {
      if (narrow) return setOverlay(shown);
      setOpen(shown);
      save(OPEN_KEY, shown ? "1" : "0");
    },
    [narrow],
  );
  const toolsRef = useRef(tools);
  toolsRef.current = tools;
  const shown = narrow ? overlay : open;

  const applyLayout = useCallback(
    (
      fn: (cur: { open: boolean; tool: PanelTool; below: PanelTool | null }) => {
        open: boolean;
        tool: PanelTool;
        below: PanelTool | null;
      },
    ) => {
      const cur = toolsRef.current;
      const next = fn({ open: shown, tool: cur.tool, below: cur.below });
      if (cur.tool !== next.tool || cur.below !== next.below) {
        toolsRef.current = { tool: next.tool, below: next.below };
        setTools(toolsRef.current);
      }
      if (next.open !== shown) setShown(next.open);
    },
    [shown, setShown],
  );

  const pressTool = useCallback((t: PanelTool) => applyLayout((cur) => pressRailTool(cur, t)), [applyLayout]);
  const show = useCallback((t: PanelTool) => applyLayout((cur) => openTool(cur, t)), [applyLayout]);
  const setTop = useCallback((t: PanelTool) => applyLayout((cur) => setTopTool(cur, t)), [applyLayout]);
  const setBelow = useCallback((t: PanelTool) => applyLayout((cur) => setBelowTool(cur, t)), [applyLayout]);
  const swap = useCallback(
    () =>
      setTools((cur) => {
        const next = swapHalves({ open: true, tool: cur.tool, below: cur.below });
        return { tool: next.tool, below: next.below };
      }),
    [],
  );
  const closeBelow = useCallback(
    () =>
      setTools((cur) => {
        const next = closeBelowLayout({ open: true, tool: cur.tool, below: cur.below });
        return { tool: next.tool, below: next.below };
      }),
    [],
  );
  const hide = useCallback(() => setShown(false), [setShown]);
  const toggle = useCallback(() => setShown(!shown), [setShown, shown]);

  const setSplit = useCallback((s: number | null) => {
    const next = s === null ? SPLIT_DEFAULT : clampSplit(s);
    setSplitState(next);
    save(SPLIT_KEY, String(next));
  }, []);

  const { tool, below } = tools;
  const setWidth = useCallback(
    (w: number | null) => {
      setWidths((all) => {
        const next = { ...all };
        if (below) {
          if (w === null) delete next.split;
          else next.split = clampWidth(w);
        } else {
          next[tool] = w === null ? defaultWidth(tool) : clampWidth(w);
        }
        save(WIDTHS_KEY, JSON.stringify(next));
        return next;
      });
    },
    [tool, below],
  );

  return {
    mode: shown ? (narrow ? "overlay" : "docked") : null,
    tool,
    below,
    split,
    setSplit,
    width: widthFor(widths, tool, below),
    setWidth,
    pressTool,
    show,
    setTop,
    setBelow,
    swap,
    closeBelow,
    toggle,
    hide,
  };
}

/**
 * Dragging a rail button more than 6px onto the side panel shows top/bottom drop zones; dropping
 * places the tool there without firing a rail click. Escape cancels the drag. Used by App.
 */
export function useRailDrag({
  panelRef,
  panelShown,
  onOpenPanel,
  onDrop,
}: {
  panelRef: RefObject<HTMLElement | null>;
  panelShown: boolean;
  onOpenPanel: () => void;
  onDrop: (tool: PanelTool, zone: DropZone) => void;
}) {
  const [drag, setDrag] = useState<RailDragState | null>(null);
  const justDragged = useRef(false);
  // Ends a drag still going when the app goes away, so its window listeners don't stay behind.
  const cancelDrag = useRef<(() => void) | null>(null);
  useEffect(() => () => cancelDrag.current?.(), []);
  const callbacks = useRef({ panelShown, onOpenPanel, onDrop });
  callbacks.current = { panelShown, onOpenPanel, onDrop };

  const startDrag = useCallback(
    (tool: PanelTool, e: ReactPointerEvent<HTMLButtonElement>) => {
      if (e.button !== 0) return;
      // A press whose release never came (a second finger, a lost pointer) ends here.
      cancelDrag.current?.();
      justDragged.current = false;
      const startX = e.clientX;
      const startY = e.clientY;
      let active = false;
      let zone: DropZone | null = null;
      const savedUserSelect = document.body.style.userSelect;

      const finish = (apply: boolean) => {
        cancelDrag.current = null;
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        window.removeEventListener("pointercancel", onCancel);
        window.removeEventListener("keydown", onKey, true);
        if (!active) return;
        document.body.style.userSelect = savedUserSelect;
        justDragged.current = true;
        window.setTimeout(() => {
          justDragged.current = false;
        }, 0);
        setDrag(null);
        if (apply && zone) callbacks.current.onDrop(tool, zone);
      };

      const onMove = (ev: PointerEvent) => {
        if (!active) {
          if (Math.hypot(ev.clientX - startX, ev.clientY - startY) <= DRAG_THRESHOLD) return;
          active = true;
          document.body.style.userSelect = "none";
          if (!callbacks.current.panelShown) callbacks.current.onOpenPanel();
        }
        const rect = panelRef.current?.getBoundingClientRect();
        const inside =
          !!rect &&
          ev.clientX >= rect.left &&
          ev.clientX <= rect.right &&
          ev.clientY >= rect.top &&
          ev.clientY <= rect.bottom;
        zone = inside ? (ev.clientY < rect.top + rect.height / 2 ? "top" : "below") : null;
        setDrag({ tool, x: ev.clientX, y: ev.clientY, zone });
      };

      const onUp = () => finish(true);
      const onCancel = () => finish(false);
      const onKey = (ev: KeyboardEvent) => {
        if (ev.key === "Escape" && active) {
          ev.preventDefault();
          ev.stopPropagation();
          finish(false);
        }
      };

      cancelDrag.current = onCancel;
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      window.addEventListener("pointercancel", onCancel);
      window.addEventListener("keydown", onKey, true);
    },
    [panelRef],
  );

  /** True right after a drag ended, so the browser's click event doesn't also toggle the tool. */
  const consumeDragClick = useCallback(() => {
    if (!justDragged.current) return false;
    justDragged.current = false;
    return true;
  }, []);

  return { drag, startDrag, consumeDragClick };
}

type Fronts = Partial<Record<PanelTool, string>>;

/** Which tab is in front in each tool of each chat, for this session. A new chat that becomes a real
 * one keeps its choice. */
export function useFrontTabs(chatKey: string) {
  const [byChat, setByChat] = useState<Record<string, Fronts>>({});
  const setFront = useCallback(
    (tool: PanelTool, id: string | undefined) => setByChat((m) => ({ ...m, [chatKey]: { ...m[chatKey], [tool]: id } })),
    [chatKey],
  );
  const previousKey = useRef(chatKey);
  useEffect(() => {
    const was = previousKey.current;
    previousKey.current = chatKey;
    if (was !== chatKey && was === NEW_CHAT_KEY)
      setByChat((m) => (m[chatKey] === undefined && m[was] !== undefined ? { ...m, [chatKey]: m[was] } : m));
  }, [chatKey]);
  return [byChat[chatKey] ?? EMPTY, setFront] as const;
}
const EMPTY: Fronts = {};
