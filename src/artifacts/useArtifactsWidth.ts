// Width of the artifacts panel (T-064), owned by App so the grid can size its column before
// the lazy panel chunk loads. 420 px up to the window minus room for the chat.
import { useCallback, useState } from "react";

const MIN_WIDTH = 420;
const clampWidth = (w: number) => Math.round(Math.max(MIN_WIDTH, Math.min(w, window.innerWidth - 560)));

/** The panel's width, dragged on its left edge; remembered between sessions. */
export function useArtifactsWidth(): [number, (w: number) => void] {
  const [w, setW] = useState(() => {
    let saved = 0;
    try {
      saved = Number(localStorage.getItem("hub.artifacts.width"));
    } catch {
      // Storage off: start at half the window.
    }
    return clampWidth(saved > 0 ? saved : window.innerWidth * 0.5);
  });
  const save = useCallback((next: number) => {
    const c = clampWidth(next);
    setW(c);
    try {
      localStorage.setItem("hub.artifacts.width", String(c));
    } catch {
      // Storage off: the width still applies until the app closes.
    }
  }, []);
  return [w, save];
}
