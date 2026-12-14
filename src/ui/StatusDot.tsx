// StatusDot (COMPONENTS.md "StatusDot"): 6px state dot, next to its word unless the row says it.
// "blocked" (T-090) is the one status drawn as an icon, so it never reads as a plain warning dot.
import { Icon } from "./icons";

export type Status = "running" | "review" | "done" | "failed" | "idle" | "queued" | "blocked";

const DOT: Record<Status, string> = {
  running: "run-dot bg-accent shadow-live",
  review: "bg-warning",
  done: "bg-success",
  failed: "bg-danger",
  idle: "border border-text-muted bg-transparent",
  queued: "bg-text-muted",
  blocked: "",
};

export const STATUS_LABEL: Record<Status, string> = {
  running: "Running",
  review: "Needs review",
  done: "Done",
  failed: "Failed",
  idle: "Idle",
  queued: "Queued",
  blocked: "Blocked",
};

export function StatusDot({ status, label }: { status: Status; label?: string | true }) {
  const dot =
    status === "blocked" ? (
      <Icon name="pause" size={12} className="shrink-0 text-warning" />
    ) : (
      <span aria-hidden="true" className={`inline-block size-1.5 shrink-0 rounded-full ${DOT[status]}`} />
    );
  if (!label) return dot;
  return (
    <span className="inline-flex items-center gap-1.5 text-[12px] text-text-secondary">
      {dot}
      {label === true ? STATUS_LABEL[status] : label}
    </span>
  );
}
