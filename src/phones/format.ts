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

/** Formats when a phone was last seen: "used just now", "used 2 minutes ago", "used 3 days ago". */
export function formatLastUsed(lastUsedMs: number, nowMs = Date.now()): string {
  if (!Number.isFinite(lastUsedMs) || lastUsedMs <= 0) return "never used";
  const diffMs = Math.max(0, nowMs - lastUsedMs);
  const minutes = Math.floor(diffMs / 60_000);
  if (minutes < 1) return "used just now";
  if (minutes === 1) return "used 1 minute ago";
  if (minutes < 60) return `used ${minutes} minutes ago`;
  const hours = Math.floor(minutes / 60);
  if (hours === 1) return "used 1 hour ago";
  if (hours < 24) return `used ${hours} hours ago`;
  const days = Math.floor(hours / 24);
  if (days === 1) return "used 1 day ago";
  if (days < 14) return `used ${days} days ago`;
  const weeks = Math.floor(days / 7);
  if (weeks < 8) return `used ${weeks} weeks ago`;
  const used = new Date(lastUsedMs);
  const now = new Date(nowMs);
  const sameYear = used.getFullYear() === now.getFullYear();
  const formatted = new Intl.DateTimeFormat("en-US", {
    month: "long",
    day: "numeric",
    ...(sameYear ? {} : { year: "numeric" }),
  }).format(used);
  return `used ${formatted}`;
}

/** Combines added and last-used times into one comma-separated line for a paired phone row. */
export function formatPhoneActivity(addedMs: number, lastUsedMs: number, nowMs = Date.now()): string {
  return `${formatAdded(addedMs, nowMs)}, ${formatLastUsed(lastUsedMs, nowMs)}`;
}
