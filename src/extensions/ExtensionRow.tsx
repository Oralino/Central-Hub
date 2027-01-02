// One extension as one line of the list (T-159, T-212): logo, name, what it does, optional update
// button and its switch. Rendered by ExtensionsView; opens in place to ExtensionDetails.
import type { Extension, ExtensionUpdate, Tool, ToolStatus } from "./api";
import ExtensionDetails from "./ExtensionDetails";
import { GROK_FROM_CLAUDE, TOOL_LABEL } from "./list";
import { Highlight, toolProvider } from "./ui";
import { Button, ExpandRow, ProviderMark, Toggle } from "../ui";

export type RowAction = "edit" | "toggle" | "reveal" | "remove";

export default function ExtensionRow({
  ext,
  contents,
  update,
  updating,
  q,
  open,
  tools,
  onOpen,
  onAction,
  onUpdate,
  onShared,
}: {
  ext: Extension;
  /** What this plugin brings, listed in its details. */
  contents: Extension[];
  update?: ExtensionUpdate;
  updating?: boolean;
  q: string;
  open: boolean;
  tools: readonly ToolStatus[];
  onOpen: () => void;
  onAction: (a: RowAction) => void;
  onUpdate?: (u: ExtensionUpdate) => void;
  onShared: (id: string, tools: Tool[]) => void;
}) {
  const shared = ext.sharedWith.filter((t) => t !== ext.tool).map((t) => TOOL_LABEL[t]);
  const grokFromClaude = ext.provides.includes(GROK_FROM_CLAUDE);
  const trailingNote = [
    shared.length > 0 ? `Shared with ${shared.join(" and ")}` : null,
    grokFromClaude ? GROK_FROM_CLAUDE : null,
  ]
    .filter(Boolean)
    .join(", ");
  const state = ext.canToggle ? (
    <Toggle
      checked={ext.enabled}
      onChange={() => onAction("toggle")}
      aria-label={`${ext.name}, ${TOOL_LABEL[ext.tool]}`}
    />
  ) : !ext.enabled ? (
    "Off"
  ) : ext.readOnly ? (
    "Read-only"
  ) : (
    "On"
  );
  return (
    <ExpandRow
      open={open}
      onToggle={onOpen}
      itemId={ext.id}
      trailing={
        <span className="flex items-center gap-2">
          {update && onUpdate && (
            <Button size="sm" busy={updating} onClick={() => onUpdate(update)}>
              Update to {update.to}
            </Button>
          )}
          <span className="flex min-w-12 justify-end text-[11px] text-text-muted">{state}</span>
        </span>
      }
      details={<ExtensionDetails ext={ext} contents={contents} tools={tools} onAction={onAction} onShared={onShared} />}
    >
      <span className="flex items-start gap-3 @2xl:items-center">
        <span className={`flex ${ext.enabled ? "" : "opacity-50"}`}>
          <ProviderMark provider={toolProvider(ext.tool)} size="sm" />
        </span>
        <span className="flex min-w-0 flex-1 flex-col @2xl:flex-row @2xl:items-baseline @2xl:gap-3">
          <span
            title={ext.name}
            className={`truncate @2xl:w-55 @2xl:shrink-0 ${ext.enabled ? "text-text" : "text-text-muted"}`}
          >
            <Highlight text={ext.name} q={q} />
          </span>
          <span className="min-w-0 flex-1 truncate text-[12px] text-text-muted">
            {ext.parent && (
              <>
                <Highlight text={ext.parent} q={q} />
                {ext.description && ": "}
              </>
            )}
            {ext.description && <Highlight text={ext.description} q={q} />}
          </span>
          {trailingNote && <span className="shrink-0 text-[12px] text-text-muted">{trailingNote}</span>}
        </span>
      </span>
    </ExpandRow>
  );
}
