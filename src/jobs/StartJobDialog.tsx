// Dialog for starting a new build job (T-013 / T-014). Matches jobs-mockup.html and DESIGN.md.
import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "./client";
import { providerMeta, type Job, type WorkerSpec } from "./api";
import { Button, Callout, Dialog, FormField, inputClass, ProviderChip, textareaClass } from "../ui";

export interface RosterPresetOption {
  id: string;
  name: string;
  orchestratorProvider?: string;
  orchestratorModel?: string;
  orchestratorEffort?: string;
  workers: WorkerSpec[];
}

export const DEFAULT_ROSTER_PRESETS: RosterPresetOption[] = [
  {
    id: "default-team",
    name: "Default team",
    orchestratorProvider: "claudeCode",
    orchestratorModel: "claude-opus-5-5",
    workers: [
      {
        id: "backend-1",
        role: "Backend #1",
        provider: "claudeCode",
        model: "claude-sonnet-5-5",
        harness: "claudeCode",
      },
      {
        id: "backend-2",
        role: "Backend #2",
        provider: "claudeCode",
        model: "claude-sonnet-5-5",
        harness: "claudeCode",
      },
      { id: "ui-builder", role: "UI builder", provider: "antigravity", model: "gemini-4-neon", harness: "agyCli" },
      {
        id: "reviewer",
        role: "Code reviewer",
        provider: "anthropicApi",
        model: "claude-opus-5-5",
        harness: "hubToolLoop",
      },
      {
        id: "quick-fixer",
        role: "Quick fixer",
        provider: "ollama",
        model: "qwen2.5-coder:14b",
        harness: "hubToolLoop",
      },
      { id: "local-tester", role: "Local tester", provider: "strata", model: "qwen3-coder", harness: "claudeCode" },
    ],
  },
  {
    id: "local-fast",
    name: "Local-only fast",
    orchestratorProvider: "ollama",
    orchestratorModel: "qwen2.5-coder:14b",
    workers: [
      { id: "local-1", role: "Builder #1", provider: "ollama", model: "qwen2.5-coder:14b", harness: "hubToolLoop" },
      { id: "local-2", role: "Builder #2", provider: "ollama", model: "qwen2.5-coder:14b", harness: "hubToolLoop" },
      { id: "local-3", role: "Tester", provider: "strata", model: "qwen3-coder", harness: "claudeCode" },
    ],
  },
  {
    id: "freellm-squad",
    name: "FreeLLMAPI squad",
    orchestratorProvider: "claudeCode",
    orchestratorModel: "claude-opus-5-5",
    workers: [
      {
        id: "lead-builder",
        role: "Lead builder",
        provider: "claudeCode",
        model: "claude-sonnet-5-5",
        harness: "claudeCode",
      },
      { id: "gw-1", role: "Draft helper #1", provider: "freeLlmApi", model: "free-coder", harness: "hubToolLoop" },
      { id: "gw-2", role: "Draft helper #2", provider: "freeLlmApi", model: "free-coder", harness: "hubToolLoop" },
      {
        id: "local-check",
        role: "Local tester",
        provider: "ollama",
        model: "qwen2.5-coder:14b",
        harness: "hubToolLoop",
      },
    ],
  },
  {
    id: "deep-review",
    name: "Deep review squad",
    orchestratorProvider: "claudeCode",
    orchestratorModel: "claude-opus-5-5",
    workers: [
      { id: "impl-1", role: "Implementer", provider: "claudeCode", model: "claude-opus-5-5", harness: "claudeCode" },
      {
        id: "audit-1",
        role: "Security reviewer",
        provider: "anthropicApi",
        model: "claude-opus-5-5",
        harness: "hubToolLoop",
      },
      { id: "codex-1", role: "Test writer", provider: "codex", model: "gpt-6.3-astra", harness: "native" },
    ],
  },
];

export interface StartJobDialogProps {
  open: boolean;
  onClose: () => void;
  onStarted: (job: Job) => void;
  projectFolders?: string[];
  defaultFolder?: string | null;
  defaultGoal?: string;
  chatId?: string | null;
  rosters?: RosterPresetOption[];
}

