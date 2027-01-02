// The form inside an open Roster row (T-160), for a member, a new member or the build job lead.
// Nothing changes until Save; `onDirty` tells RosterView about unsaved changes, so it can ask before
// they are lost. The model choices follow the providers' own lists as they arrive (T-131, T-147).
import { useEffect, useState, type FormEvent } from "react";
import { isBilled, providerName } from "../lib/providers";
import {
  EFFORT_LABELS,
  HARNESS_HINTS,
  HARNESS_LABELS,
  PROVIDER_META,
  ROLE_KIND_LABELS,
  isOrchestratorAgent,
  slugifyId,
  type AgentSpec,
  type Effort,
  type HarnessKind,
  type MemberStatus,
  type ProviderKind,
  type ProviderStatus,
  type RoleKind,
} from "./api";
import type { SavedLoad } from "../strata/api";
import { fitTo, freshLoad, sameLoad } from "../strata/loadSettings";
import { StrataLoadSettings, useStrataLoads } from "./StrataLoads";
import { freeId, kindOf } from "./team";
import { Button, Callout, Field, FormField, inputClass } from "../ui";

export type LiveModels = Partial<Record<ProviderKind, string[]>>;
/** What Save hands over: only the parts that changed. */
export interface MemberSave {
  agent?: AgentSpec;
  /** The model's load settings, with the ones Undo puts back. */
  load?: { now: SavedLoad; before: SavedLoad };
}
export type ProviderStatuses = Partial<Record<ProviderKind, ProviderStatus>>;

const CUSTOM_MODEL = "__custom__";
const JOB_HINT: Record<RoleKind, string> = { writer: "edits files", reviewer: "reads only", qa: "reads only" };
const PROVIDER_GROUPS: { label: string; kinds: ProviderKind[] }[] = [
  { label: "Plans", kinds: ["claudeCode", "antigravity", "codex", "grok"] },
  { label: "On this PC", kinds: ["ollama", "strata"] },
  { label: "Central API", kinds: ["freeLlmApi"] },
  { label: "Billed per use", kinds: ["anthropicApi", "openAi", "grokApi"] },
];
/** The core can't run a build job's lead on these. */
const NOT_FOR_LEAD: ProviderKind[] = ["openAi", "codex", "grok", "grokApi"];
/** These models take no effort setting. */
const takesNoEffort = (model: string) => model.startsWith("gemini-pro-orchestrator");

/** The provider's models: its own list, else what it reported plus the built-in names. */
function modelsOf(provider: ProviderKind, statuses: ProviderStatuses, live: LiveModels, isLead: boolean): string[] {
  const known = live[provider] ?? [];
  const reported = statuses[provider]?.models ?? [];
  const all = known.length > 0 ? known : [...new Set([...reported, ...PROVIDER_META[provider].fallbackModels])];
  if (!isLead || provider !== "antigravity") return all;
  return [...all.filter(takesNoEffort), ...all.filter((m) => !takesNoEffort(m))];
}

interface Draft {
  role: string;
  roleKind: RoleKind;
  provider: ProviderKind;
  model: string;
  custom: boolean;
  effort: Effort | "";
  harness: HarnessKind;
  count: string;
}

function draftOf(agent: AgentSpec | null, firstModel: string): Draft {
  const provider = agent?.provider ?? "claudeCode";
  const meta = PROVIDER_META[provider];
  return {
    role: agent?.role ?? "",
    roleKind: agent ? kindOf(agent) : "writer",
    provider,
    model: agent?.model ?? firstModel,
    custom: false,
    effort: agent ? (agent.effort ?? "") : "medium",
    harness: agent && meta.harnesses.includes(agent.harness) ? agent.harness : meta.defaultHarness,
    count: String(agent?.count ?? 1),
  };
}

