// Live count of failed API provider entries for the Sidebar amber badge (T-193).
// Reads api_providers once on mount and refreshes whenever `api-providers-changed` fires.
import { useCallback, useEffect, useState } from "react";
import { api } from "./client";
import { failedEntryCount } from "./display";

/** Returns the number of connected API providers whose state is `failed`. */
export function useFailedProvidersCount(): number {
  const [count, setCount] = useState(0);

  const refresh = useCallback(() => {
    api
      .apiProviders()
      .then((snap) => setCount(failedEntryCount(snap.entries)))
      .catch(() => {});
  }, []);

  useEffect(() => {
    refresh();
    let disposed = false;
    let off: (() => void) | null = null;
    api
      .onApiProvidersChanged(refresh)
      .then((fn) => {
        if (disposed) fn();
        else off = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      off?.();
    };
  }, [refresh]);

  return count;
}
