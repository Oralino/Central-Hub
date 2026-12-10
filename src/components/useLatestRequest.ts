import { useCallback, useEffect, useRef } from "react";

// Guards async loads against races (T-012 finding 12): `begin()` returns a check that is
// true only while this is still the newest request of that kind and the view is mounted,
// so a slow older reply or a reply after unmount never overwrites newer state.
// Used by UsageView, SettingsView and RosterView.
export function useLatestRequest(): () => () => boolean {
  const seq = useRef(0);
  useEffect(
    () => () => {
      // Unmount: every request still in flight is now stale.
      seq.current += 1;
    },
    [],
  );
  return useCallback(() => {
    const mine = ++seq.current;
    return () => mine === seq.current;
  }, []);
}
