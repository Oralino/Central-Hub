// The jobs that ended while the owner was in another window (T-165), so Home can say so. App keeps the
// list, because Home isn't on screen when a job ends, and saves it so a restart doesn't lose it.
import { useCallback, useEffect, useRef, useState } from "react";
import type { Job } from "../jobs/api";
import { justEnded } from "./home";

const KEY = "hub.home.awayJobs";
const MAX = 20;

function read(): string[] {
  try {
    const ids: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(ids) ? ids.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

export function useAwayJobs(jobs: Job[]): { awayJobs: string[]; clearAwayJobs: () => void } {
  const [awayJobs, setAwayJobs] = useState(read);
  const before = useRef<Map<string, Job["status"]>>(new Map());

  useEffect(() => {
    const ended = document.hasFocus() ? [] : justEnded(before.current, jobs);
    before.current = new Map(jobs.map((j) => [j.id, j.status]));
    if (ended.length > 0) setAwayJobs((ids) => [...new Set([...ended, ...ids])].slice(0, MAX));
  }, [jobs]);

  useEffect(() => {
    try {
      localStorage.setItem(KEY, JSON.stringify(awayJobs));
    } catch {
      // Storage can be unavailable; the list still works until the app closes.
    }
  }, [awayJobs]);

  const clearAwayJobs = useCallback(() => setAwayJobs((ids) => (ids.length === 0 ? ids : [])), []);
  return { awayJobs, clearAwayJobs };
}
