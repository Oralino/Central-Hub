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

/** US dollars with cents: "$0.00", "$6.10". */
export function formatUsd(amount: number): string {
  if (!Number.isFinite(amount) || amount <= 0) return "$0.00";
  return `$${amount.toFixed(2)}`;
}
