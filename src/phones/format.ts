// Pure display helpers for Settings > Phones (T-188): pairing code grouping, countdown text,
// paired phone activity lines, and shortening Tailscale machine DNS names. Kept free of Tauri
// and React imports so `tests/phones.test.ts` can exercise them directly under Node.

/** Formats an 8-character pairing code into two space-separated groups of four. */
export function formatPairingCode(code: string): string {
  const clean = code.replace(/\s+/g, "").toUpperCase();
  if (clean.length <= 4) return clean;
  return clean.replace(/(.{4})(?=.)/g, "$1 ");
}

/** Formats remaining pairing seconds as `m:ss`, clamping negative values to `0:00`. */
export function formatCountdown(secondsLeft: number): string {
  const clamped = Math.max(0, Math.floor(secondsLeft));
  const minutes = Math.floor(clamped / 60);
  const seconds = clamped % 60;
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

/** Extracts the short machine name from a Tailscale MagicDNS host (e.g. `pc.tail1.ts.net`). */
export function shortMachineName(dnsName: string): string {
  const trimmed = dnsName.trim().replace(/\.$/, "");
  const dot = trimmed.indexOf(".");
  return dot > 0 ? trimmed.slice(0, dot) : trimmed;
}

function isSameLocalDay(a: Date, b: Date): boolean {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
}

/** Formats when a phone was added: "Added today", "Added yesterday", or "Added December 20". */
export function formatAdded(addedMs: number, nowMs = Date.now()): string {
  if (!Number.isFinite(addedMs) || addedMs <= 0) return "Added recently";
  const added = new Date(addedMs);
  const now = new Date(nowMs);
  if (isSameLocalDay(added, now)) return "Added today";
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (isSameLocalDay(added, yesterday)) return "Added yesterday";
  const sameYear = added.getFullYear() === now.getFullYear();
  const formatted = new Intl.DateTimeFormat("en-US", {
    month: "long",
    day: "numeric",
    ...(sameYear ? {} : { year: "numeric" }),
  }).format(added);
  return `Added ${formatted}`;
}

/** Formats when a phone was last seen: "used just now", "used 2 minutes ago", "used 3 weeks ago". */
export function formatLastUsed(lastUsedMs: number, nowMs = Date.now()): string {
  if (!Number.isFinite(lastUsedMs) || lastUsedMs <= 0) return "never used";
  const minutes = Math.floor((nowMs - lastUsedMs) / 60_000);
  const ago = (n: number, unit: string) => `used ${n} ${unit}${n === 1 ? "" : "s"} ago`;
  if (minutes < 1) return "used just now";
  if (minutes < 60) return ago(minutes, "minute");
  if (minutes < 24 * 60) return ago(Math.floor(minutes / 60), "hour");
  const days = Math.floor(minutes / (24 * 60));
  return days < 14 ? ago(days, "day") : ago(Math.floor(days / 7), "week");
}

/** Combines added and last-used times into one comma-separated line for a paired phone row. */
export function formatPhoneActivity(addedMs: number, lastUsedMs: number, nowMs = Date.now()): string {
  return `${formatAdded(addedMs, nowMs)}, ${formatLastUsed(lastUsedMs, nowMs)}`;
}