export function MemberEditor({
  agent,
  status,
  existingIds,
  statuses,
  liveModels,
  onDirty,
  onSave,
  onCancel,
  onDuplicate,
  onRemove,
}: {
  /** null for a new member. */
  agent: AgentSpec | null;
  status: MemberStatus | null;
  existingIds: string[];
  statuses: ProviderStatuses;
  liveModels: LiveModels;
  onDirty: (dirty: boolean) => void;
  onSave: (save: MemberSave) => void;
  /** Closes a new member's form. */
  onCancel?: () => void;
  onDuplicate?: () => void;
  onRemove?: () => void;
}) {
  const isLead = !!agent && isOrchestratorAgent(agent);
  const start = () => draftOf(agent, modelsOf("claudeCode", statuses, liveModels, false)[0] ?? "");
  const [draft, setDraft] = useState(start);
  const [error, setError] = useState<string | null>(null);
  // Edited load settings; null while they are as saved. They are about one model, so picking another drops them.
  const [load, setLoad] = useState<SavedLoad | null>(null);
  const set = (change: Partial<Draft>) => {
    setDraft((d) => ({ ...d, ...change }));
    if ("model" in change) setLoad(null);
    setError(null);
  };

  const { provider, roleKind } = draft;
  const model = draft.model.trim();
  const meta = PROVIDER_META[provider];
  const listed = modelsOf(provider, statuses, liveModels, isLead);
  // A saved model its provider doesn't list stays the choice, so opening a row never changes it.
  const choices = draft.custom || !draft.model || listed.includes(draft.model) ? listed : [draft.model, ...listed];
  const noEffort = takesNoEffort(model);
  const saved = agent && draftOf(agent, "");
  const changed =
    !saved ||
    (Object.keys(saved) as (keyof Draft)[]).some((k) => k !== "custom" && String(saved[k]) !== String(draft[k]));
  const loads = useStrataLoads(provider === "strata" && !isLead);
  const loadModel = provider === "strata" && !isLead ? loads?.models.find((m) => m.id === model) : undefined;
  const savedLoad = loadModel && fitTo(loadModel, loads?.saved[model] ?? freshLoad(model));
  const loadChanged = !!load && !!savedLoad && !sameLoad(load, savedLoad);
  const dirty = changed || loadChanged;
  // Strata reads as unavailable while it serves nothing, but Central loads an installed model when a
  // chat needs the member (T-147). Build jobs don't, so the lead keeps the warning.
  const loadable = provider === "strata" && !isLead && !!liveModels.strata?.includes(model);
  const here = statuses[provider];
  const missing = !loadable && !!here && !here.available;
  const sameSubject = !!agent && agent.provider === provider && agent.model === model;
  const problem = sameSubject && status && status.state !== "ready" ? status : null;

  useEffect(() => {
    onDirty(dirty);
    return () => onDirty(false);
  }, [dirty, onDirty]);

  function pickProvider(next: ProviderKind) {
    set({
      provider: next,
      harness: PROVIDER_META[next].defaultHarness,
      model: modelsOf(next, statuses, liveModels, isLead)[0] ?? "",
      custom: false,
    });
  }

  function submit(ev: FormEvent) {
    ev.preventDefault();
    if (!dirty) return;
    const role = draft.role.trim();
    const count = isLead ? 1 : Number(draft.count);
    if (!isLead && !role) return setError("Enter a name for this member.");
    if (!model) return setError("Pick or enter a model.");
    if (isLead && NOT_FOR_LEAD.includes(provider)) return setError(`${providerName(provider)} can't lead a build job.`);
    if (!Number.isInteger(count) || count < 1 || count > 16)
      return setError("Copies must be a whole number between 1 and 16.");
    // A choice made for chats stays, unless the member moves between free and billed.
    const loadSave = loadChanged ? { now: load, before: savedLoad } : undefined;
    if (!changed) return onSave({ load: loadSave });
    const sameBilling = !!agent && isBilled(agent.provider) === isBilled(provider);
    const next: AgentSpec = {
      id: agent?.id ?? freeId(slugifyId(role, "member"), new Set(existingIds)),
      role: isLead ? agent.role : role,
      roleKind: isLead ? null : roleKind,
      provider,
      model,
      effort: noEffort || draft.effort === "" ? null : draft.effort,
      harness: draft.harness,
      count,
      useInChats: sameBilling ? agent.useInChats : null,
    };
    onSave({ agent: next, load: loadSave });
  }

  return (
    <form onSubmit={submit} noValidate className="flex max-w-6xl flex-col gap-3">
      {problem && (
        <Callout tone="warning">
          {problem.reason ?? `${providerName(provider)} can't be used here.`}
          {problem.state === "notFound" && " Pick another model."}
        </Callout>
      )}
      <div className="grid grid-cols-[repeat(auto-fit,minmax(9rem,1fr))] gap-3">
        {!isLead && (
          <>
            <Field
              label="Name"
              value={draft.role}
              onChange={(e) => set({ role: e.target.value })}
              placeholder="Backend builder"
              autoFocus={!agent}
            />
            <FormField label="Job">
              {(control) => (
                <select
                  {...control}
                  value={roleKind}
                  onChange={(e) => set({ roleKind: e.target.value as RoleKind })}
                  className={inputClass()}
                >
                  {(Object.keys(ROLE_KIND_LABELS) as RoleKind[]).map((k) => (
                    <option key={k} value={k}>
                      {ROLE_KIND_LABELS[k]}, {JOB_HINT[k]}
                    </option>
                  ))}
                </select>
              )}
            </FormField>
          </>
        )}
        <FormField label="Provider">
          {(control) => (
            <select
              {...control}
              value={provider}
              onChange={(e) => pickProvider(e.target.value as ProviderKind)}
              className={inputClass()}
            >
              {PROVIDER_GROUPS.map((g) => (
                <optgroup key={g.label} label={g.label}>
                  {g.kinds.map((k) => (
                    <option key={k} value={k} disabled={isLead && NOT_FOR_LEAD.includes(k)}>
                      {providerName(k)}
                      {isLead && NOT_FOR_LEAD.includes(k) ? " (can't lead)" : ""}
                    </option>
                  ))}
                </optgroup>
              ))}
            </select>
          )}
        </FormField>
        {/* Two columns wide: local models have long names, and which one runs must be plain. */}
        <div className="col-span-2">
          <FormField label="Model">
            {(control) => (
              <select
                {...control}
                value={draft.custom ? CUSTOM_MODEL : draft.model}
                onChange={(e) =>
                  e.target.value === CUSTOM_MODEL
                    ? set({ custom: true, model: "" })
                    : set({ custom: false, model: e.target.value })
                }
                className={inputClass({ mono: true })}
              >
                {choices.map((m) => (
                  <option key={m} value={m}>
                    {m}
                  </option>
                ))}
                {/* Central API's router chooses the model itself (T-205). */}
                {draft.provider !== "freeLlmApi" && <option value={CUSTOM_MODEL}>Another model…</option>}
              </select>
            )}
          </FormField>
        </div>
        {draft.custom && (
          <Field
            label="Model name"
            mono
            value={draft.model}
            onChange={(e) => set({ model: e.target.value })}
            placeholder="qwen38-27b-64k"
            autoFocus
          />
        )}
        <FormField label="Effort">
          {(control) => (
            <select
              {...control}
              value={noEffort ? "" : draft.effort}
              onChange={(e) => set({ effort: e.target.value as Effort | "" })}
              disabled={noEffort}
              className={inputClass()}
            >
              <option value="">{noEffort ? "Not used" : "Default"}</option>
              {!noEffort &&
                (Object.keys(EFFORT_LABELS) as Effort[]).map((e) => (
                  <option key={e} value={e}>
                    {EFFORT_LABELS[e]}
                  </option>
                ))}
            </select>
          )}
        </FormField>
        {!isLead && (
          <Field
            label="Copies"
            type="number"
            min={1}
            max={16}
            value={draft.count}
            onChange={(e) => set({ count: e.target.value })}
            className="tabular-nums"
          />
        )}
      </div>

      <div className="flex flex-col gap-1 text-text-muted empty:hidden">
        {isLead && (
          <p>
            Splits a build job across the members and reviews their results. In a chat, the model you're talking to
            leads.
          </p>
        )}
        {roleKind === "reviewer" && !isLead && (
          <p>Reads the changes and says what's wrong. Best on another provider or model than the writer.</p>
        )}
        {roleKind === "qa" && !isLead && <p>Runs the project's own checks. It makes no edits.</p>}
        {isBilled(provider) && !isLead && <p>Billed per use. Chats use it only while its switch is on.</p>}
        {meta.note && <p>{meta.note}</p>}
        {missing && !problem && (
          <p className="text-warning">
            {providerName(provider)} isn't installed or running on this PC. You can save this; it works once{" "}
            {providerName(provider)} is there.
          </p>
        )}
      </div>
      {provider === "strata" && !isLead && !loads && <p className="text-text-muted">Reading the load settings…</p>}
      {loadModel && savedLoad && (
        <StrataLoadSettings
          key={model}
          model={loadModel}
          loaded={!!loads?.loaded.includes(model)}
          value={load ?? savedLoad}
          onChange={setLoad}
        />
      )}

      {meta.harnesses.length > 1 && (
        <details>
          <summary className="w-fit cursor-pointer rounded-xs outline-none hover:text-text focus-visible:shadow-focus">
            Build job options
          </summary>
          <div className="mt-2 flex flex-wrap items-end gap-x-4 gap-y-1.5">
            <div className="w-52">
              <FormField label="Harness">
                {(control) => (
                  <select
                    {...control}
                    value={draft.harness}
                    onChange={(e) => set({ harness: e.target.value as HarnessKind })}
                    className={inputClass()}
                  >
                    {meta.harnesses.map((h) => (
                      <option key={h} value={h}>
                        {HARNESS_LABELS[h]}
                      </option>
                    ))}
                  </select>
                )}
              </FormField>
            </div>
            <p className="min-w-0 flex-1 basis-60 text-text-muted">
              {HARNESS_HINTS[draft.harness]} Only build jobs use this.
            </p>
          </div>
        </details>
      )}

      {error && <Callout tone="danger">{error}</Callout>}

      <div className="flex flex-wrap items-center gap-2">
        <Button type="submit" size="sm" variant={dirty ? "primary" : "secondary"} disabled={!dirty}>
          {agent ? "Save changes" : "Add to team"}
        </Button>
        {!agent ? (
          <Button size="sm" onClick={onCancel}>
            Cancel
          </Button>
        ) : (
          dirty && (
            <Button
              size="sm"
              onClick={() => {
                setDraft(start());
                setLoad(null);
                setError(null);
              }}
            >
              Discard
            </Button>
          )
        )}
        {agent && !isLead && (
          <span className="ml-auto flex gap-2">
            <Button size="sm" variant="ghost" onClick={onDuplicate}>
              Duplicate
            </Button>
            <Button size="sm" variant="danger" icon="trash" onClick={onRemove}>
              Remove
            </Button>
          </span>
        )}
      </div>
    </form>
  );
}
