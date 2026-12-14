// AttachChip (COMPONENTS.md "AttachChip"): one attached file above the composer's text box,
// with its size and a remove button. A file that could not be prepared shows its reason.
import type { ReactNode } from "react";
import { Button } from "./Button";
import { Icon } from "./icons";
import { Spinner } from "./Spinner";

export function AttachChip({
  name,
  kind,
  meta,
  state = "ready",
  error,
  onRemove,
}: {
  name: string;
  kind: "image" | "file";
  /** Size and what was done to it, such as "212 KB (shrunk from 3.1 MB)". */
  meta?: ReactNode;
  state?: "ready" | "busy" | "error";
  /** Shown in place of `meta` when `state` is "error". */
  error?: string;
  onRemove: () => void;
}) {
  return (
    <div
      className={`flex h-9 max-w-[420px] items-center gap-2 rounded-lg border bg-surface-raised pr-1 pl-1.5 text-[12px] ${
        state === "error" ? "border-danger/40" : "border-line"
      }`}
    >
      <span className="flex size-6 shrink-0 items-center justify-center rounded-md bg-surface-card text-text-muted">
        {state === "busy" ? <Spinner /> : <Icon name={kind === "image" ? "image" : "file"} size={13} />}
      </span>
      <span className="min-w-0 truncate font-medium text-text">{name}</span>
      {state === "error" ? (
        <span className="shrink-0 whitespace-nowrap text-danger">{error}</span>
      ) : (
        meta && <span className="shrink-0 whitespace-nowrap text-text-muted">{meta}</span>
      )}
      <Button variant="ghost" size="sm" iconOnly icon="x" aria-label={`Remove ${name}`} onClick={onRemove} />
    </div>
  );
}
