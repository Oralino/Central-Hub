// Number formats shared by every screen, so a token count or a cost reads the same everywhere.

/** Token counts: "940", "18.4k", "184k", "1.57M", "48.2M", "1.20B". */
export function formatTokens(count: number): string {
  if (!Number.isFinite(count) || count <= 0) return "0";
  if (count >= 1_000_000_000) {
    const b = count / 1_000_000_000;
    return b >= 10 ? `${b.toFixed(1)}B` : `${b.toFixed(2)}B`;
  }
  if (count >= 1_000_000) {
    const m = count / 1_000_000;
    return m >= 10 ? `${m.toFixed(1)}M` : `${m.toFixed(2)}M`;
  }
  if (count >= 1_000) {
    const k = count / 1_000;
    return k >= 100 ? `${Math.round(k)}k` : `${k.toFixed(1)}k`;
  }
  return String(Math.round(count));
}

/** Memory in MB as people read it: "84 MB", "1.2 GB", "5.3 GB". */
export function formatMb(mb: number): string {
  if (!Number.isFinite(mb) || mb <= 0) return "0 MB";
  return mb >= 1000 ? `${(mb / 1024).toFixed(1)} GB` : `${Math.round(mb)} MB`;
}

/** US dollars with cents: "$0.00", "$6.10". */
export function formatUsd(amount: number): string {
  if (!Number.isFinite(amount) || amount <= 0) return "$0.00";
  return `$${amount.toFixed(2)}`;
}

/** A duration in whole seconds: "45s", "2m 05s". */
export function formatElapsed(totalSeconds: number): string {
  const s = Math.max(0, Math.round(totalSeconds));
  return s < 60 ? `${s}s` : `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s`;
}

/**
 * A limit's reset time in words: "Resets in 2h 14m · today at 3:30 PM". A time that is already
 * words (the CLI's own "Resets Thu 00:00") is returned as it is; an ISO time is turned into the
 * countdown plus the owner's local day and time.
 */
export function formatResetTime(raw: string | null, now: number = Date.now()): string | null {
  if (!raw) return null;
  const ms = Date.parse(raw);
  if (Number.isNaN(ms)) return raw;
  const mins = Math.round((ms - now) / 60000);
  if (mins <= 0) return "Resets any moment now";
  const days = Math.floor(mins / 1440);
  const hours = Math.floor((mins % 1440) / 60);
  const rest = mins % 60;
  const left = days > 0 ? `${days}d ${hours}h` : hours > 0 ? `${hours}h ${rest}m` : `${rest}m`;
  const at = new Date(ms);
  const today = new Date(now);
  const tomorrow = new Date(now + 86_400_000);
  const day =
    at.toDateString() === today.toDateString()
      ? "today"
      : at.toDateString() === tomorrow.toDateString()
        ? "tomorrow"
        : at.toLocaleDateString([], { weekday: "short", month: "short", day: "numeric" });
  const time = at.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  return `Resets in ${left} · ${day} at ${time}`;
}
