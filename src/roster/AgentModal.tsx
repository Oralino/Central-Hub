import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { useDialogFocus } from "../components/useDialogFocus";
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
import { Icon } from "../ui";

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

  // Focus trap, Escape to close, focus back to the opener on close.
  const dialogRef = useRef<HTMLDivElement>(null);
  useDialogFocus(open, dialogRef, onClose);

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

  function handleSubmit(e: FormEvent) {
    e.preventDefault();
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
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={dialogRef}
        className="w-full max-w-[460px] overflow-hidden rounded-xl border border-line-strong bg-surface-overlay shadow-overlay"
        role="dialog"
        aria-modal="true"
        aria-labelledby="agent-modal-title"
      >
        <div className="flex items-center justify-between border-b border-line px-4 py-3">
          <h2 id="agent-modal-title" className="text-[14px] font-medium text-text">
            {agent ? `Edit ${agent.role}` : "Add agent"}
          </h2>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1 text-text-secondary transition-colors hover:bg-surface-raised hover:text-text"
            aria-label="Close"
          >
            <Icon name="x" size={16} />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="space-y-3.5 p-4">
          {isOrchestrator && (
            <div className="rounded-lg border border-line bg-surface-card px-3 py-2 text-[12px] text-text-secondary">
              The Assistant orchestrates jobs. Its model and thinking level are chosen per chat.
            </div>
          )}

          <div>
            <label htmlFor="roster-agent-role" className="mb-1 block text-[11px] text-text-muted">
              Role
            </label>
            <input
              id="roster-agent-role"
              type="text"
              value={role}
              onChange={(e) => setRole(e.target.value)}
              readOnly={isOrchestrator}
              placeholder="e.g. Backend builder, Code reviewer, Test writer"
              autoFocus={!isOrchestrator}
              className="h-8 w-full rounded-lg border border-line-strong bg-surface-overlay px-2.5 text-[13px] text-text placeholder:text-text-muted read-only:bg-surface-card read-only:text-text-secondary"
            />
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label
                htmlFor="roster-agent-provider"
                className="mb-1 block text-[11px] text-text-muted"
              >
                Provider
              </label>
              <select
                id="roster-agent-provider"
                value={provider}
                onChange={(e) => handleProviderChange(e.target.value as ProviderKind)}
                className="h-8 w-full rounded-lg border border-line-strong bg-surface-overlay px-2 text-[13px] text-text"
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
                    Codex CLI
                    {providerStatusMap.codex?.available ? "" : " · not installed"}
                  </option>
                </optgroup>
              </select>
            </div>

            <div>
              <label htmlFor="roster-agent-model" className="mb-1 block text-[11px] text-text-muted">
                Model
              </label>
              {isOrchestrator ? (
                <input
                  id="roster-agent-model"
                  type="text"
                  value="Set in chat"
                  readOnly
                  className="h-8 w-full rounded-lg border border-line-strong bg-surface-card px-2.5 text-[13px] text-text-muted"
                />
              ) : (
                <select
                  id="roster-agent-model"
                  value={modelSelect}
                  onChange={(e) => setModelSelect(e.target.value)}
                  className="h-8 w-full rounded-lg border border-line-strong bg-surface-overlay px-2 text-[13px] text-text"
                >
                  {modelChoices.map((m) => (
                    <option key={m} value={m}>
                      {m}
                    </option>
                  ))}
                  <option value={CUSTOM_MODEL_VALUE}>Custom model…</option>
                </select>
              )}
            </div>
          </div>

          {!isOrchestrator && modelSelect === CUSTOM_MODEL_VALUE && (
            <div>
              <label
                htmlFor="roster-agent-custom-model"
                className="mb-1 block text-[11px] text-text-muted"
              >
                Custom model identifier
              </label>
              <input
                id="roster-agent-custom-model"
                type="text"
                value={customModel}
                onChange={(e) => setCustomModel(e.target.value)}
                placeholder="e.g. qwen38-27b-64k"
                className="h-8 w-full rounded-lg border border-line-strong bg-surface-overlay px-2.5 font-mono text-[12px] text-text placeholder:text-text-muted"
              />
            </div>
          )}

          {meta.note && (
            <div className="rounded-lg bg-warning-tint px-3 py-2 text-[11px] text-warning">
              {meta.note}
            </div>
          )}

          {!isAvailable && (
            <div className="rounded-lg bg-warning-tint px-3 py-2 text-[11px] text-warning">
              {meta.label} is not installed or running on this PC. You can still save this row in
              your roster; it stays muted until available.
            </div>
          )}

          <div className="grid grid-cols-3 gap-3">
            <div>
              <label htmlFor="roster-agent-effort" className="mb-1 block text-[11px] text-text-muted">
                Effort
              </label>
              <select
                id="roster-agent-effort"
                value={isOrchestrator ? "" : effort}
                onChange={(e) => setEffort(e.target.value as Effort | "")}
                disabled={isOrchestrator}
                className="h-8 w-full rounded-lg border border-line-strong bg-surface-overlay px-2 text-[13px] text-text disabled:bg-surface-card disabled:text-text-muted"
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
            </div>

            <div>
              <label
                htmlFor="roster-agent-harness"
                className="mb-1 block text-[11px] text-text-muted"
              >
                Harness
              </label>
              <select
                id="roster-agent-harness"
                value={harness}
                onChange={(e) => setHarness(e.target.value as HarnessKind)}
                className="h-8 w-full rounded-lg border border-line-strong bg-surface-overlay px-2 text-[13px] text-text"
              >
                {meta.harnesses.map((h) => (
                  <option key={h} value={h}>
                    {HARNESS_LABELS[h]}
                  </option>
                ))}
              </select>
            </div>

            <div>
              <label htmlFor="roster-agent-count" className="mb-1 block text-[11px] text-text-muted">
                Count (1–16)
              </label>
              <input
                id="roster-agent-count"
                type="number"
                min={1}
                max={16}
                value={isOrchestrator ? "1" : count}
                onChange={(e) => setCount(e.target.value)}
                disabled={isOrchestrator}
                className="h-8 w-full rounded-lg border border-line-strong bg-surface-overlay px-2.5 text-[13px] tabular-nums text-text disabled:bg-surface-card disabled:text-text-muted"
              />
            </div>
          </div>

          <p className="text-[11px] leading-relaxed text-text-muted">{HARNESS_HINTS[harness]}</p>

          {error && (
            <p role="alert" className="text-[12px] text-danger">
              {error}
            </p>
          )}

          <div className="flex items-center justify-end gap-2 border-t border-line pt-3">
            <button
              type="button"
              onClick={onClose}
              className="h-8 rounded-lg border border-line-strong px-3 text-[12px] text-text transition-colors hover:bg-surface-raised"
            >
              Cancel
            </button>
            <button
              type="submit"
              className="h-8 rounded-lg bg-primary px-3.5 text-[12px] font-medium text-on-primary transition-opacity hover:opacity-90"
            >
              {agent ? "Save changes" : "Add agent"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
