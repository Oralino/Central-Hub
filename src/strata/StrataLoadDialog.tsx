import { useEffect, useMemo, useState } from "react";
import { api as systemApi } from "../system/client";
import type { MemorySnapshot } from "../system/api";
import { Badge, Button, Callout, Checkbox, Dialog, FormField, Icon, Segmented, inputClass } from "../ui";
import type { SavedLoad, StrataAsk, StrataContext, StrataDrafting, StrataLoadOptions, StrataModel } from "./api";
import { api } from "./client";
import { strataChanged } from "../system/localLoad";

const CONTEXTS: { value: StrataContext; label: string }[] = [
  { value: "32k", label: "32K" },
  { value: "64k", label: "64K" },
  { value: "128k", label: "128K" },
  { value: "256k", label: "256K" },
];
const DRAFTING: { value: StrataDrafting; label: string }[] = [
  { value: "auto", label: "Auto (recommended)" },
  { value: "mtp", label: "MTP" },
  { value: "dflash2", label: "DFlash2" },
  { value: "dfly", label: "DFly" },
  { value: "off", label: "Off" },
];
const LOOP_HELP = "Loops over each word twice: slower, better answers with less thinking.";
const gb = (mb: number) => (mb / 1024).toFixed(1);

/**
 * The "Load a Strata model" form (T-038, mockup approved 2026-12-11), opened from a Start
 * button in the new-chat picker (NewChatControls). Load model hands the choices to the hub
 * (`strataLoad`), which writes Strata's run config and starts it; progress shows on the
 * picker row, so the dialog closes as soon as the start is accepted.
 *
 * Two more uses (T-141): with `ask`, a subagent is waiting for the model ("Don't load" turns
 * it down); with `saveOnly`, Settings edits the saved load settings and nothing loads.
 */
