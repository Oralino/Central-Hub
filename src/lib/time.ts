// Time helpers shared by screens. The core sends times as Unix seconds, Unix milliseconds
// or ISO strings, depending on the module; `toTimestampMs` accepts all three.

/** Unix milliseconds for any time the core sends, or 0 when it can't be read. */
export function toTimestampMs(value: string | number | null | undefined): number {
  if (value === null || value === undefined) return 0;
  const trimmed = typeof value === "string" ? value.trim() : "";
  const n =
    typeof value === "number" ? value : /^\d+$/.test(trimmed) ? Number(trimmed) : Date.parse(trimmed);
  if (!Number.isFinite(n) || n <= 0) return 0;
  return n < 1e12 ? n * 1000 : n;
}

/** A compact age: "now", "4m", "2h", "3d", "5w". */
export function formatAge(fromMs: number, nowMs = Date.now()): string {
  const minutes = Math.floor(Math.max(0, nowMs - fromMs) / 60_000);
  if (minutes < 1) return "now";
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h`;
  const days = Math.floor(hours / 24);
  return days < 14 ? `${days}d` : `${Math.floor(days / 7)}w`;
}

/** A compact duration: "45s", "34m", "2h 05m". */
export function formatDuration(ms: number): string {
  const seconds = Math.floor(Math.max(0, ms) / 1000);
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m`;
  return `${Math.floor(minutes / 60)}h ${String(minutes % 60).padStart(2, "0")}m`;
}
