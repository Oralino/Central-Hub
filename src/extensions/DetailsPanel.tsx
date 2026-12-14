// Details drawer for the selected extension (T-103): kind, source, on/off, where it is defined,
// what it provides, hub sharing and actions. Slides over the right of the list; opened by
// ExtensionsView when a card or row is chosen. Sharing is a hub setting, so it saves without a preview.
import { useEffect, useRef, useState } from "react";
import type { Extension, Tool } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import type { RowAction } from "./ExtensionRow";
import { KIND_LABEL, KindIcon, SourceChip } from "./ui";
import { Button, Callout, Icon, Toggle } from "../ui";

const SHARE_TOOLS: Tool[] = ["claudeCode", "antigravity", "codex"];
const SHARE_LABEL: Record<string, string> = { claudeCode: "Claude Code", antigravity: "Antigravity", codex: "Codex" };

export default function DetailsPanel({
  ext,
  codexInstalled,
  onAction,
  onShared,
  onClose,
}: {
  ext: Extension;
  codexInstalled: boolean;
  onAction: (a: RowAction) => void;
  onShared: (id: string, tools: Tool[]) => void;
  onClose: () => void;
}) {
  const [error, setError] = useState<string | null>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  // Move focus into the drawer when it opens, so keyboard users do not tab through the list.
  useEffect(() => closeRef.current?.focus(), []);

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
    <aside
      aria-label={`Details for ${ext.name}`}
      className="drawer-in absolute inset-y-0 right-0 z-10 flex w-[400px] max-w-full flex-col border-l border-line bg-surface-card shadow-overlay"
    >
      <div className="flex items-start gap-3 p-4 pb-3">
        <span className="flex size-10 shrink-0 items-center justify-center rounded-lg border border-line bg-surface-sunk">
          <KindIcon kind={ext.kind} />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="text-[16px] leading-snug font-semibold [overflow-wrap:anywhere] text-text">{ext.name}</h2>
          <div className="mt-1 flex flex-wrap items-center gap-1.5 text-[12px] text-text-muted">
            <span>{KIND_LABEL[ext.kind]}</span>
            <SourceChip tool={ext.tool} />
            {ext.parent && <span>in {ext.parent}</span>}
          </div>
        </div>
        <Button
          ref={closeRef}
          variant="ghost"
          size="sm"
          iconOnly
          icon="x"
          aria-label="Close details"
          onClick={onClose}
        />
      </div>

      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-4 pb-4">
        {ext.description && <p className="text-text-secondary">{ext.description}</p>}

        {ext.canToggle && (
          <div className="flex items-center gap-2.5 rounded-lg border border-line px-3 py-2.5">
            <span
              className={`size-2 rounded-full ${ext.enabled ? "bg-success" : "bg-text-muted"}`}
              aria-hidden="true"
            />
            <span className="font-medium text-text">{ext.enabled ? "On" : "Off"}</span>
            <span className="flex-1 text-text-muted">{ext.enabled ? "Agents can use it" : "Agents cannot use it"}</span>
            <Toggle checked={ext.enabled} onChange={() => onAction("toggle")} aria-label={ext.name} />
          </div>
        )}

        <section>
          <h3 className="mb-1.5 text-[11px] font-medium tracking-wide text-text-muted uppercase">Defined in</h3>
          <div className="rounded-md border border-line bg-surface-sunk px-2 py-1.5 font-mono text-[12px] break-all text-text-secondary">
            {ext.definedIn}
          </div>
        </section>

        {ext.provides.length > 0 && (
          <section>
            <h3 className="mb-1.5 text-[11px] font-medium tracking-wide text-text-muted uppercase">Provides</h3>
            <ul className="flex flex-col gap-1 text-text-secondary">
              {ext.provides.map((p, i) => (
                <li key={i} className="flex items-center gap-2 break-words">
                  <span className="size-1 shrink-0 rounded-full bg-text-muted" aria-hidden="true" />
                  {p}
                </li>
              ))}
            </ul>
          </section>
        )}

        {ext.shareable && (
          <section>
            <h3 className="mb-1.5 text-[11px] font-medium tracking-wide text-text-muted uppercase">
              Available to hub agents on
            </h3>
            {SHARE_TOOLS.map((t) => {
              const own = t === ext.tool;
              const missing = t === "codex" && !codexInstalled;
              return (
                <div key={t} className="flex items-center gap-2.5 border-b border-line py-2 last:border-b-0">
                  <span className={own || missing ? "text-text-muted" : "text-text"}>{SHARE_LABEL[t]}</span>
                  {own && <span className="text-[11px] text-text-muted">native</span>}
                  {missing && <span className="text-[11px] text-text-muted">not installed</span>}
                  <span className="flex-1" />
                  <Toggle
                    checked={own || ext.sharedWith.includes(t)}
                    disabled={own || missing}
                    onChange={(v) => toggleShare(t, v)}
                    aria-label={`Share ${ext.name} with hub agents on ${SHARE_LABEL[t]}`}
                  />
                </div>
              );
            })}
            <p className="mt-1.5 text-[12px] text-text-muted">
              A hub setting. It never writes to the other tool's config.
            </p>
            {error && (
              <Callout tone="danger" className="mt-2">
                {error}
              </Callout>
            )}
          </section>
        )}

        {ext.readOnly && (
          <div className="flex items-start gap-2 rounded-lg border border-line bg-surface-sunk p-2.5 text-text-secondary">
            <Icon name="info" size={14} className="mt-0.5 shrink-0" />
            <span>{ext.readOnlyReason ?? "This item is read-only."}</span>
          </div>
        )}
      </div>

      {(ext.canEdit || ext.canReveal || ext.canRemove) && (
        <div className="flex items-center gap-2 border-t border-line p-3">
          {ext.canEdit && (
            <Button size="sm" onClick={() => onAction("edit")}>
              Edit
            </Button>
          )}
          {ext.canReveal && (
            <Button size="sm" icon="folder" onClick={() => onAction("reveal")}>
              Show in folder
            </Button>
          )}
          <span className="flex-1" />
          {ext.canRemove && (
            <Button size="sm" variant="danger" icon="trash" onClick={() => onAction("remove")}>
              {ext.kind === "plugin" ? "Uninstall" : "Remove"}
            </Button>
          )}
        </div>
      )}
    </aside>
  );
}