export function StrataLoadDialog({
  models,
  initialId,
  saved,
  ask,
  saveOnly,
  onClose,
}: {
  models: StrataModel[];
  /** The model whose Start was pressed */
  initialId: string;
  /** Saved load settings by model id; they prefill the form */
  saved: Record<string, SavedLoad>;
  /** The subagent waiting for this model */
  ask?: StrataAsk;
  saveOnly?: boolean;
  /** Called with the id of the model whose load started, or with nothing when closed without loading */
  onClose: (startedId?: string) => void;
}) {
  const [id, setId] = useState(initialId);
  const start = saved[initialId]?.options;
  const [context, setContext] = useState<StrataContext>(start?.context ?? "64k");
  const [drafting, setDrafting] = useState<StrataDrafting>(start?.drafting ?? "auto");
  const [leaveRoom, setLeaveRoom] = useState(start?.leaveRoom ?? true);
  const [loop, setLoop] = useState(start?.loop ?? false);
  const [vision, setVision] = useState(start?.vision ?? false);
  const [remember, setRemember] = useState(saved[initialId]?.auto ?? false);
  // A waiting subagent and a saved setting are for one model, so it can't be changed there.
  const fixed = !!ask || !!saveOnly;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [memory, setMemory] = useState<MemorySnapshot | null>(null);

  useEffect(() => {
    let alive = true;
    systemApi
      .systemMemory()
      .then((m) => alive && setMemory(m))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, []);

  const model = models.find((m) => m.id === id) ?? models[0];
  const families = useMemo(() => {
    const seen = new Map<string, StrataModel>();
    for (const m of models) if (!seen.has(m.family)) seen.set(m.family, m);
    return [...seen.values()];
  }, [models]);
  const versions = models.filter((m) => m.family === model?.family);
  const pick = (next: StrataModel | undefined) => {
    if (!next) return;
    setId(next.id);
    const own = saved[next.id];
    setRemember(own?.auto ?? false);
    if (own) {
      setContext(own.options.context);
      setDrafting(own.options.drafting);
      setLeaveRoom(own.options.leaveRoom);
    }
    setLoop(next.loop && (own?.options.loop ?? loop));
    setVision(next.images && (own?.options.vision ?? vision));
  };

  const memoryLine = memory
    ? [
        memory.gpus.length > 0
          ? `Graphics memory free now: ${gb(memory.gpus.reduce((s, g) => s + g.freeMb, 0))} GB`
          : (memory.gpuNote ?? "Graphics memory unknown"),
        `RAM free now: ${gb(memory.ramFreeMb)} GB`,
      ].join(" · ")
    : "Reading free memory…";

  async function load() {
    if (!model || busy) return;
    setBusy(true);
    setError(null);
    const options: StrataLoadOptions = {
      id: model.id,
      context,
      drafting,
      loop: model.loop && loop,
      vision: model.images && vision,
      leaveRoom,
    };
    try {
      if (saveOnly) {
        // Editing keeps "Ask me every time"; a first save is the "Load without asking" choice.
        await api.strataSaveLoad({ auto: saved[model.id]?.auto ?? true, options });
        onClose(model.id);
        return;
      }
      // Saved first: the load may take minutes, and the choice stands even if it fails.
      if (remember || saved[model.id]) await api.strataSaveLoad({ auto: remember, options });
      await api.strataLoad(options);
      strataChanged();
      onClose(model.id);
    } catch (e) {
      setError(typeof e === "string" ? e : e instanceof Error ? e.message : "Couldn't start the model.");
      setBusy(false);
    }
  }

  if (!model) return null;
  return (
    <Dialog
      open
      onClose={() => onClose()}
      title={saveOnly ? "Load settings for agents" : "Load a Strata model"}
      size="md"
      closeDisabled={busy}
      onSubmit={() => void load()}
      footer={
        <>
          <p className="mr-auto min-w-0 text-[11px] text-text-muted">
            {saveOnly
              ? "Used when an agent picks this model. Nothing loads now."
              : "Saved to the hub's own Strata profile. Strata's app-1 isn't changed."}
          </p>
          <Button size="sm" onClick={() => onClose()} disabled={busy}>
            {ask ? "Don't load" : "Cancel"}
          </Button>
          <Button size="sm" variant="primary" type="submit" busy={busy}>
            {saveOnly ? "Save" : "Load model"}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        {ask && (
          <Callout tone="info">
            The agent&apos;s task &quot;{ask.title}&quot; wants this model as a {ask.role} subagent. It waits until you
            load it or choose Don&apos;t load.
          </Callout>
        )}
        {ask?.reason && <Callout tone="danger">{ask.reason}</Callout>}
        {error && <Callout tone="danger">{error}</Callout>}
        <FormField label="Model">
          {(c) => (
            <select
              {...c}
              className={inputClass()}
              value={model.family}
              disabled={fixed}
              onChange={(e) => pick(models.find((m) => m.family === e.target.value))}
            >
              {families.map((m) => (
                <option key={m.family} value={m.family}>
                  {m.familyTitle}
                </option>
              ))}
            </select>
          )}
        </FormField>
        <FormField
          label="Version"
          hint={
            <span aria-live="polite" className="tabular-nums">
              {memoryLine}
            </span>
          }
        >
          {(c) => (
            <div className="flex items-center gap-3">
              <select
                {...c}
                className={`${inputClass()} min-w-0 flex-1`}
                value={model.id}
                disabled={fixed}
                onChange={(e) => pick(models.find((m) => m.id === e.target.value))}
              >
                {versions.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.model}
                  </option>
                ))}
              </select>
              <Badge tone="success" icon="check">
                Downloaded
              </Badge>
              <span className="shrink-0 text-[12px] text-text-secondary tabular-nums">
                Needs {Math.round(model.fitGb)} GB of memory
              </span>
            </div>
          )}
        </FormField>
        <div className="grid grid-cols-2 gap-3">
          <FormField label="Conversation context">
            {(c) => (
              <select
                {...c}
                className={inputClass()}
                value={context}
                onChange={(e) => setContext(e.target.value as StrataContext)}
              >
                {CONTEXTS.map((o) => (
                  <option key={o.value} value={o.value}>
                    {o.label}
                  </option>
                ))}
              </select>
            )}
          </FormField>
          <FormField label="Drafting">
            {(c) => (
              <select
                {...c}
                className={inputClass()}
                value={drafting}
                onChange={(e) => setDrafting(e.target.value as StrataDrafting)}
              >
                {DRAFTING.map((o) => (
                  <option key={o.value} value={o.value}>
                    {o.label}
                  </option>
                ))}
              </select>
            )}
          </FormField>
        </div>
        <FormField label="Computer use">
          {() => (
            <Segmented
              aria-label="Computer use"
              value={leaveRoom ? "room" : "full"}
              onChange={(v) => setLeaveRoom(v === "room")}
              options={[
                { value: "room", label: "Leave room for my work" },
                { value: "full", label: "Full performance" },
              ]}
            />
          )}
        </FormField>
        {model.loop && (
          <FormField
            label="Loop (2 steps)"
            hint={
              <span className="inline-flex items-center gap-1" title={LOOP_HELP}>
                <Icon name="info" size={12} />
                {LOOP_HELP}
              </span>
            }
          >
            {(c) => (
              <select
                {...c}
                className={inputClass()}
                value={loop ? "on" : "off"}
                onChange={(e) => setLoop(e.target.value === "on")}
              >
                <option value="off">Off</option>
                <option value="on">On</option>
              </select>
            )}
          </FormField>
        )}
        {model.images && <Checkbox checked={vision} onChange={setVision} label="Read pictures" />}
        {!saveOnly && (
          <Checkbox
            checked={remember}
            onChange={setRemember}
            label="Remember these settings and let agents load this model without asking"
          />
        )}
      </div>
    </Dialog>
  );
}
