// Dialog for starting a new build job (T-013 / T-014). Matches jobs-mockup.html and DESIGN.md.
import { useEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent } from "react";
import { IconFolderOpen, IconX } from "@tabler/icons-react";
import { api } from "./client";
import { providerMeta, type Job, type WorkerSpec } from "./api";

export interface RosterPresetOption {
  id: string;
  name: string;
  orchestratorProvider?: string;
  orchestratorModel?: string;
  workers: WorkerSpec[];
}

export const DEFAULT_ROSTER_PRESETS: RosterPresetOption[] = [
  {
    id: "default-team",
    name: "Default team",
    orchestratorProvider: "claudeCode",
    orchestratorModel: "claude-opus-5-5",
    workers: [
      { id: "backend-1", role: "Backend #1", provider: "claudeCode", model: "claude-sonnet-5-5", harness: "claudeCode" },
      { id: "backend-2", role: "Backend #2", provider: "claudeCode", model: "claude-sonnet-5-5", harness: "claudeCode" },
      { id: "ui-builder", role: "UI builder", provider: "antigravity", model: "gemini-4-neon", harness: "agyCli" },
      { id: "reviewer", role: "Code reviewer", provider: "anthropicApi", model: "claude-opus-5-5", harness: "hubToolLoop" },
      { id: "quick-fixer", role: "Quick fixer", provider: "ollama", model: "qwen2.5-coder:14b", harness: "hubToolLoop" },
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
      { id: "lead-builder", role: "Lead builder", provider: "claudeCode", model: "claude-sonnet-5-5", harness: "claudeCode" },
      { id: "gw-1", role: "Draft helper #1", provider: "freeLlmApi", model: "free-coder", harness: "hubToolLoop" },
      { id: "gw-2", role: "Draft helper #2", provider: "freeLlmApi", model: "free-coder", harness: "hubToolLoop" },
      { id: "local-check", role: "Local tester", provider: "ollama", model: "qwen2.5-coder:14b", harness: "hubToolLoop" },
    ],
  },
  {
    id: "deep-review",
    name: "Deep review squad",
    orchestratorProvider: "claudeCode",
    orchestratorModel: "claude-opus-5-5",
    workers: [
      { id: "impl-1", role: "Implementer", provider: "claudeCode", model: "claude-opus-5-5", harness: "claudeCode" },
      { id: "audit-1", role: "Security reviewer", provider: "anthropicApi", model: "claude-opus-5-5", harness: "hubToolLoop" },
      { id: "codex-1", role: "Test writer", provider: "codex", model: "gpt-5-codex", harness: "native" },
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
  const dialogRef = useRef<HTMLDivElement>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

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
    setRosterId((prev) => (presets.some((p) => p.id === prev) ? prev : presets[0]?.id ?? ""));
    setError(null);
    setSubmitting(false);
  }, [open, defaultGoal, defaultFolder, initialFolders, presets]);

  useEffect(() => {
    if (!open) return;
    const opener = document.activeElement as HTMLElement | null;
    dialogRef.current?.focus();
    return () => opener?.focus?.();
  }, [open]);

  if (!open) return null;

  const selectedPreset = presets.find((p) => p.id === rosterId) ?? presets[0];

  // Summarize provider counts for the team strip (including orchestrator).
  const teamCounts = new Map<string, number>();
  if (selectedPreset?.orchestratorProvider) {
    teamCounts.set(
      selectedPreset.orchestratorProvider,
      (teamCounts.get(selectedPreset.orchestratorProvider) ?? 0) + 1,
    );
  }
  for (const w of selectedPreset?.workers ?? []) {
    teamCounts.set(w.provider, (teamCounts.get(w.provider) ?? 0) + 1);
  }

  async function handlePickFolder() {
    try {
      const picked = await api.pickFolder();
      if (!picked) return;
      setRepoPath(picked);
      setFolders((prev) =>
        prev.some((p) => p.toLowerCase() === picked.toLowerCase()) ? prev : [picked, ...prev],
      );
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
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

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      closeRef.current();
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4"
      onKeyDown={handleKeyDown}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={dialogRef}
        tabIndex={-1}
        role="dialog"
        aria-modal="true"
        aria-labelledby="start-job-dialog-title"
        className="w-full max-w-[480px] overflow-hidden rounded-xl border border-line-strong bg-raised shadow-[0_8px_24px_rgb(0_0_0/0.12)] outline-none"
      >
        <div className="flex items-center justify-between border-b border-line px-4 py-3">
          <h2 id="start-job-dialog-title" className="text-[14px] font-medium text-fg">
            Start build job
          </h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close"
            className="rounded-lg p-1 text-fg-2 transition-colors hover:bg-hover hover:text-fg"
          >
            <IconX size={16} aria-hidden="true" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="space-y-3.5 p-4">
          <div>
            <label htmlFor="start-job-goal" className="mb-1 block text-[11px] text-fg-muted">
              Goal
            </label>
            <textarea
              id="start-job-goal"
              rows={3}
              value={goal}
              onChange={(e) => {
                setGoal(e.target.value);
                if (error) setError(null);
              }}
              placeholder="Describe what the team should build, fix, or verify"
              className="w-full rounded-lg border border-line-strong bg-raised px-2.5 py-2 text-[13px] text-fg placeholder:text-fg-muted"
            />
          </div>

          <div>
            <label htmlFor="start-job-folder" className="mb-1 block text-[11px] text-fg-muted">
              Target project folder
            </label>
            <div className="flex gap-2">
              {folders.length > 0 ? (
                <select
                  id="start-job-folder"
                  value={repoPath}
                  onChange={(e) => {
                    setRepoPath(e.target.value);
                    if (error) setError(null);
                  }}
                  className="h-8 min-w-0 flex-1 rounded-lg border border-line-strong bg-raised px-2.5 font-mono text-[12px] text-fg"
                >
                  {folders.map((folder) => (
                    <option key={folder} value={folder}>
                      {folder}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  id="start-job-folder"
                  type="text"
                  value={repoPath}
                  onChange={(e) => {
                    setRepoPath(e.target.value);
                    if (error) setError(null);
                  }}
                  placeholder="C:\Projects\my-repo"
                  className="h-8 min-w-0 flex-1 rounded-lg border border-line-strong bg-raised px-2.5 font-mono text-[12px] text-fg placeholder:text-fg-muted"
                />
              )}
              <button
                type="button"
                onClick={handlePickFolder}
                className="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg border border-line-strong px-2.5 text-[12px] text-fg transition-colors hover:bg-hover"
              >
                <IconFolderOpen size={14} aria-hidden="true" />
                Choose folder…
              </button>
            </div>
            <p className="mt-1.5 text-[11px] text-fg-muted">
              Creates an isolated <span className="font-mono text-fg-2">hub/job</span> branch from HEAD. Your checked-out branch is never touched.
            </p>
          </div>

          <div>
            <label htmlFor="start-job-roster" className="mb-1 block text-[11px] text-fg-muted">
              Roster preset
            </label>
            <select
              id="start-job-roster"
              value={rosterId}
              onChange={(e) => setRosterId(e.target.value)}
              className="h-8 w-full rounded-lg border border-line-strong bg-raised px-2.5 text-[13px] text-fg"
            >
              {presets.map((preset) => (
                <option key={preset.id} value={preset.id}>
                  {preset.name} ({preset.workers.length} {preset.workers.length === 1 ? "worker" : "workers"})
                </option>
              ))}
            </select>
          </div>

          {teamCounts.size > 0 && (
            <div className="flex flex-wrap items-center gap-1.5 rounded-lg border border-line bg-sunk px-3 py-2 text-[11px]">
              <span className="mr-1 text-fg-muted">Team:</span>
              {Array.from(teamCounts.entries()).map(([provider, count]) => {
                const meta = providerMeta(provider);
                return (
                  <span
                    key={provider}
                    className={`inline-flex items-center rounded-md px-1.5 py-0.5 text-[11px] font-medium ${meta.chipClass}`}
                  >
                    {meta.label} ×{count}
                  </span>
                );
              })}
            </div>
          )}

          {error && (
            <div
              role="alert"
              className="rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger"
            >
              {error}
            </div>
          )}

          <div className="flex items-center justify-end gap-2 border-t border-line pt-2.5">
            <button
              type="button"
              onClick={onClose}
              className="h-8 rounded-lg border border-line-strong px-3 text-[12px] text-fg transition-colors hover:bg-hover"
            >
              Cancel
            </button>
            <button
              type="submit"
              className="h-8 rounded-lg bg-primary px-3.5 text-[12px] font-medium text-on-primary transition-opacity hover:opacity-90"
            >
              {submitting ? "Starting…" : "Start job"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
