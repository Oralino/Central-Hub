// State of the two right-hand panels (T-077): the Activity panel (what the chat
// is doing) and the side panel (tabs for the open artifacts). Each has its own switch.
//
// Wide window: with the side panel closed, Activity is docked on the right. Opening the side panel
// takes that column, so Activity steps aside; its switch then shows it as a small card floating
// over the top right of the chat. Narrow window: each panel slides over the chat, one at a time.
// Activity's open state and both widths are remembered in localStorage. The side panel is per chat:
// each chat keeps its own open or closed state for this session, and it is always closed when the
// app starts, so it never opens by itself.
import { useCallback, useEffect, useRef, useState } from "react";
import { NEW_CHAT_OWNER } from "../artifacts/store";

const ACTIVITY_KEY = "hub.panel.open";
const ACTIVITY_WIDTH_KEY = "hub.panel.width";
const SIDE_WIDTH_KEY = "hub.panel.sideWidth";
export const ACTIVITY_DEFAULT = 340;
export const ACTIVITY_MIN = 280;
export const ACTIVITY_MAX = 560;
export const SIDE_DEFAULT = 520;
export const SIDE_MIN = 380;
export const SIDE_MAX = 960;
/** Below this window width the panels no longer fit beside the chat and slide over it. */
const DOCK_MIN_WINDOW = 1200;

const clamp = (w: number, min: number, max: number) => Math.min(max, Math.max(min, Math.round(w)));

function read<T>(key: string, fallback: T, parse: (raw: string) => T | null): T {
  try {
    const raw = localStorage.getItem(key);
    if (raw === null) return fallback;
    return parse(raw) ?? fallback;
  } catch {
    return fallback;
  }
}

function save(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Storage can be unavailable; the setting still applies until the app closes.
  }
}

export type ActivityMode = "docked" | "float" | "overlay";
export type SideMode = "docked" | "overlay";

export interface PanelState {
  /** How the Activity panel is showing, or null when it is not. */
  activity: ActivityMode | null;
  /** How the side panel is showing, or null when it is not. */
  side: SideMode | null;
  /** Switch states: whether the panel is "on" as the owner sees it. */
  activityOn: boolean;
  sideOn: boolean;
  /** Wide window: Activity is the docked column (no side panel). */
  activityWidth: number;
  setActivityWidth: (w: number) => void;
  sideWidth: number;
  setSideWidth: (w: number) => void;
  toggleActivity: () => void;
  toggleSide: () => void;
  hideActivity: () => void;
  hideSide: () => void;
  /** Opens the side panel (for a shortcut or a new tab). */
  showSide: () => void;
}

/** The key a chat with no id yet (a new chat) uses; its state moves to the chat once it exists. */
export const NEW_CHAT_KEY = NEW_CHAT_OWNER;

export function usePanel(chatKey: string): PanelState {
  const [activityOpen, setActivityOpen] = useState(() => read(ACTIVITY_KEY, true, (r) => r === "1"));
  const [sideByChat, setSideByChat] = useState<Record<string, boolean>>({});
  const sideOpen = sideByChat[chatKey] ?? false;
  const [asked, setAsked] = useState(false);
  const [overlay, setOverlay] = useState<"activity" | "side" | null>(null);
  const [activityWidth, setActivityWidthState] = useState(() =>
    read(ACTIVITY_WIDTH_KEY, ACTIVITY_DEFAULT, (r) =>
      Number(r) ? clamp(Number(r), ACTIVITY_MIN, ACTIVITY_MAX) : null,
    ),
  );
  const [sideWidth, setSideWidthState] = useState(() =>
    read(SIDE_WIDTH_KEY, SIDE_DEFAULT, (r) => (Number(r) ? clamp(Number(r), SIDE_MIN, SIDE_MAX) : null)),
  );
  const [narrow, setNarrow] = useState(() => window.innerWidth < DOCK_MIN_WINDOW);

  useEffect(() => {
    const query = window.matchMedia(`(max-width: ${DOCK_MIN_WINDOW - 1}px)`);
    const update = () => {
      setNarrow(query.matches);
      setOverlay(null);
    };
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, []);

  const setActivityWidth = useCallback((w: number) => {
    const next = clamp(w, ACTIVITY_MIN, ACTIVITY_MAX);
    setActivityWidthState(next);
    save(ACTIVITY_WIDTH_KEY, String(next));
  }, []);
  const setSideWidth = useCallback((w: number) => {
    const next = clamp(w, SIDE_MIN, SIDE_MAX);
    setSideWidthState(next);
    save(SIDE_WIDTH_KEY, String(next));
  }, []);

  const writeActivity = useCallback((open: boolean) => {
    setActivityOpen(open);
    save(ACTIVITY_KEY, open ? "1" : "0");
  }, []);
  const writeSide = useCallback(
    (open: boolean) => {
      setSideByChat((m) => ({ ...m, [chatKey]: open }));
      setAsked(false);
    },
    [chatKey],
  );

  // Another chat is open: its own side panel state applies, and what was asked for here does not
  // carry over. A new chat that becomes a real one keeps the panel it had.
  const previousKey = useRef(chatKey);
  useEffect(() => {
    const was = previousKey.current;
    previousKey.current = chatKey;
    if (was === chatKey) return;
    setAsked(false);
    setOverlay(null);
    if (was === NEW_CHAT_KEY) {
      setSideByChat((m) => (m[chatKey] === undefined && m[was] !== undefined ? { ...m, [chatKey]: m[was] } : m));
    }
  }, [chatKey]);

  const toggleActivity = useCallback(() => {
    if (narrow) setOverlay((o) => (o === "activity" ? null : "activity"));
    else if (sideOpen) setAsked((a) => !a);
    else writeActivity(!activityOpen);
  }, [narrow, sideOpen, activityOpen, writeActivity]);
  const toggleSide = useCallback(() => {
    if (narrow) setOverlay((o) => (o === "side" ? null : "side"));
    else writeSide(!sideOpen);
  }, [narrow, sideOpen, writeSide]);
  const hideActivity = useCallback(() => {
    if (narrow) setOverlay((o) => (o === "activity" ? null : o));
    else if (sideOpen) setAsked(false);
    else writeActivity(false);
  }, [narrow, sideOpen, writeActivity]);
  const hideSide = useCallback(() => {
    if (narrow) setOverlay((o) => (o === "side" ? null : o));
    else writeSide(false);
  }, [narrow, writeSide]);
  const showSide = useCallback(() => {
    if (narrow) setOverlay("side");
    else writeSide(true);
  }, [narrow, writeSide]);

  const activity: ActivityMode | null = narrow
    ? overlay === "activity"
      ? "overlay"
      : null
    : sideOpen
      ? asked
        ? "float"
        : null
      : activityOpen
        ? "docked"
        : null;
  const side: SideMode | null = narrow ? (overlay === "side" ? "overlay" : null) : sideOpen ? "docked" : null;
  return {
    activity,
    side,
    activityOn: activity !== null,
    sideOn: side !== null,
    activityWidth,
    setActivityWidth,
    sideWidth,
    setSideWidth,
    toggleActivity,
    toggleSide,
    hideActivity,
    hideSide,
    showSide,
  };
}
