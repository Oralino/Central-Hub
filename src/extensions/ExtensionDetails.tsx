// What an open row shows (T-159): source, where it is defined, what it brings, sharing with agents on
// other tools, and its actions. Rendered by ExtensionRow. Sharing is Central's own setting, so it
// saves without a preview; every other write goes through onAction to the preview dialog.
import { useState, type ReactNode } from "react";
import { getPhoneTransport } from "../phone/transport";
import type { Extension, Tool, ToolStatus } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import type { RowAction } from "./ExtensionRow";
import { byName, GROK_FROM_CLAUDE, KINDS, TOOL_LABEL } from "./list";
import { toolProvider } from "./ui";
import { Button, Callout, ProviderMark, Toggle } from "../ui";

const SHARE_TOOLS: Tool[] = ["claudeCode", "antigravity", "codex", "grok"];
/** A plugin can bring dozens of skills: the first few are listed, the rest behind a button. */
const CONTENTS_SHOWN = 8;

export default function ExtensionDetails({
  ext,
  contents,
  tools,
  onAction,
  onShared,
}: {
  ext: Extension;
  contents: Extension[];
  tools: readonly ToolStatus[];
  onAction: (a: RowAction) => void;
  onShared: (id: string, tools: Tool[]) => void;
}) {
  return (
    <>
      <dl className="flex max-w-4xl flex-col gap-2">
        {ext.description && <Fact name="About">{ext.description}</Fact>}
        <Fact name="From">
          {TOOL_LABEL[ext.tool]}
          {ext.parent && `, in the ${ext.parent} plugin`}
        </Fact>
        <Fact name="Defined in">
          <span className="font-mono text-[11px] break-all">{ext.definedIn}</span>
        </Fact>
        {ext.provides.length > 0 && (
          <Fact name="Provides">
            {ext.provides.map((p, i) => (
              <span key={i} className="block">
                {p}
              </span>
            ))}
          </Fact>
        )}
        {contents.length > 0 && (
          <Fact name="Inside">
            <Contents items={contents} />
          </Fact>
        )}
        {ext.shareable && (
          <Fact name="Agents can use it">
            <Sharing ext={ext} tools={tools} onShared={onShared} />
          </Fact>
        )}
        {ext.readOnly && <Fact name="Read-only">{ext.readOnlyReason ?? "This item can't be changed here."}</Fact>}
      </dl>
      {(ext.canEdit || (ext.canReveal && !getPhoneTransport()) || ext.canRemove) && (
        <div className="mt-2 flex flex-wrap items-center gap-2">
          {ext.canEdit && (
            <Button size="sm" onClick={() => onAction("edit")}>
              Edit
            </Button>
          )}
          {/* The folder would open on the PC's screen. */}
          {ext.canReveal && !getPhoneTransport() && (
            <Button size="sm" icon="folder" onClick={() => onAction("reveal")}>
              Show in folder
            </Button>
          )}
          {ext.canRemove && (
            <Button size="sm" variant="danger" icon="trash" onClick={() => onAction("remove")}>
              {ext.kind === "plugin" ? "Uninstall" : "Remove"}
            </Button>
          )}
        </div>
      )}
    </>
  );
}

function Fact({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-x-4 @2xl:flex-row">
      <dt className="shrink-0 text-text-muted @2xl:w-29">{name}</dt>
      <dd className="min-w-0 flex-1 wrap-anywhere">{children}</dd>
    </div>
  );
}

// What a plugin brings, by name. An agent or server says so; skills are the usual case and don't.
function Contents({ items }: { items: Extension[] }) {
  const [all, setAll] = useState(false);
  const sorted = [...items].sort(byName);
  const shown = all || items.length <= CONTENTS_SHOWN + 1 ? sorted : sorted.slice(0, CONTENTS_SHOWN);
  return (
    <>
      <ul className="flex flex-col gap-0.5">
        {shown.map((e) => {
          const kind = e.kind === "skill" ? "" : (KINDS.find((k) => k.id === e.kind)?.label.replace(/s$/, "") ?? "");
          return (
            <li key={e.id} className="flex flex-col gap-x-4 @2xl:flex-row">
              <span className="truncate text-text @2xl:w-50 @2xl:shrink-0">{e.name}</span>
              <span className="min-w-0 flex-1 truncate" title={e.description ?? undefined}>
                {[kind, e.description].filter(Boolean).join(": ")}
              </span>
            </li>
          );
        })}
      </ul>
      {shown.length < items.length && (
        <Button variant="ghost" size="sm" className="mt-1 -ml-2.75" onClick={() => setAll(true)}>
          Show {items.length - shown.length} more
        </Button>
      )}
    </>
  );
}

// Which tools' agents get this server when Central starts them. Shown at once and put back if saving fails.
function Sharing({
  ext,
  tools,
  onShared,
}: {
  ext: Extension;
  tools: readonly ToolStatus[];
  onShared: (id: string, tools: Tool[]) => void;
}) {
  const [error, setError] = useState<string | null>(null);
  const installed = (t: Tool) => tools.find((x) => x.tool === t)?.installed ?? true;
  const grokFromClaude = ext.tool === "claudeCode" && ext.provides.includes(GROK_FROM_CLAUDE);

  async function share(tool: Tool, on: boolean) {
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
    <>
      <div className="flex flex-wrap gap-x-6 gap-y-1.5">
        {SHARE_TOOLS.map((t) => {
          const own = t === ext.tool;
          const fromClaude = t === "grok" && grokFromClaude;
          const missing = !own && !installed(t);
          const note = own ? "its own" : fromClaude ? "from Claude Code" : missing ? "not installed" : null;
          const locked = own || fromClaude || missing;
          return (
            <span key={t} className="flex items-center gap-2">
              <span aria-hidden="true" className="flex">
                <ProviderMark provider={toolProvider(t)} size="sm" />
              </span>
              <span className={locked ? "text-text-muted" : "text-text"}>{TOOL_LABEL[t]}</span>
              {note && <span className="text-[11px] text-text-muted">{note}</span>}
              <Toggle
                checked={own || fromClaude || ext.sharedWith.includes(t)}
                disabled={locked}
                onChange={(v) => void share(t, v)}
                aria-label={`Share ${ext.name} with agents on ${TOOL_LABEL[t]}`}
              />
            </span>
          );
        })}
      </div>
      <p className="mt-1.5 text-text-muted">
        Only for agents Central starts. It never writes to the other tool's config.
      </p>
      {error && (
        <Callout tone="danger" className="mt-2">
          {error}
        </Callout>
      )}
    </>
  );
}
