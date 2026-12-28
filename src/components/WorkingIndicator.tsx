// The row under a running reply (T-056): spinner, elapsed time and RAM. What the agent does right now is
// in the reply's own work line (T-207). Used by ChatView; once the reply ends, the reply's "Done in" row
// takes this row's place.
import { useNow } from "../lib/useNow";
import { formatMb } from "../lib/format";
import { chatRam, useRamNow } from "../ram/useRam";
import { Icon, Spinner } from "../ui";

export function WorkingIndicator({
  startedAt,
  runId,
  waiting,
}: {
  startedAt: number;
  /** Shows the RAM of the reply's processes when it has any (T-063). */
  runId: string;
  /** A question or permission request in this chat waits for the owner. */
  waiting: boolean;
}) {
  const now = useNow(1000);
  const ram = chatRam(useRamNow(), runId);
  const s = Math.max(0, Math.floor((now - startedAt) / 1000));
  return (
    <p className="flex min-h-7 min-w-0 items-center gap-2 text-[12px] text-text-muted" role="status">
      <Spinner />
      <span className="text-text-secondary">{waiting ? "Waiting for your answer" : "Working"}</span>
      <span className="font-mono text-[11px] tabular-nums">
        {Math.floor(s / 60)}:{String(s % 60).padStart(2, "0")}
      </span>
      {ram?.running && ram.mb > 0 && (
        <span
          className="ml-auto flex shrink-0 items-center gap-1.5 font-mono text-[11px] tabular-nums"
          aria-label={`This reply's agent uses ${formatMb(ram.mb)} of RAM`}
        >
          <Icon name="cpu" size={12} />
          {formatMb(ram.mb)}
        </span>
      )}
    </p>
  );
}
