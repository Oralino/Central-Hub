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
