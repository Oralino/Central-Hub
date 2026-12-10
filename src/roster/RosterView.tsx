import { useLatestRequest } from "../components/useLatestRequest";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { IconDots, IconPlus, IconRefresh } from "@tabler/icons-react";
import {
  EFFORT_LABELS,
  HARNESS_LABELS,
  PROVIDER_META,
  isOrchestratorAgent,
  mapStatusToProvider,
  slugifyId,
  type AgentSpec,
  type ProviderKind,
  type ProviderStatus,
  type RosterPreset,
} from "./api";
import { api } from "./client";
import { AgentModal } from "./AgentModal";
import { SavePresetDialog } from "./SavePresetDialog";

interface RowMenuState {
  agentId: string;
  top: number;
  left: number;
}

export function RosterView() {
  const [presets, setPresets] = useState<RosterPreset[]>([]);
  const [activePresetId, setActivePresetId] = useState<string>("");
  const [workingAgents, setWorkingAgents] = useState<AgentSpec[]>([]);
  const [isDirty, setIsDirty] = useState(false);
  const [statuses, setStatuses] = useState<ProviderStatus[]>([]);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const [rowMenu, setRowMenu] = useState<RowMenuState | null>(null);
  const [agentModalOpen, setAgentModalOpen] = useState(false);
  const [editingAgent, setEditingAgent] = useState<AgentSpec | null>(null);
  const [saveDialogOpen, setSaveDialogOpen] = useState(false);

  const toastTimer = useRef<number | null>(null);

  const showToast = useCallback((message: string) => {
    setToast(message);
    if (toastTimer.current !== null) {
      window.clearTimeout(toastTimer.current);
    }
    toastTimer.current = window.setTimeout(() => {
      setToast(null);
      toastTimer.current = null;
    }, 2600);
  }, []);

  useEffect(() => {
    return () => {
      if (toastTimer.current !== null) window.clearTimeout(toastTimer.current);
    };
  }, []);

  // Only the newest load may update the view, and none after unmount.
  const beginLoad = useLatestRequest();

  const loadData = useCallback(async (selectPresetId?: string) => {
    const current = beginLoad();
    setLoading(true);
    setError(null);
    try {
      const [loadedPresets, loadedStatuses] = await Promise.all([
        api.listRosters(),
        api.providerStatuses().catch(() => [] as ProviderStatus[]),
      ]);
      if (!current()) return;
      setPresets(loadedPresets);
      setStatuses(loadedStatuses);

      const target =
        (selectPresetId && loadedPresets.find((p) => p.id === selectPresetId)) ||
        loadedPresets[0] ||
        null;
      if (target) {
        setActivePresetId(target.id);
        setWorkingAgents(target.agents.map((a) => ({ ...a })));
      } else {
        setActivePresetId("");
        setWorkingAgents([]);
      }
      setIsDirty(false);
    } catch (e) {
      if (current()) setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (current()) setLoading(false);
    }
  }, [beginLoad]);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  useEffect(() => {
    if (!rowMenu) return;
    const close = () => setRowMenu(null);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setRowMenu(null);
    };
    window.addEventListener("click", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [rowMenu]);

  const providerStatusMap = useMemo(() => {
    const map: Partial<Record<ProviderKind, ProviderStatus>> = {};
    for (const st of statuses) {
      const kind = mapStatusToProvider(st.id);
      if (kind) map[kind] = st;
    }
    return map;
  }, [statuses]);

  const activePreset = useMemo(
    () => presets.find((p) => p.id === activePresetId) ?? null,
    [presets, activePresetId],
  );

  const isProviderAvailable = useCallback(
    (kind: ProviderKind): boolean => {
      const st = providerStatusMap[kind];
      if (st) return st.available;
      return kind !== "codex";
    },
    [providerStatusMap],
  );

  const summary = useMemo(() => {
    let orchestrators = 0;
    let workers = 0;
    let installedRoles = 0;
    let hasUninstalled = false;

    for (const agent of workingAgents) {
      const available = isProviderAvailable(agent.provider);
      if (!available) {
        hasUninstalled = true;
        continue;
      }
      installedRoles += 1;
      if (isOrchestratorAgent(agent)) {
        orchestrators += agent.count;
      } else {
        workers += agent.count;
      }
    }
    return { orchestrators, workers, installedRoles, hasUninstalled };
  }, [workingAgents, isProviderAvailable]);

  function handlePresetChange(nextId: string) {
    const found = presets.find((p) => p.id === nextId);
    if (!found) return;
    setActivePresetId(found.id);
    setWorkingAgents(found.agents.map((a) => ({ ...a })));
    setIsDirty(false);
    setRowMenu(null);
    setError(null);
  }

  function openAddAgent() {
    setEditingAgent(null);
    setAgentModalOpen(true);
  }

  function handleSaveAgent(saved: AgentSpec) {
    setWorkingAgents((prev) => {
      const idx = prev.findIndex((a) => a.id === saved.id);
      if (idx >= 0) {
        const next = [...prev];
        next[idx] = saved;
        return next;
      }
      return [...prev, saved];
    });
    setIsDirty(true);
    setAgentModalOpen(false);
    showToast(editingAgent ? `Updated "${saved.role}".` : `Added "${saved.role}".`);
    setEditingAgent(null);
  }

  function handleRowAction(action: "edit" | "duplicate" | "remove", agent: AgentSpec) {
    setRowMenu(null);
    const orchestrator = isOrchestratorAgent(agent);

    if (action === "edit") {
      setEditingAgent(agent);
      setAgentModalOpen(true);
      return;
    }

    if (action === "duplicate") {
      if (orchestrator) {
        showToast("Each roster has one Assistant orchestrator.");
        return;
      }
      const existing = new Set(workingAgents.map((a) => a.id));
      const base = slugifyId(`${agent.id}-copy`, "agent");
      let id = base;
      let n = 2;
      while (existing.has(id)) {
        id = `${base}-${n}`;
        n += 1;
      }
      const copy: AgentSpec = {
        ...agent,
        id,
        role: `${agent.role} copy`,
      };
      setWorkingAgents((prev) => [...prev, copy]);
      setIsDirty(true);
      showToast(`Duplicated "${agent.role}".`);
      return;
    }

    if (action === "remove") {
      if (orchestrator) {
        showToast("The Assistant row cannot be removed.");
        return;
      }
      if (workingAgents.length <= 1) {
        showToast("A roster must keep at least one agent.");
        return;
      }
      setWorkingAgents((prev) => prev.filter((a) => a.id !== agent.id));
      setIsDirty(true);
      showToast(`Removed "${agent.role}".`);
    }
  }

  async function handleConfirmSavePreset(id: string, name: string) {
    setSaving(true);
    setError(null);
    try {
      const saved = await api.saveRoster({
        id,
        name,
        agents: workingAgents,
        builtIn: false,
      });
      setSaveDialogOpen(false);
      await loadData(saved.id);
      showToast(`Saved preset "${saved.name}".`);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  }

  async function handleDeletePreset() {
    if (!activePreset || activePreset.builtIn) return;
    setError(null);
    try {
      const deletedName = activePreset.name;
      await api.deleteRoster(activePreset.id);
      await loadData();
      showToast(`Deleted preset "${deletedName}".`);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  const menuAgent = rowMenu ? workingAgents.find((a) => a.id === rowMenu.agentId) ?? null : null;

  return (
    <div className="flex h-full min-h-0 flex-col bg-page text-fg">
      <header className="flex h-[44px] shrink-0 items-center justify-between gap-3 border-b border-line px-4">
        <div className="flex min-w-0 items-center gap-3">
          <h1 className="text-[15px] font-medium text-fg">Roster</h1>
          <div className="h-4 w-px bg-line" />
          <div className="flex min-w-0 items-center gap-2">
            <label htmlFor="roster-preset-select" className="text-[11px] text-fg-muted">
              Preset
            </label>
            <select
              id="roster-preset-select"
              value={activePresetId}
              onChange={(e) => handlePresetChange(e.target.value)}
              disabled={loading || presets.length === 0}
              aria-label="Roster preset"
              className="h-7 min-w-[170px] rounded-lg border border-line-strong bg-raised px-2 text-[12px] text-fg"
            >
              {presets.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
            {activePreset && (
              <span className="rounded-md border border-line bg-sunk px-1.5 py-0.5 text-[11px] text-fg-muted">
                {activePreset.builtIn ? "Built-in" : "Custom"}
              </span>
            )}
            {isDirty && (
              <span className="rounded-md bg-warning-bg px-1.5 py-0.5 text-[11px] font-medium text-warning">
                Unsaved changes
              </span>
            )}
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <button
            type="button"
            onClick={() => void loadData(activePresetId)}
            className="inline-flex h-7 w-7 items-center justify-center rounded-lg text-fg-2 transition-colors hover:bg-hover hover:text-fg"
            aria-label="Refresh rosters"
            title="Refresh rosters and provider status"
          >
            <IconRefresh size={15} stroke={1.75} />
          </button>
          {activePreset && !activePreset.builtIn && (
            <button
              type="button"
              onClick={() => void handleDeletePreset()}
              className="h-7 rounded-lg px-2.5 text-[12px] text-danger transition-colors hover:bg-hover"
            >
              Delete preset
            </button>
          )}
          <button
            type="button"
            onClick={() => setSaveDialogOpen(true)}
            className="h-7 rounded-lg border border-line-strong px-2.5 text-[12px] font-medium text-fg transition-colors hover:bg-hover"
          >
            Save preset
          </button>
          <button
            type="button"
            onClick={openAddAgent}
            className="inline-flex h-7 items-center gap-1.5 rounded-lg bg-primary px-3 text-[12px] font-medium text-on-primary transition-opacity hover:opacity-90"
          >
            <IconPlus size={14} stroke={2} />
            Add agent
          </button>
        </div>
      </header>

      <div className="flex shrink-0 items-center justify-between gap-4 border-b border-line bg-sunk px-4 py-2.5">
        <div className="text-[12px] text-fg-2">
          {loading
            ? "Loading roster…"
            : `${summary.orchestrators} orchestrator + ${summary.workers} active worker${
                summary.workers === 1 ? "" : "s"
              } across ${summary.installedRoles} available role${
                summary.installedRoles === 1 ? "" : "s"
              }`}
        </div>
        {summary.hasUninstalled && (
          <div className="flex items-center gap-1.5 rounded-md bg-warning-bg px-2 py-1 text-[11px] text-warning">
            <span className="h-[7px] w-[7px] shrink-0 rounded-full bg-warning" />
            <span>Rows for unavailable providers are skipped when a job starts.</span>
          </div>
        )}
      </div>

      {error && (
        <div
          role="alert"
          className="mx-4 mt-3 rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger"
        >
          {error}
        </div>
      )}

      <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
        <div className="overflow-hidden rounded-lg border border-line bg-page">
          <table className="w-full border-collapse text-left">
            <thead>
              <tr className="border-b border-line bg-sunk text-[11px] text-fg-muted">
                <th className="w-[23%] px-3 py-2 font-medium">Role</th>
                <th className="w-[20%] px-3 py-2 font-medium">Provider</th>
                <th className="w-[20%] px-3 py-2 font-medium">Model</th>
                <th className="w-[10%] px-3 py-2 font-medium">Effort</th>
                <th className="w-[14%] px-3 py-2 font-medium">Harness</th>
                <th className="w-[8%] px-3 py-2 text-right font-medium">Count</th>
                <th className="w-[5%] px-2 py-2 text-right font-medium">
                  <span className="sr-only">Actions</span>
                </th>
              </tr>
            </thead>
            <tbody className="divide-y divide-line">
              {!loading && workingAgents.length === 0 && (
                <tr>
                  <td colSpan={7} className="px-4 py-8 text-center text-[12px] text-fg-muted">
                    No agents in this roster yet. Select Add agent to configure a worker.
                  </td>
                </tr>
              )}
              {workingAgents.map((agent) => {
                const meta = PROVIDER_META[agent.provider];
                const available = isProviderAvailable(agent.provider);
                const orchestrator = isOrchestratorAgent(agent);

                return (
                  <tr
                    key={agent.id}
                    className={
                      available
                        ? "transition-colors hover:bg-hover"
                        : "bg-sunk/40 opacity-55 transition-colors"
                    }
                  >
                    <td className="px-3 py-2.5">
                      <div className="flex items-center gap-1.5 font-medium">
                        <span className={available ? "text-fg" : "text-fg-muted"}>
                          {agent.role}
                        </span>
                        {orchestrator && (
                          <span className="rounded-md border border-line bg-sunk px-1.5 py-0.5 text-[11px] font-normal text-fg-muted">
                            Orchestrator
                          </span>
                        )}
                      </div>
                    </td>
                    <td className="px-3 py-2.5">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span
                          className={`inline-flex items-center gap-1 whitespace-nowrap rounded-md px-1.5 py-0.5 text-[11px] font-medium ${meta.chipClass}`}
                        >
                          {meta.label}
                          {meta.billed && <span className="font-mono opacity-90">$</span>}
                        </span>
                        {!available && (
                          <span className="text-[11px] text-fg-muted">Not installed</span>
                        )}
                      </div>
                    </td>
                    <td className="px-3 py-2.5">
                      {orchestrator ? (
                        <span className="text-fg-muted">Set in chat</span>
                      ) : (
                        <span
                          className={`font-mono text-[12px] ${
                            available ? "text-fg-2" : "text-fg-muted"
                          }`}
                        >
                          {agent.model}
                        </span>
                      )}
                    </td>
                    <td className="px-3 py-2.5">
                      {orchestrator ? (
                        <span className="text-fg-muted">—</span>
                      ) : (
                        <span className={available ? "text-fg-2" : "text-fg-muted"}>
                          {agent.effort ? EFFORT_LABELS[agent.effort] : "Off"}
                        </span>
                      )}
                    </td>
                    <td className="px-3 py-2.5">
                      <span className={available ? "text-fg-2" : "text-fg-muted"}>
                        {HARNESS_LABELS[agent.harness]}
                      </span>
                    </td>
                    <td
                      className={`px-3 py-2.5 text-right font-medium tabular-nums ${
                        available ? "text-fg" : "text-fg-muted"
                      }`}
                    >
                      {agent.count}
                    </td>
                    <td className="px-2 py-2.5 text-right">
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          const rect = e.currentTarget.getBoundingClientRect();
                          setRowMenu({
                            agentId: agent.id,
                            top: rect.bottom + 4,
                            left: Math.max(8, rect.right - 160),
                          });
                        }}
                        className="inline-flex h-7 w-7 items-center justify-center rounded-lg text-fg-2 transition-colors hover:bg-hover hover:text-fg"
                        aria-label={`Row actions for ${agent.role}`}
                        aria-haspopup="menu"
                        aria-expanded={rowMenu?.agentId === agent.id}
                      >
                        <IconDots size={15} stroke={1.75} />
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>

        <div className="mt-3 flex flex-wrap items-center justify-between gap-2 text-[11px] text-fg-muted">
          <span>
            Each worker runs in its own git worktree. Raw-model and FreeLLMAPI workers use either
            Claude Code CLI (Harness A) or the Hub tool loop (Harness B).
          </span>
          <span className="font-mono">rosters.json</span>
        </div>
      </div>

      {rowMenu && menuAgent && (
        <div
          role="menu"
          style={{ top: rowMenu.top, left: rowMenu.left }}
          className="fixed z-50 w-40 rounded-lg border border-line-strong bg-raised p-1 text-[12px] shadow-[0_8px_24px_rgb(0_0_0/0.12)]"
          onClick={(e) => e.stopPropagation()}
        >
          <button
            type="button"
            role="menuitem"
            onClick={() => handleRowAction("edit", menuAgent)}
            className="flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-fg transition-colors hover:bg-hover"
          >
            Edit agent
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => handleRowAction("duplicate", menuAgent)}
            className="flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-fg transition-colors hover:bg-hover"
          >
            Duplicate row
          </button>
          <div className="my-1 border-t border-line" />
          <button
            type="button"
            role="menuitem"
            onClick={() => handleRowAction("remove", menuAgent)}
            className="flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-danger transition-colors hover:bg-hover"
          >
            Remove
          </button>
        </div>
      )}

      {toast && (
        <div
          role="status"
          aria-live="polite"
          className="fixed bottom-4 right-4 z-40 flex items-center gap-2 rounded-lg border border-line-strong bg-raised px-3 py-2 text-[12px] text-fg shadow-[0_8px_24px_rgb(0_0_0/0.12)]"
        >
          <span className="h-[7px] w-[7px] rounded-full bg-success" />
          <span>{toast}</span>
        </div>
      )}

      <AgentModal
        open={agentModalOpen}
        agent={editingAgent}
        existingIds={workingAgents.map((a) => a.id)}
        providerStatusMap={providerStatusMap}
        onClose={() => {
          setAgentModalOpen(false);
          setEditingAgent(null);
        }}
        onSave={handleSaveAgent}
      />

      <SavePresetDialog
        open={saveDialogOpen}
        activePreset={activePreset}
        allPresets={presets}
        agents={workingAgents}
        saving={saving}
        onClose={() => setSaveDialogOpen(false)}
        onConfirm={(id, name) => void handleConfirmSavePreset(id, name)}
      />
    </div>
  );
}

export default RosterView;
