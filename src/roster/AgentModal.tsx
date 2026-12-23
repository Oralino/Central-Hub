import { useEffect, useMemo, useState } from "react";
import {
  EFFORT_LABELS,
  HARNESS_HINTS,
  HARNESS_LABELS,
  PROVIDER_META,
  ROLE_KIND_LABELS,
  guessRoleKind,
  isOrchestratorAgent,
  slugifyId,
  type AgentSpec,
  type Effort,
  type HarnessKind,
  type ProviderKind,
  type ProviderStatus,
  type RoleKind,
} from "./api";
import { Button, Callout, Dialog, Field, FormField, inputClass } from "../ui";
import { StrataLoadChoice } from "./StrataLoadChoice";

export type LiveModels = Partial<Record<ProviderKind, string[]>>;

interface AgentModalProps {
  open: boolean;
  agent: AgentSpec | null;
  existingIds: string[];
  /** Live, for the notes on what is installed or running. */
  providerStatusMap: Partial<Record<ProviderKind, ProviderStatus>>;
  /** The same as read when the dialog opened, for the model choices: a change resets the form (T-147). */
  statusesAtOpen: Partial<Record<ProviderKind, ProviderStatus>>;
  /** Each provider's own model list as read when the dialog opened (T-131). */
  liveModels: LiveModels;
  onClose: () => void;
  onSave: (agent: AgentSpec) => void;
}

const EFFORT_OPTIONS: Array<{ value: Effort | ""; label: string }> = [
  { value: "", label: "Default" },
  { value: "low", label: EFFORT_LABELS.low },
  { value: "medium", label: EFFORT_LABELS.medium },
  { value: "high", label: EFFORT_LABELS.high },
  { value: "xhigh", label: EFFORT_LABELS.xhigh },
  { value: "max", label: EFFORT_LABELS.max },
];

const CUSTOM_MODEL_VALUE = "__custom__";

function choicesForProvider(
  nextProvider: ProviderKind,
  providerStatusMap: Partial<Record<ProviderKind, ProviderStatus>>,
  liveModels: LiveModels,
  isOrchestrator: boolean,
): string[] {
  const nextMeta = PROVIDER_META[nextProvider];
  const nextStatus = providerStatusMap[nextProvider];
  const live = liveModels[nextProvider] ?? [];
  const merged =
    live.length > 0
      ? live
      : [
          ...(nextStatus?.models ?? []),
          ...nextMeta.fallbackModels.filter((m) => !(nextStatus?.models ?? []).includes(m)),
        ];
  if (isOrchestrator && nextProvider === "antigravity") {
    const orch = merged.filter((m) => m.startsWith("gemini-pro-orchestrator"));
    const rest = merged.filter((m) => !m.startsWith("gemini-pro-orchestrator"));
    return [...orch, ...rest];
  }
  return merged;
}

function uniqueId(base: string, existingIds: string[]): string {
  if (!existingIds.includes(base)) return base;
  for (let i = 2; i < 1000; i += 1) {
    const candidate = `${base}-${i}`;
    if (!existingIds.includes(candidate)) return candidate;
  }
  return `${base}-${Date.now().toString(36)}`;
}

