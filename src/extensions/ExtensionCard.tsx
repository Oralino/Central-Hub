// One extension as a card in the grid view (T-103): kind icon, name, two lines of what it does,
// its source and an on/off switch. Rendered by ExtensionsView; the whole card opens the details
// drawer through an invisible button laid over it (the switch sits above that button, because
// buttons cannot nest).
import type { Extension } from "./api";
import type { RowAction } from "./ExtensionRow";
import { Highlight, KIND_LABEL, KindIcon, SourceChip, StatusDot } from "./ui";
import { Badge, Card, Toggle } from "../ui";

/** The on/off switch for a toggleable extension, a read-only badge, or the plain state. Used by the card and list row. */
export function ExtensionSwitch({ ext, onAction }: { ext: Extension; onAction: (a: RowAction) => void }) {
  if (ext.canToggle) {
    return (
      <Toggle
        checked={ext.enabled}
        onChange={() => onAction("toggle")}
        aria-label={`${ext.name}: ${ext.enabled ? "on, turn off" : "off, turn on"}`}
      />
    );
  }
  if (ext.readOnly) return <Badge title={ext.readOnlyReason ?? undefined}>Read-only</Badge>;
  return <StatusDot enabled={ext.enabled} />;
}

export default function ExtensionCard({
  ext,
  q,
  selected,
  onSelect,
  onAction,
}: {
  ext: Extension;
  q: string;
  selected: boolean;
  onSelect: () => void;
  onAction: (a: RowAction) => void;
}) {
  const dim = ext.enabled ? "" : "text-text-muted";
  return (
    <Card
      className={`relative flex min-h-[132px] flex-col gap-2.5 p-3.5 transition-colors duration-[120ms] hover:border-line-strong hover:bg-surface-raised ${
        selected ? "border-text-muted" : ""
      }`}
    >
      <button
        type="button"
        data-row
        onClick={onSelect}
        aria-current={selected ? "true" : undefined}
        aria-label={`Details for ${ext.name}`}
        className="absolute inset-0 rounded-lg"
      />
      <div className="pointer-events-none flex items-start gap-2.5">
        <span className="flex size-[34px] shrink-0 items-center justify-center rounded-md border border-line bg-surface-sunk">
          <KindIcon kind={ext.kind} />
        </span>
        <span className="min-w-0 flex-1">
          <span className={`block truncate font-medium ${ext.enabled ? "text-text" : dim}`}>
            <Highlight text={ext.name} q={q} />
          </span>
          <span className="block truncate text-[12px] text-text-muted">
            {KIND_LABEL[ext.kind]}
            {ext.parent ? ` · in ${ext.parent}` : ""}
          </span>
        </span>
        <span className="pointer-events-auto relative">
          <ExtensionSwitch ext={ext} onAction={onAction} />
        </span>
      </div>
      <p className={`pointer-events-none line-clamp-2 flex-1 ${ext.enabled ? "text-text-secondary" : dim}`}>
        {ext.description && <Highlight text={ext.description} q={q} />}
      </p>
      <div className="pointer-events-none flex items-center gap-2">
        <SourceChip tool={ext.tool} />
        {ext.sharedWith.length > 0 && (
          <Badge mono title="Available to hub agents on other tools">{`+${ext.sharedWith.length} shared`}</Badge>
        )}
        <span className="flex-1" />
        {!ext.enabled && ext.canToggle && <Badge>Off</Badge>}
      </div>
    </Card>
  );
}