export default function StartJobDialog({
  open,
  onClose,
  onStarted,
  projectFolders = [],
  defaultFolder = null,
  defaultGoal = "",
  chatId = null,
  rosters,
}: StartJobDialogProps) {
  const presets = rosters && rosters.length > 0 ? rosters : DEFAULT_ROSTER_PRESETS;

  const initialFolders = useMemo(() => {
    const unique: string[] = [];
    const seen = new Set<string>();
    for (const raw of [defaultFolder, ...projectFolders]) {
      const p = raw?.trim();
      if (!p) continue;
      const key = p.toLowerCase();
      if (!seen.has(key)) {
        seen.add(key);
        unique.push(p);
      }
    }
    return unique;
  }, [defaultFolder, projectFolders]);

  const [goal, setGoal] = useState(defaultGoal);
  const [folders, setFolders] = useState<string[]>(initialFolders);
  const [repoPath, setRepoPath] = useState<string>(initialFolders[0] ?? "");
  const [rosterId, setRosterId] = useState<string>(presets[0]?.id ?? "");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const wasOpenRef = useRef(false);
  useEffect(() => {
    const opening = open && !wasOpenRef.current;
    wasOpenRef.current = open;
    if (!opening) return;
    setGoal(defaultGoal);
    setFolders(initialFolders);
    setRepoPath(defaultFolder?.trim() || initialFolders[0] || "");
    setRosterId((prev) => (presets.some((p) => p.id === prev) ? prev : (presets[0]?.id ?? "")));
    setError(null);
    setSubmitting(false);
  }, [open, defaultGoal, defaultFolder, initialFolders, presets]);

  if (!open) return null;

  const selectedPreset = presets.find((p) => p.id === rosterId) ?? presets[0];

  // Summarize provider counts for the team strip (including orchestrator).
  const teamCounts = new Map<string, number>();
  if (selectedPreset?.orchestratorProvider) {
    teamCounts.set(selectedPreset.orchestratorProvider, (teamCounts.get(selectedPreset.orchestratorProvider) ?? 0) + 1);
  }
  for (const w of selectedPreset?.workers ?? []) {
    teamCounts.set(w.provider, (teamCounts.get(w.provider) ?? 0) + 1);
  }

  async function handlePickFolder() {
    try {
      const picked = await api.pickFolder();
      if (!picked) return;
      setRepoPath(picked);
      setFolders((prev) => (prev.some((p) => p.toLowerCase() === picked.toLowerCase()) ? prev : [picked, ...prev]));
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  }

  async function handleSubmit() {
    if (submitting) return;
    const trimmedGoal = goal.trim();
    const trimmedPath = repoPath.trim();
    if (!trimmedGoal) {
      setError("Describe the goal for this job before starting.");
      return;
    }
    if (!trimmedPath) {
      setError("Choose a target project folder before starting.");
      return;
    }
    if (!selectedPreset || selectedPreset.workers.length === 0) {
      setError("Pick a roster preset with at least one worker.");
      return;
    }

    setSubmitting(true);
    setError(null);
    try {
      const job = await api.startJob({
        title: trimmedGoal.split(/\r?\n/)[0].slice(0, 80),
        goal: trimmedGoal,
        repoPath: trimmedPath,
        rosterName: selectedPreset.name,
        orchestratorProvider: selectedPreset.orchestratorProvider,
        orchestratorModel: selectedPreset.orchestratorModel,
        orchestratorEffort: selectedPreset.orchestratorEffort,
        workers: selectedPreset.workers,
        chatId: chatId ?? undefined,
        autoRun: true,
      });
      onStarted(job);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  }

  function clearErrorAnd<T>(set: (v: T) => void) {
    return (v: T) => {
      set(v);
      if (error) setError(null);
    };
  }
  const changeGoal = clearErrorAnd(setGoal);
  const changeRepoPath = clearErrorAnd(setRepoPath);

  return (
    <Dialog
      open
      onClose={onClose}
      closeDisabled={submitting}
      title="Start build job"
      onSubmit={() => void handleSubmit()}
      footer={
        <>
          <Button size="sm" onClick={onClose} disabled={submitting}>
            Cancel
          </Button>
          <Button variant="primary" size="sm" type="submit" busy={submitting}>
            {submitting ? "Starting…" : "Start job"}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <FormField label="Goal">
          {(control) => (
            <textarea
              {...control}
              rows={3}
              autoFocus
              value={goal}
              onChange={(e) => changeGoal(e.target.value)}
              placeholder="Describe what the team should build, fix, or verify"
              className={textareaClass}
            />
          )}
        </FormField>

        <FormField
          label="Target project folder"
          hint={
            <>
              Creates an isolated <span className="font-mono text-text-secondary">hub/job</span> branch from HEAD. Your
              checked-out branch is never touched.
            </>
          }
        >
          {(control) => (
            <div className="flex gap-2">
              {folders.length > 0 ? (
                <select
                  {...control}
                  value={repoPath}
                  onChange={(e) => changeRepoPath(e.target.value)}
                  className={`${inputClass({ mono: true })} min-w-0 flex-1`}
                >
                  {folders.map((folder) => (
                    <option key={folder} value={folder}>
                      {folder}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  {...control}
                  type="text"
                  value={repoPath}
                  onChange={(e) => changeRepoPath(e.target.value)}
                  placeholder="C:\Projects\my-repo"
                  className={`${inputClass({ mono: true })} min-w-0 flex-1`}
                />
              )}
              <Button icon="folder" onClick={handlePickFolder}>
                Choose folder…
              </Button>
            </div>
          )}
        </FormField>

        <FormField label="Roster preset">
          {(control) => (
            <select
              {...control}
              value={rosterId}
              onChange={(e) => setRosterId(e.target.value)}
              className={inputClass()}
            >
              {presets.map((preset) => (
                <option key={preset.id} value={preset.id}>
                  {preset.name} ({preset.workers.length} {preset.workers.length === 1 ? "worker" : "workers"})
                </option>
              ))}
            </select>
          )}
        </FormField>

        {teamCounts.size > 0 && (
          <div className="flex flex-wrap items-center gap-1.5 rounded-md border border-line bg-surface-card px-3 py-2">
            <span className="mr-1 text-[11px] text-text-muted">Team</span>
            {Array.from(teamCounts, ([provider, count]) => (
              <ProviderChip key={provider} provider={provider}>
                {providerMeta(provider).label} ×{count}
              </ProviderChip>
            ))}
          </div>
        )}

        {error && <Callout tone="danger">{error}</Callout>}
      </div>
    </Dialog>
  );
}
