// State of the side panel (T-151): one panel that shows one tool at a time, picked on the rail.
// Whether it is open, and which tool shows, stay as they are when the chat changes; which tab is in
// front belongs to each chat. Each tool keeps its own width. In a narrow window the panel slides over
// the chat and starts closed. Used by App; the rules it follows are in panelTools.ts.
import { useCallback, useEffect, useRef, useState } from "react";
import { NEW_CHAT_OWNER } from "../artifacts/store";
import { clampWidth, readWidths, type PanelTool } from "./panelTools";

const OPEN_KEY = "hub.panel.open";
const WIDTHS_KEY = "hub.panel.widths";
/** Widths from before T-151, read once as a starting point. */
const OLD_ACTIVITY_WIDTH_KEY = "hub.panel.width";
const OLD_SIDE_WIDTH_KEY = "hub.panel.sideWidth";
/** Below this window width the panel no longer fits beside the chat and slides over it. */
const DOCK_MIN_WINDOW = 1200;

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

export interface PanelState {
  /** How the panel is showing, or null when it is hidden. */
  mode: PanelMode | null;
  tool: PanelTool;
  width: number;
  setWidth: (w: number | null) => void;
  /** Shows a tool. */
  show: (tool: PanelTool) => void;
  /** Shows or hides the panel, keeping its tool. */
  toggle: () => void;
  hide: () => void;
}

export function usePanel(): PanelState {
  const [open, setOpen] = useState(() => read(OPEN_KEY) !== "0");
  // Always Overview at launch, so starting Central never starts a shell or a web page.
  const [tool, setTool] = useState<PanelTool>("overview");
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
  const shown = narrow ? overlay : open;
  const show = useCallback(
    (next: PanelTool) => {
      setTool(next);
      setShown(true);
    },
    [setShown],
  );
  const hide = useCallback(() => setShown(false), [setShown]);
  const toggle = useCallback(() => setShown(!shown), [setShown, shown]);

  const setWidth = useCallback(
    (w: number | null) => {
      setWidths((all) => {
        const next = { ...all, [tool]: w === null ? readWidths(null, null, null)[tool] : clampWidth(w) };
        save(WIDTHS_KEY, JSON.stringify(next));
        return next;
      });
    },
    [tool],
  );

  return {
    mode: shown ? (narrow ? "overlay" : "docked") : null,
    tool,
    width: widths[tool],
    setWidth,
    show,
    toggle,
    hide,
  };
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
