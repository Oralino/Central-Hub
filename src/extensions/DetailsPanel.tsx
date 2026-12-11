// Right-hand details for the selected extension: path, provided items, hub sharing and
// actions. Used by ExtensionsView; sharing is a hub setting so it saves without a preview.
import { useState } from "react";
import type { Extension, Tool } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import type { RowAction } from "./ExtensionRow";
import { SourceChip, StatusDot } from "./ui";
import { buttonClass } from "../ui";

const SHARE_TOOLS: Tool[] = ["claudeCode", "antigravity", "codex"];
const SHARE_LABEL: Record<string, string> = { claudeCode: "Claude Code", antigravity: "Antigravity", codex: "Codex" };

export default function DetailsPanel({
  ext,
  codexInstalled,
  onAction,
  onShared,
}: {
  ext: Extension | null;
  codexInstalled: boolean;
  onAction: (a: RowAction) => void;
  onShared: (id: string, tools: Tool[]) => void;
}) {
  return (
    <aside
      aria-label="Details"
      className="min-h-0 w-[240px] shrink-0 overflow-y-auto border-l border-line bg-surface-sunk p-3"
    >
      {ext ? (
        <Body key={ext.id} ext={ext} codexInstalled={codexInstalled} onAction={onAction} onShared={onShared} />
      ) : (
        <p className="text-text-muted">Select an extension to see its details.</p>
      )}
    </aside>
  );
}

function Body({
  ext,
  codexInstalled,
  onAction,
  onShared,
}: {
  ext: Extension;
  codexInstalled: boolean;
  onAction: (a: RowAction) => void;
  onShared: (id: string, tools: Tool[]) => void;
}) {
  const [error, setError] = useState<string | null>(null);

  async function toggleShare(tool: Tool, on: boolean) {
    const prev = ext.sharedWith;
    const next = on ? [...prev, tool] : prev.filter((t) => t !== tool);
    setError(null);
    onShared(ext.id, next);
    try {
      await api.setShared(ext.id, next);
    } catch (e) {
      onShared(ext.id, prev);
      setError(errorText(e));
    }
  }

  return (
    <div className="flex flex-col gap-3">
      <div>
        <div className="font-medium break-words">{ext.name}</div>
        <div className="mt-1 flex items-center gap-2">
          <SourceChip tool={ext.tool} />
          <StatusDot enabled={ext.enabled} />
        </div>
      </div>
      {ext.description && <p className="text-text-secondary">{ext.description}</p>}

      <div>
        <div className="text-[11px] text-text-muted">Defined in</div>
        <div className="font-mono text-[11px] break-all">{ext.definedIn}</div>
      </div>

      {ext.provides.length > 0 && (
        <div>
          <div className="text-[11px] text-text-muted">Provides</div>
          <ul className="text-text-secondary">
            {ext.provides.map((p, i) => (
              <li key={i} className="break-words">
                {p}
              </li>
            ))}
          </ul>
        </div>
      )}

      {ext.shareable && (
        <fieldset>
          <legend className="text-[11px] text-text-muted">Available to hub agents on</legend>
          {SHARE_TOOLS.map((t) => {
            const own = t === ext.tool;
            const label = t === "codex" && !codexInstalled ? "Codex (not installed)" : SHARE_LABEL[t];
            return (
              <label key={t} className="flex items-center gap-2 py-0.5">
                <input
                  type="checkbox"
                  checked={own || ext.sharedWith.includes(t)}
                  disabled={own}
                  onChange={(e) => toggleShare(t, e.target.checked)}
                />
                <span className={own ? "text-text-muted" : "text-text"}>{label}</span>
                {own && <span className="text-[11px] text-text-muted">native</span>}
              </label>
            );
          })}
          {error && (
            <p role="alert" className="mt-1 text-danger">
              {error}
            </p>
          )}
        </fieldset>
      )}

      {ext.readOnly ? (
        <div className="rounded-lg bg-surface-card p-2 text-text-secondary">
          {ext.readOnlyReason ?? "This item is read-only."}
        </div>
      ) : null}

      <div className="flex flex-wrap gap-2">
        {ext.canToggle && (
          <button className={buttonClass({ size: "sm" })} onClick={() => onAction("toggle")}>
            {ext.enabled ? "Turn off" : "Turn on"}
          </button>
        )}
        {ext.canEdit && (
          <button className={buttonClass({ size: "sm" })} onClick={() => onAction("edit")}>
            Edit
          </button>
        )}
        {ext.canReveal && (
          <button className={buttonClass({ size: "sm" })} onClick={() => onAction("reveal")}>
            Show in folder
          </button>
        )}
      </div>
    </div>
  );
}