export function AgentModal({
  open,
  agent,
  existingIds,
  providerStatusMap,
  statusesAtOpen,
  liveModels,
  onClose,
  onSave,
}: AgentModalProps) {
  const isOrchestrator = agent ? isOrchestratorAgent(agent) : false;

  const [role, setRole] = useState("");
  const [roleKind, setRoleKind] = useState<RoleKind>("writer");
  const [provider, setProvider] = useState<ProviderKind>("claudeCode");
  const [modelSelect, setModelSelect] = useState("");
  const [customModel, setCustomModel] = useState("");
  const [effort, setEffort] = useState<Effort | "">("medium");
  const [harness, setHarness] = useState<HarnessKind>("native");
  const [count, setCount] = useState("1");
  const [error, setError] = useState<string | null>(null);

  const meta = PROVIDER_META[provider];
  const status = providerStatusMap[provider];
  // Strata reads as unavailable while it serves nothing, but Central loads an installed model when
  // a chat needs the member (T-147). Build jobs don't, so the lead keeps the warning.
  const chosenModel = (modelSelect === CUSTOM_MODEL_VALUE ? customModel : modelSelect).trim();
  const loadable = provider === "strata" && !isOrchestrator && !!liveModels.strata?.includes(chosenModel);
  const isAvailable = loadable || (status ? status.available : provider !== "codex");

  const modelChoices = useMemo(
    () => choicesForProvider(provider, statusesAtOpen, liveModels, isOrchestrator),
    [provider, statusesAtOpen, liveModels, isOrchestrator],
  );

  useEffect(() => {
    if (!open) return;
    const nextProvider: ProviderKind = agent ? agent.provider : "claudeCode";
    const nextMeta = PROVIDER_META[nextProvider];
    const choices = choicesForProvider(nextProvider, statusesAtOpen, liveModels, isOrchestrator);

    setRole(agent ? agent.role : "");
    setRoleKind(agent ? (agent.roleKind ?? guessRoleKind(agent.role)) : "writer");
    setProvider(nextProvider);
    setEffort(agent ? (agent.effort ?? "") : "medium");
    setHarness(agent && nextMeta.harnesses.includes(agent.harness) ? agent.harness : nextMeta.defaultHarness);
    setCount(String(agent ? agent.count : 1));
    setError(null);

    if (agent) {
      if (choices.includes(agent.model)) {
        setModelSelect(agent.model);
        setCustomModel("");
      } else {
        setModelSelect(CUSTOM_MODEL_VALUE);
        setCustomModel(agent.model);
      }
    } else {
      setModelSelect(choices[0] ?? CUSTOM_MODEL_VALUE);
      setCustomModel("");
    }
  }, [open, agent, statusesAtOpen, liveModels, isOrchestrator]);

  if (!open) return null;

  function handleProviderChange(next: ProviderKind) {
    const nextMeta = PROVIDER_META[next];
    const choices = choicesForProvider(next, statusesAtOpen, liveModels, isOrchestrator);
    const firstModel = choices[0] ?? CUSTOM_MODEL_VALUE;
    setProvider(next);
    setHarness(nextMeta.defaultHarness);
    setModelSelect(firstModel);
    setCustomModel("");
    if (firstModel.startsWith("gemini-pro-orchestrator")) {
      setEffort("");
    }
    setError(null);
  }

  function handleModelChange(nextModel: string) {
    setModelSelect(nextModel);
    if (nextModel.startsWith("gemini-pro-orchestrator")) {
      setEffort("");
    }
  }

  const effortUnused = modelSelect.startsWith("gemini-pro-orchestrator");

  function handleSubmit() {
    if (isOrchestrator && (provider === "openAi" || provider === "codex")) {
      setError("Pick Claude Code, Antigravity, or an API or local provider for the lead.");
      return;
    }

    const trimmedRole = role.trim();
    if (!trimmedRole) {
      setError("Enter a name for this member.");
      return;
    }

    if (!chosenModel) {
      setError("Pick or enter a model name.");
      return;
    }

    const parsedCount = isOrchestrator ? 1 : Number.parseInt(count, 10);
    if (!Number.isInteger(parsedCount) || parsedCount < 1 || parsedCount > 16) {
      setError("Count must be a whole number between 1 and 16.");
      return;
    }

    const id = agent ? agent.id : uniqueId(slugifyId(trimmedRole, "member"), existingIds);
    // A choice made for the row stays, unless the member moves between free and billed.
    const sameBilling = !!agent && PROVIDER_META[agent.provider].billed === meta.billed;

    onSave({
      id,
      role: isOrchestrator ? agent?.role || "Assistant" : trimmedRole,
      roleKind: isOrchestrator ? null : roleKind,
      provider,
      model: chosenModel,
      effort: effortUnused || effort === "" ? null : effort,
      harness,
      count: parsedCount,
      useInChats: sameBilling ? agent.useInChats : null,
    });
  }

  return (
    <Dialog
      open
      onClose={onClose}
      title={isOrchestrator ? "Edit build job lead" : agent ? `Edit ${agent.role}` : "Add member"}
      onSubmit={handleSubmit}
      footer={
        <>
          <Button size="sm" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" size="sm" type="submit">
            {isOrchestrator ? "Save lead" : agent ? "Save member" : "Add member"}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        {isOrchestrator && (
          <Callout tone="info">
            The lead splits a build job across the members and reviews their results. Chats never use it.
          </Callout>
        )}

        <div className="grid grid-cols-[minmax(0,1fr)_160px] gap-3">
          <Field
            label="Name"
            value={role}
            onChange={(e) => setRole(e.target.value)}
            disabled={isOrchestrator}
            placeholder="e.g. Backend builder, Code reviewer, Test writer"
            autoFocus={!isOrchestrator}
          />
          {!isOrchestrator && (
            <FormField label="Kind">
              {(control) => (
                <select
                  {...control}
                  value={roleKind}
                  onChange={(e) => setRoleKind(e.target.value as RoleKind)}
                  className={inputClass()}
                >
                  {(Object.keys(ROLE_KIND_LABELS) as RoleKind[]).map((k) => (
                    <option key={k} value={k}>
                      {ROLE_KIND_LABELS[k]}
                    </option>
                  ))}
                </select>
              )}
            </FormField>
          )}
        </div>
        {!isOrchestrator && roleKind !== "writer" && (
          <p className="-mt-2 text-[11px] text-text-muted">
            {roleKind === "reviewer"
              ? "Reads the changes and says what's wrong with them. It should run on another provider or model than the writer."
              : "Runs the project's own checks. It makes no edits."}
          </p>
        )}

        <div className="grid grid-cols-2 gap-3">
          <FormField label="Provider">
            {(control) => (
              <select
                {...control}
                value={provider}
                onChange={(e) => handleProviderChange(e.target.value as ProviderKind)}
                className={inputClass()}
              >
                <optgroup label="Plan & quota">
                  <option value="claudeCode">Claude Code · plan</option>
                  <option value="antigravity">Antigravity · quota</option>
                </optgroup>
                <optgroup label="Free gateway">
                  <option value="freeLlmApi">FreeLLMAPI · free gateway</option>
                </optgroup>
                <optgroup label="Local">
                  <option value="ollama">Ollama · local</option>
                  <option value="strata">Strata · local</option>
                </optgroup>
                <optgroup label="API · billed">
                  <option value="anthropicApi">Anthropic API · $</option>
                  <option value="openAi" disabled={isOrchestrator}>
                    OpenAI API · ${isOrchestrator ? " · not supported as orchestrator" : ""}
                  </option>
                </optgroup>
                <optgroup label="Optional CLI">
                  <option value="codex" disabled={isOrchestrator}>
                    Codex CLI{providerStatusMap.codex?.available ? "" : " · not installed"}
                    {isOrchestrator ? " · not supported as orchestrator" : ""}
                  </option>
                </optgroup>
              </select>
            )}
          </FormField>

          <FormField label="Model">
            {(control) => (
              <select
                {...control}
                value={modelSelect}
                onChange={(e) => handleModelChange(e.target.value)}
                className={inputClass()}
              >
                {modelChoices.map((m) => (
                  <option key={m} value={m}>
                    {m}
                  </option>
                ))}
                <option value={CUSTOM_MODEL_VALUE}>Custom model…</option>
              </select>
            )}
          </FormField>
        </div>

        {modelSelect === CUSTOM_MODEL_VALUE && (
          <Field
            label="Custom model identifier"
            mono
            value={customModel}
            onChange={(e) => setCustomModel(e.target.value)}
            placeholder="e.g. qwen38-27b-64k"
          />
        )}

        {meta.note && <Callout tone="warning">{meta.note}</Callout>}

        {!isAvailable && (
          <Callout tone="warning">
            {meta.label} is not installed or running on this PC. You can still save this member; it can work once{" "}
            {meta.label} is there.
          </Callout>
        )}

        {meta.billed && !isOrchestrator && (
          <Callout tone="info">
            {agent?.useInChats && PROVIDER_META[agent.provider].billed
              ? "Billed per use, also in chats: this member is switched on for them."
              : "Billed per use, so it starts switched off for chats. Turn it on in the list when you want chats to use it."}
          </Callout>
        )}
        {provider === "strata" && !isOrchestrator && <StrataLoadChoice modelId={modelSelect} />}

        <div className="grid grid-cols-2 gap-3">
          <FormField label="Effort">
            {(control) => (
              <select
                {...control}
                value={effortUnused ? "" : effort}
                onChange={(e) => setEffort(e.target.value as Effort | "")}
                disabled={effortUnused}
                className={inputClass()}
              >
                {effortUnused ? (
                  <option value="">Not used</option>
                ) : (
                  EFFORT_OPTIONS.map((opt) => (
                    <option key={opt.value || "off"} value={opt.value}>
                      {opt.label}
                    </option>
                  ))
                )}
              </select>
            )}
          </FormField>

          <Field
            label="Count (1–16)"
            type="number"
            min={1}
            max={16}
            value={isOrchestrator ? "1" : count}
            onChange={(e) => setCount(e.target.value)}
            disabled={isOrchestrator}
            className="tabular-nums"
          />
        </div>

        <details>
          <summary className="cursor-pointer rounded-xs text-[12px] text-text-secondary outline-none focus-visible:shadow-focus">
            Build job options
          </summary>
          <div className="mt-3 flex flex-col gap-1.5">
            <FormField label="Harness">
              {(control) => (
                <select
                  {...control}
                  value={harness}
                  onChange={(e) => setHarness(e.target.value as HarnessKind)}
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
            <p className="text-[11px] leading-relaxed text-text-muted">
              {HARNESS_HINTS[harness]} Only build jobs use this; Central picks it for chats.
            </p>
          </div>
        </details>

        {error && <Callout tone="danger">{error}</Callout>}
      </div>
    </Dialog>
  );
}
