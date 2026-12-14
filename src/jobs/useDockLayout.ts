// The Terminals dock's height and collapsed state (T-094), kept in localStorage so they survive a restart.
import { useCallback, useEffect, useState } from "react";
import { DOCK_DEFAULT_HEIGHT, clampDockHeight } from "./dockFormat";

const HEIGHT_KEY = "hub.jobs.dock.height";
const COLLAPSED_KEY = "hub.jobs.dock.collapsed";

function readHeight(): number {
  const stored = Number(localStorage.getItem(HEIGHT_KEY));
  return clampDockHeight(Number.isFinite(stored) && stored > 0 ? stored : DOCK_DEFAULT_HEIGHT, window.innerHeight);
}

export function useDockLayout() {
  const [height, setHeightState] = useState(readHeight);
  const [collapsed, setCollapsed] = useState(() => localStorage.getItem(COLLAPSED_KEY) === "1");

  const setHeight = useCallback((h: number) => {
    const next = clampDockHeight(h, window.innerHeight);
    setHeightState(next);
    localStorage.setItem(HEIGHT_KEY, String(next));
  }, []);

  const toggle = useCallback(() => {
    setCollapsed((c) => {
      localStorage.setItem(COLLAPSED_KEY, c ? "0" : "1");
      return !c;
    });
  }, []);

  // A smaller window must not leave the dock taller than 60% of it.
  useEffect(() => {
    const onResize = () => setHeightState((h) => clampDockHeight(h, window.innerHeight));
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  return { height, setHeight, collapsed, toggle };
}
