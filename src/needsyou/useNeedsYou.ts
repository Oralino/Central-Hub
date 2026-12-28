// What waits for the owner, kept current (T-090): the core's list, read again when a job or
// task changes and when an approval arrives or ends. Read once by App for the sidebar count
// and the "Needs you" screen.
import { useCallback, useEffect, useRef, useState } from "react";
import { api as jobsApi } from "../jobs/client";
import { useApprovals } from "../approvals/store";
import { api } from "./client";
import type { NeedsYouItem } from "./api";

/** Wait this long for more events before reading the list, so a burst is one read. */
const REFRESH_DELAY_MS = 150;

export function useNeedsYou(): { items: NeedsYouItem[]; loading: boolean; error: string | null } {
  const [items, setItems] = useState<NeedsYouItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const alive = useRef(true);
  const timer = useRef<number | null>(null);
  const { pending } = useApprovals();
  const pendingKey = pending.map((p) => p.id).join(",");

  const refresh = useCallback(() => {
    api
      .needsYouList()
      .then((list) => {
        if (!alive.current) return;
        setItems(list);
        setError(null);
      })
      .catch((err) => {
        if (alive.current) setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (alive.current) setLoading(false);
      });
  }, []);

  const schedule = useCallback(() => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      timer.current = null;
      refresh();
    }, REFRESH_DELAY_MS);
  }, [refresh]);

  // A job or task changed state.
  useEffect(() => {
    alive.current = true;
    let unlisten: (() => void) | null = null;
    let disposed = false;
    refresh();
    jobsApi
      .onJobEvent((event) => {
        if (event.kind === "job_updated" || event.kind === "task_updated" || event.kind === "pr_updated") schedule();
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      alive.current = false;
      disposed = true;
      unlisten?.();
      if (timer.current !== null) window.clearTimeout(timer.current);
    };
  }, [refresh, schedule]);

  // An approval request arrived or ended.
  useEffect(() => {
    schedule();
  }, [pendingKey, schedule]);

  return { items, loading, error };
}
