import { useEffect, useMemo, useState } from "react";
import {
  EFFORT_LABELS,
  HARNESS_HINTS,
  HARNESS_LABELS,
  PROVIDER_META,
  isOrchestratorAgent,
  slugifyId,
  type AgentSpec,
  type Effort,
  type HarnessKind,
  type ProviderKind,
  type ProviderStatus,
} from "./api";
import { Button, Callout, Dialog, Field, FormField, inputClass } from "../ui";

interface AgentModalProps {
  open: boolean;
  agent: AgentSpec | null;
  existingIds: string[];
  providerStatusMap: Partial<Record<ProviderKind, ProviderStatus>>;
  onClose: () => void;
  onSave: (agent: AgentSpec) => void;
}

const EFFORT_OPTIONS: Array<{ value: Effort | ""; label: string }> = [
  { value: "", label: "Off" },
  { value: "low", label: EFFORT_LABELS.low },
  { value: "medium", label: EFFORT_LABELS.medium },
  { value: "high", label: EFFORT_LABELS.high },
  { value: "xhigh", label: EFFORT_LABELS.xhigh },
  { value: "max", label: EFFORT_LABELS.max },
];

const CUSTOM_MODEL_VALUE = "__custom__";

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
  onClose,
  onSave,
}: AgentModalProps) {
  const isOrchestrator = agent ? isOrchestratorAgent(agent) : false;

  const [role, setRole] = useState("");
  const [provider, setProvider] = useState<ProviderKind>("claudeCode");
  const [modelSelect, setModelSelect] = useState("");
  const [customModel, setCustomModel] = useState("");
  const [effort, setEffort] = useState<Effort | "">("medium");
  const [harness, setHarness] = useState<HarnessKind>("native");
  const [count, setCount] = useState("1");
  const [error, setError] = useState<string | null>(null);

  const meta = PROVIDER_META[provider];
  const status = providerStatusMap[provider];
  const isAvailable = status ? status.available : provider !== "codex";

  const modelChoices = useMemo(() => {
    const live = status?.models ?? [];
    const merged = [...live];
    for (const fallback of meta.fallbackModels) {
      if (!merged.includes(fallback)) merged.push(fallback);
    }
    return merged;
  }, [meta.fallbackModels, status?.models]);

  useEffect(() => {
    if (!open) return;
    const nextProvider: ProviderKind = agent ? agent.provider : "claudeCode";
    const nextMeta = PROVIDER_META[nextProvider];
    const nextStatus = providerStatusMap[nextProvider];
    const choices = [
      ...(nextStatus?.models ?? []),
      ...nextMeta.fallbackModels.filter((m) => !(nextStatus?.models ?? []).includes(m)),
    ];

    setRole(agent ? agent.role : "");
    setProvider(nextProvider);
    setEffort(agent ? (agent.effort ?? "") : "medium");
    setHarness(
      agent && nextMeta.harnesses.includes(agent.harness)
        ? agent.harness
        : nextMeta.defaultHarness,
    );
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
  }, [open, agent, providerStatusMap]);

  if (!open) return null;

  function handleProviderChange(next: ProviderKind) {
    const nextMeta = PROVIDER_META[next];
    const nextStatus = providerStatusMap[next];
    const choices = [
      ...(nextStatus?.models ?? []),
      ...nextMeta.fallbackModels.filter((m) => !(nextStatus?.models ?? []).includes(m)),
    ];
    setProvider(next);
    setHarness(nextMeta.defaultHarness);
    setModelSelect(choices[0] ?? CUSTOM_MODEL_VALUE);
    setCustomModel("");
    setError(null);
  }

  function handleSubmit() {
    const trimmedRole = role.trim();
    if (!trimmedRole) {
      setError("Enter a role name for this agent.");
      return;
    }

    const resolvedModel = isOrchestrator
      ? agent?.model || modelChoices[0] || "opus"
      : (modelSelect === CUSTOM_MODEL_VALUE ? customModel : modelSelect).trim();

    if (!resolvedModel) {
      setError("Pick or enter a model name.");
      return;
    }

    const parsedCount = isOrchestrator ? 1 : Number.parseInt(count, 10);
    if (!Number.isInteger(parsedCount) || parsedCount < 1 || parsedCount > 16) {
      setError("Count must be a whole number between 1 and 16.");
      return;
    }

    const id = agent
      ? agent.id
      : uniqueId(slugifyId(trimmedRole, "agent"), existingIds);

    onSave({
      id,
      role: isOrchestrator ? agent?.role || "Assistant" : trimmedRole,
      provider,
      model: resolvedModel,
      effort: isOrchestrator ? (agent?.effort ?? "medium") : effort === "" ? null : effort,
      harness,
      count: parsedCount,
    });
  }

  return (
    <Dialog
      open
      onClose={onClose}
      title={agent ? `Edit ${agent.role}` : "Add agent"}
      onSubmit={handleSubmit}
      footer={
        <>
          <Button size="sm" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" size="sm" type="submit">
            {agent ? "Save changes" : "Add agent"}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        {isOrchestrator && (
          <Callout tone="info">The Assistant orchestrates jobs. Its model and thinking level are chosen per chat.</Callout>
        )}

        <Field
          label="Role"
          value={role}
          onChange={(e) => setRole(e.target.value)}
          disabled={isOrchestrator}
          placeholder="e.g. Backend builder, Code reviewer, Test writer"
          autoFocus={!isOrchestrator}
        />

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
                  <option value="openAi">OpenAI API · $</option>
                </optgroup>
                <optgroup label="Optional CLI">
                  <option value="codex">
                    Codex CLI{providerStatusMap.codex?.available ? "" : " · not installed"}
                  </option>
                </optgroup>
              </select>
            )}
          </FormField>

          {isOrchestrator ? (
            <Field label="Model" value="Set in chat" disabled />
          ) : (
            <FormField label="Model">
              {(control) => (
                <select
                  {...control}
                  value={modelSelect}
                  onChange={(e) => setModelSelect(e.target.value)}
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
          )}
        </div>

        {!isOrchestrator && modelSelect === CUSTOM_MODEL_VALUE && (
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
            {meta.label} is not installed or running on this PC. You can still save this row in your roster; it stays
            muted until available.
          </Callout>
        )}

        <div className="grid grid-cols-3 gap-3">
          <FormField label="Effort">
            {(control) => (
              <select
                {...control}
                value={isOrchestrator ? "" : effort}
                onChange={(e) => setEffort(e.target.value as Effort | "")}
                disabled={isOrchestrator}
                className={inputClass()}
              >
                {isOrchestrator ? (
                  <option value="">Set in chat</option>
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

        <p className="text-[11px] leading-relaxed text-text-muted">{HARNESS_HINTS[harness]}</p>

        {error && <Callout tone="danger">{error}</Callout>}
      </div>
    </Dialog>
  );
}
