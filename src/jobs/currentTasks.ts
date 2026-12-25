// Kept apart from display.ts, which imports more, so its test runs without a bundler.
import type { Task } from "./api";

/**
 * The tasks without the tries that were replaced: retried ones, and failed or cancelled ones that a later task
 * with the same title made good. The same rule as `not_finished_error` in the core, so a job that went through
 * doesn't read as one with failures. Used by the Jobs list and a job's Tasks view.
 */
export const currentTasks = (tasks: Task[]): Task[] =>
  tasks.filter((t, i) => {
    if (t.status !== "failed" && t.status !== "cancelled") return true;
    if (t.summary?.startsWith("Retried as")) return false;
    return !tasks.slice(i + 1).some((l) => l.title === t.title && (l.status === "done" || l.status === "review"));
  });
