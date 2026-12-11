import { useCallback, useEffect, useRef, useState } from "react";

/** A value read from the core: still loading, ready, or failed (kept apart from empty data). */
export type Loaded<T> = { status: "loading" } | { status: "ready"; value: T } | { status: "failed" };

/**
 * Runs `load` once on mount and again on `reload()`. The latest call wins, and nothing is set
 * after unmount. `load` is read from the latest render, so it may be an inline closure.
 */
export function useLoaded<T>(load: () => Promise<T>): [Loaded<T>, () => void] {
  const [state, setState] = useState<Loaded<T>>({ status: "loading" });
  const [round, setRound] = useState(0);
  const loadRef = useRef(load);
  loadRef.current = load;

  useEffect(() => {
    let alive = true;
    loadRef
      .current()
      .then((value) => alive && setState({ status: "ready", value }))
      .catch(() => alive && setState({ status: "failed" }));
    return () => {
      alive = false;
    };
  }, [round]);

  const reload = useCallback(() => setRound((r) => r + 1), []);
  return [state, reload];
}
