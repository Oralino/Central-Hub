// One row of the extensions list plus its "…" action menu. Rendered by ExtensionsView; the
// row is a button, the menu a sibling button (buttons cannot nest).
import type { Extension } from "./api";
import { ExtensionSwitch } from "./ExtensionCard";
import { Highlight, KindIcon, SourceChip } from "./ui";
import { Button, Menu, MenuItem, MenuSeparator } from "../ui";

export type RowAction = "edit" | "toggle" | "reveal" | "remove";

export default function ExtensionRow({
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
  const hasMenu = ext.canEdit || ext.canToggle || ext.canReveal || ext.canRemove;
  return (
    <div
      className={`relative flex items-center border-b border-line ${selected ? "bg-surface-raised" : "hover:bg-surface-raised"}`}
    >
      <button
        data-row
        data-ext={ext.id}
        onClick={onSelect}
        aria-current={selected ? "true" : undefined}
        className="flex min-w-0 flex-1 items-center gap-2 px-3 py-2 text-left"
      >
        <KindIcon kind={ext.kind} />
        <span className="min-w-0 flex-1">
          <span className="flex items-baseline gap-1.5">
            <span className="truncate text-text">
              <Highlight text={ext.name} q={q} />
            </span>
            {ext.parent && <span className="shrink-0 text-[11px] text-text-muted">in {ext.parent}</span>}
          </span>
          {ext.description && (
            <span className="block truncate text-text-secondary">
              <Highlight text={ext.description} q={q} />
            </span>
          )}
        </span>
        <SourceChip tool={ext.tool} />
      </button>
      <span className="shrink-0 px-1.5">
        <ExtensionSwitch ext={ext} onAction={onAction} />
      </span>
      {hasMenu ? <RowMenu ext={ext} onAction={onAction} /> : <span className="w-8 shrink-0" />}
    </div>
  );
}

function RowMenu({ ext, onAction }: { ext: Extension; onAction: (a: RowAction) => void }) {
  return (
    <span className="shrink-0 pr-1.5">
      <Menu
        label={`Actions for ${ext.name}`}
        placement="bottom-end"
        width={168}
        trigger={(props) => (
          <Button
            {...props}
            variant="ghost"
            size="sm"
            iconOnly
            icon="more"
            aria-label={`More actions for ${ext.name}`}
          />
        )}
      >
        {ext.canEdit && <MenuItem onSelect={() => onAction("edit")}>Edit</MenuItem>}
        {ext.canToggle && (
          <MenuItem onSelect={() => onAction("toggle")}>{ext.enabled ? "Turn off" : "Turn on"}</MenuItem>
        )}
        {ext.canReveal && (
          <MenuItem icon="folder" onSelect={() => onAction("reveal")}>
            Show in folder
          </MenuItem>
        )}
        {ext.canRemove && (
          <>
            <MenuSeparator />
            <MenuItem icon="trash" tone="danger" onSelect={() => onAction("remove")}>
              Remove
            </MenuItem>
          </>
        )}
      </Menu>
    </span>
  );
}
