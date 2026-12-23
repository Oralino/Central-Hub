// Shared pieces of the artifact bodies (T-064): the second header row, the version picker,
// and the hook that tells the panel header what Copy, Download and Open act on.
import { useEffect, type ReactNode } from "react";
import { Button, Icon, Menu, MenuButton, MenuItem, MenuNote } from "../ui";
import { formatAge } from "../lib/time";
import { registerExport, setUnsaved, type ArtifactExport, type ArtifactVersion } from "./store";

/** Second header row: what the artifact shows, then its own tools on the right. */
export function SubHeader({
  children,
  right,
  wrap = false,
}: {
  children: ReactNode;
  right?: ReactNode;
  /** For a bar with many buttons: in a narrow panel they go on a second line. */
  wrap?: boolean;
}) {
  return (
    <div
      className={`flex shrink-0 items-center gap-x-3 border-b border-line bg-surface-sunk px-3 text-[12px] text-text-muted ${
        wrap ? "min-h-10 flex-wrap gap-y-1 py-1.5" : "h-10"
      }`}
    >
      <div className={`flex min-w-0 flex-1 items-center gap-2 ${wrap ? "basis-72" : ""}`}>{children}</div>
      {right && <div className="flex shrink-0 items-center gap-1.5">{right}</div>}
    </div>
  );
}

/** Notes that this artifact has edits not saved yet, so closing its tab asks first (T-151). */
export function useUnsaved(id: string, dirty: boolean) {
  useEffect(() => {
    setUnsaved(id, dirty);
    return () => setUnsaved(id, false);
  }, [id, dirty]);
}

const SOURCE_LABEL: Record<ArtifactVersion["source"], string> = {
  opened: "Opened",
  agent: "Agent edit",
  owner: "Your save",
  refresh: "Reloaded",
};

export const versionLabel = (v: ArtifactVersion) => `v${v.n} · ${SOURCE_LABEL[v.source]}`;

/**
 * Picks which version to view. `viewing` null means the latest (live) one; older versions
 * open read-only.
 */
export function VersionPicker({
  versions,
  viewing,
  onView,
}: {
  versions: ArtifactVersion[];
  viewing: number | null;
  onView: (n: number | null) => void;
}) {
  const latest = versions[versions.length - 1];
  const current = viewing === null ? latest : versions.find((v) => v.n === viewing);
  return (
    <Menu
      label="Versions"
      width={240}
      trigger={(t) => (
        <MenuButton trigger={t} icon="clock" aria-label="Versions">
          {current ? versionLabel(current) : "v1"}
        </MenuButton>
      )}
    >
      {versions.length <= 1 && <MenuNote>A new version appears each time the agent or you change it.</MenuNote>}
      {[...versions].reverse().map((v) => (
        <MenuItem
          key={v.n}
          checked={(viewing ?? latest?.n) === v.n}
          onSelect={() => onView(v.n === latest?.n ? null : v.n)}
          hint={<span className="font-mono">{formatAge(v.at)}</span>}
        >
          {versionLabel(v)}
          {v.n === latest?.n ? " (current)" : ""}
        </MenuItem>
      ))}
    </Menu>
  );
}

/** Registers what the panel header's Copy, Download and Open act on while this body is mounted. */
export function useArtifactExport(id: string, e: ArtifactExport | null) {
  useEffect(() => {
    registerExport(id, e);
    return () => registerExport(id, null);
  });
}

/** Loading and error states shared by the bodies. */
export function BodyState({
  loading,
  error,
  onRetry,
}: {
  loading?: boolean;
  error?: string | null;
  onRetry?: () => void;
}) {
  if (error)
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
        <span className="flex size-10 items-center justify-center rounded-lg border border-line bg-surface-card text-danger">
          <Icon name="alert" size={18} />
        </span>
        <p className="max-w-sm text-[13px] text-text-secondary">{error}</p>
        {onRetry && (
          <Button size="sm" icon="refresh" onClick={onRetry}>
            Try again
          </Button>
        )}
      </div>
    );
  if (loading)
    return <div className="flex flex-1 items-center justify-center text-[12px] text-text-muted">Loading…</div>;
  return null;
}

/** Git status code → short letter and tone for badges in the tree and file lists. */
export function statusMark(code: string | null): {
  letter: string;
  label: string;
  tone: "add" | "mod" | "del" | "none";
} {
  if (!code) return { letter: "", label: "Unchanged", tone: "none" };
  if (code === "??") return { letter: "U", label: "New, not in git yet", tone: "add" };
  const c = code.trim()[0] ?? "M";
  if (c === "A") return { letter: "A", label: "Added", tone: "add" };
  if (c === "D") return { letter: "D", label: "Deleted", tone: "del" };
  if (c === "R") return { letter: "R", label: "Renamed", tone: "mod" };
  if (c === "U") return { letter: "!", label: "Merge conflict", tone: "del" };
  return { letter: "M", label: "Modified", tone: "mod" };
}

export const TONE_TEXT = {
  add: "text-success",
  mod: "text-warning",
  del: "text-danger",
  none: "text-text-muted",
} as const;

/** The one-letter status, coloured and named for screen readers. */
export function StatusLetter({ code }: { code: string | null }) {
  const m = statusMark(code);
  if (!m.letter) return null;
  return (
    <span
      title={m.label}
      aria-label={m.label}
      className={`w-3 text-center font-mono text-[11px] font-semibold ${TONE_TEXT[m.tone]}`}
    >
      {m.letter}
    </span>
  );
}
