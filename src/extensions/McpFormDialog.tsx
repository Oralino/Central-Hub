// Add / edit dialog for MCP servers and plugin installs (T-005). Opened by ExtensionsView;
// builds a McpSpec or install target and asks the core for a Plan, which the preview dialog
// then shows. Secret values live only in this component's state and vanish when it closes.
import { useEffect, useState } from "react";
import type { ArgInput, Change, Extension, McpForm, Plan, SecretInput, Tool, ToolStatus, Transport } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import Modal from "./Modal";
import { TOOL_LABEL } from "./ui";
import { Icon, buttonClass, inputClass, textareaClass } from "../ui";

export type FormMode = { kind: "add" } | { kind: "edit"; ext: Extension };

interface SecretRow {
  key: string;
  value: string;
  /** Row came from the stored config; an empty value then means "keep" */
  existing: boolean;
}

const MASK = "•••••";
const NAME_RE = /^[A-Za-z0-9_-]+$/;
// A hidden argument shows as "••••• #N", N being its position in the stored list, so lines
// can be moved, added or deleted without a kept value landing in the wrong place.
const KEPT_RE = /^•••••\s*#(\d+)$/;
const ADD_TOOLS: Tool[] = ["claudeCode", "antigravity"];

export default function McpFormDialog({
  mode,
  tools,
  onClose,
  onPlan,
}: {
  mode: FormMode;
  tools: ToolStatus[];
  onClose: () => void;
  onPlan: (p: Plan) => void;
}) {
  const editing = mode.kind === "edit";
  const [tab, setTab] = useState<"mcp" | "plugin">("mcp");
  const [tool, setTool] = useState<Tool>("claudeCode");
  const [toolNote, setToolNote] = useState<string | null>(null);
  const [orig, setOrig] = useState<McpForm | null>(null);
  const [loading, setLoading] = useState(editing);
  const [name, setName] = useState("");
  const [transport, setTransport] = useState<Transport>("stdio");
  const [command, setCommand] = useState("");
  const [argsText, setArgsText] = useState("");
  const [url, setUrl] = useState("");
  const [urlDirty, setUrlDirty] = useState(false);
  const [env, setEnv] = useState<SecretRow[]>([]);
  const [headers, setHeaders] = useState<SecretRow[]>([]);
  const [target, setTarget] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const installed = (t: Tool) => tools.find((x) => x.tool === t)?.installed ?? true;

  useEffect(() => {
    if (mode.kind !== "edit") return;
    let live = true;
    api
      .getMcpForm(mode.ext.id)
      .then((f) => {
        if (!live) return;
        setOrig(f);
        setName(f.name);
        setTransport(f.transport);
        setCommand(f.command ?? "");
        setArgsText(f.args.map((a, i) => (a.masked ? `${MASK} #${i + 1}` : a.value)).join("\n"));
        setUrl(f.url ?? "");
        const toRow = (s: { key: string; hasValue: boolean }): SecretRow => ({ key: s.key, value: "", existing: s.hasValue });
        setEnv(f.env.map(toRow));
        setHeaders(f.headers.map(toRow));
        setLoading(false);
      })
      .catch((e) => {
        if (!live) return;
        setError(errorText(e));
        setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [mode]);

  // Drops secret values before the dialog goes away.
  function close() {
    setEnv([]);
    setHeaders([]);
    setArgsText("");
    onClose();
  }

  function secretInputs(rows: SecretRow[], label: string): SecretInput[] | string {
    const used = new Set<string>();
    const out: SecretInput[] = [];
    for (const r of rows) {
      const key = r.key.trim();
      if (!key && !r.value) continue;
      if (!key) return `${label} names cannot be empty.`;
      if (used.has(key)) return `${label} name "${key}" appears twice.`;
      used.add(key);
      out.push({ key, value: r.existing && r.value === "" ? null : r.value });
    }
    return out;
  }

  // Validates, builds the spec (keep/set rules for masked values) and requests the plan.
  async function submit() {
    setError(null);
    let change: Change;
    if (tab === "plugin" && !editing) {
      if (!target.trim()) return setError("Enter the plugin to install.");
      change = { op: "installPlugin", tool, target: target.trim() };
    } else {
      const n = name.trim();
      if (!n) return setError("Enter a name.");
      if (!(editing && n === orig?.name) && !NAME_RE.test(n)) return setError("Use letters, digits, - and _ in the name.");
      if (transport === "stdio" && !command.trim()) return setError("Enter the command to run.");
      const urlKeep = editing && !!orig?.urlMasked && !urlDirty;
      if (transport === "http" && !urlKeep && !url.trim()) return setError("Enter the server URL.");
      const envOut = secretInputs(env, "Variable");
      if (typeof envOut === "string") return setError(envOut);
      const headersOut = transport === "http" ? secretInputs(headers, "Header") : [];
      if (typeof headersOut === "string") return setError(headersOut);
      const args: ArgInput[] = [];
      if (transport === "stdio") {
        for (const raw of argsText.split("\n")) {
          const line = raw.trim();
          if (line === "") continue;
          const kept = KEPT_RE.exec(line);
          const idx = kept ? Number(kept[1]) - 1 : -1;
          if (kept && orig?.args[idx]?.masked) args.push({ keep: idx });
          else if (line.includes(MASK)) return setError("Replace ••••• with the real value, or keep the line as it was (••••• #N).");
          else args.push({ set: raw });
        }
      }
      const spec = {
        name: n,
        transport,
        command: transport === "stdio" ? command.trim() : null,
        args,
        url: transport === "http" ? (urlKeep ? null : url.trim()) : null,
        urlKeep: transport === "http" && urlKeep,
        env: envOut,
        headers: headersOut,
      };
      change = mode.kind === "edit" ? { op: "editMcp", id: mode.ext.id, spec } : { op: "addMcp", tool, spec };
    }
    setBusy(true);
    try {
      const plan = await api.planChange(change);
      close();
      onPlan(plan);
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  const title = editing ? `Edit ${mode.ext.name}` : "Add MCP server";
  const label = "block text-[11px] text-text-muted mb-0.5";

  return (
    <Modal label={title} onClose={close}>
      <div className="min-h-0 flex-1 space-y-3 overflow-y-auto p-4">
        <h2 className="text-[15px] font-medium">{tab === "plugin" && !editing ? "Add plugin" : title}</h2>

        {!editing && (
          <div role="group" aria-label="What to add" className="inline-flex rounded-lg border border-line-strong p-0.5">
            {(["mcp", "plugin"] as const).map((t) => (
              <button
                key={t}
                aria-pressed={tab === t}
                onClick={() => setTab(t)}
                className={`rounded-md px-3 py-0.5 ${tab === t ? "bg-surface-raised text-text" : "text-text-secondary hover:bg-surface-raised"}`}
              >
                {t === "mcp" ? "MCP server" : "Plugin"}
              </button>
            ))}
          </div>
        )}

        {!editing && (
          <div>
            <span className={label}>Add to</span>
            <div className="flex flex-wrap gap-1">
              {ADD_TOOLS.map((t) => (
                <button
                  key={t}
                  aria-pressed={tool === t}
                  disabled={!installed(t)}
                  onClick={() => {
                    setTool(t);
                    setToolNote(null);
                  }}
                  className={`rounded-md border border-line-strong px-2 py-0.5 disabled:opacity-50 ${tool === t ? "bg-surface-raised text-text" : "text-text-secondary hover:bg-surface-raised"}`}
                >
                  {TOOL_LABEL[t]}
                </button>
              ))}
              {!installed("codex") && (
                <button
                  aria-disabled="true"
                  onClick={() => setToolNote("Codex is not installed on this PC, so there is nothing to add to.")}
                  className="rounded-md border border-line px-2 py-0.5 text-text-muted"
                >
                  Codex · not installed
                </button>
              )}
            </div>
            {toolNote && <p className="mt-1 text-[12px] text-text-muted">{toolNote}</p>}
          </div>
        )}

        {loading ? (
          <p className="text-text-muted">Loading</p>
        ) : tab === "plugin" && !editing ? (
          <div>
            <label className={label} htmlFor="plugin-target">
              Plugin
            </label>
            <input
              id="plugin-target"
              className={inputClass({ mono: true })}
              value={target}
              onChange={(e) => setTarget(e.target.value)}
              placeholder={tool === "claudeCode" ? "name@marketplace" : "C:\\path\\to\\plugin-folder"}
            />
          </div>
        ) : (
          <>
            <div>
              <label className={label} htmlFor="mcp-name">
                Name
              </label>
              <input id="mcp-name" className={inputClass()} value={name} onChange={(e) => setName(e.target.value)} />
            </div>
            <div>
              <label className={label} htmlFor="mcp-type">
                Type
              </label>
              <select
                id="mcp-type"
                className={inputClass()}
                value={transport}
                onChange={(e) => setTransport(e.target.value as Transport)}
              >
                <option value="stdio">Command</option>
                <option value="http">URL</option>
              </select>
            </div>
            {transport === "stdio" ? (
              <>
                <div>
                  <label className={label} htmlFor="mcp-cmd">
                    Command
                  </label>
                  <input id="mcp-cmd" className={inputClass({ mono: true })} value={command} onChange={(e) => setCommand(e.target.value)} />
                </div>
                <div>
                  <label className={label} htmlFor="mcp-args">
                    Arguments, one per line
                  </label>
                  <textarea
                    id="mcp-args"
                    rows={3}
                    className={`${textareaClass} resize-y font-mono text-[12px]`}
                    value={argsText}
                    onChange={(e) => setArgsText(e.target.value)}
                  />
                </div>
              </>
            ) : (
              <div>
                <label className={label} htmlFor="mcp-url">
                  URL
                </label>
                <input
                  id="mcp-url"
                  className={inputClass({ mono: true })}
                  value={url}
                  onChange={(e) => {
                    setUrl(e.target.value);
                    setUrlDirty(true);
                  }}
                />
              </div>
            )}
            <SecretRows title="Environment" addLabel="Add variable" rows={env} onChange={setEnv} />
            {transport === "http" && <SecretRows title="Headers" addLabel="Add header" rows={headers} onChange={setHeaders} />}
            <p className="text-[11px] text-text-muted">
              Values stay in the tool's own config file. The hub never shows them again.
            </p>
          </>
        )}

        {error && (
          <p role="alert" className="text-danger">
            {error}
          </p>
        )}
      </div>
      <div className="flex justify-end gap-2 border-t border-line px-4 py-3">
        <button className={buttonClass({ size: "sm" })} onClick={close}>
          Cancel
        </button>
        <button className={buttonClass({ variant: "primary", size: "sm" })} onClick={submit} disabled={busy || loading || (editing && !orig)}>
          {tab === "plugin" && !editing ? "Preview install" : "Preview change"}
        </button>
      </div>
    </Modal>
  );
}

// Key/value rows for env variables or headers. Existing keys are fixed (rename is not
// supported with keep) and show a "kept" placeholder; a typed value replaces the stored one.
function SecretRows({
  title,
  addLabel,
  rows,
  onChange,
}: {
  title: string;
  addLabel: string;
  rows: SecretRow[];
  onChange: (r: SecretRow[]) => void;
}) {
  const set = (i: number, patch: Partial<SecretRow>) => onChange(rows.map((r, j) => (j === i ? { ...r, ...patch } : r)));
  return (
    <div>
      <span className="mb-0.5 block text-[11px] text-text-muted">{title}</span>
      <div className="space-y-1">
        {rows.map((r, i) => (
          <div key={i} className="flex items-center gap-1">
            <input
              aria-label={`${title} name`}
              className={`${inputClass()} w-2/5 font-mono`}
              value={r.key}
              readOnly={r.existing}
              onChange={(e) => set(i, { key: e.target.value })}
            />
            <input
              aria-label={`${title} value`}
              className={inputClass()}
              value={r.value}
              placeholder={r.existing ? `${MASK} kept` : "Value"}
              onChange={(e) => set(i, { value: e.target.value })}
            />
            <button
              aria-label={`Remove ${r.key || "row"}`}
              className="rounded-md p-1 text-text-secondary hover:bg-surface-raised"
              onClick={() => onChange(rows.filter((_, j) => j !== i))}
            >
              <Icon name="trash" size={16} />
            </button>
          </div>
        ))}
      </div>
      <button
        className="mt-1 flex items-center gap-1 rounded-md px-1 py-0.5 text-text-secondary hover:bg-surface-raised"
        onClick={() => onChange([...rows, { key: "", value: "", existing: false }])}
      >
        <Icon name="plus" size={16} />
        {addLabel}
      </button>
    </div>
  );
}
