import { useLatestRequest } from "../components/useLatestRequest";
import { useCallback, useEffect, useMemo, useState } from "react";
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
import { AgentModal, type LiveModels } from "./AgentModal";
import { loadCatalog } from "../components/NewChatControls";
import { SavePresetDialog } from "./SavePresetDialog";
import { api as settingsApi } from "../settings/client";
import { Badge, Button, Callout, Menu, MenuItem, MenuSeparator, ProviderChip, Switch, useToast } from "../ui";

export function RosterView() {
  const [presets, setPresets] = useState<RosterPreset[]>([]);
  const [activePresetId, setActivePresetId] = useState<string>("");
  const [workingAgents, setWorkingAgents] = useState<AgentSpec[]>([]);
  const [isDirty, setIsDirty] = useState(false);
  const [statuses, setStatuses] = useState<ProviderStatus[]>([]);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Id of the default team (app setting); null until set, or when settings can't be read.
  const [defaultRosterId, setDefaultRosterId] = useState<string | null>(null);

  const [agentModalOpen, setAgentModalOpen] = useState(false);
  const [editingAgent, setEditingAgent] = useState<AgentSpec | null>(null);
  // Each provider's own model list (T-131). The dialog gets the copy from when it opened, so a
  // list that arrives late can't reset a half-filled form.
  const [liveModels, setLiveModels] = useState<LiveModels>({});
  const [modalModels, setModalModels] = useState<LiveModels>({});
  const [saveDialogOpen, setSaveDialogOpen] = useState(false);

  const toast = useToast();
  const showToast = useCallback(
    (message: string, tone: "success" | "info" = "success") => toast.show({ tone, message }),
    [toast],
  );

  // Only the newest load may update the view, and none after unmount.
  const beginLoad = useLatestRequest();

  const loadData = useCallback(
    async (selectPresetId?: string) => {
      const current = beginLoad();
      setLoading(true);
      setError(null);
      try {
        const [loadedPresets, loadedStatuses, loadedDefault] = await Promise.all([
          api.listRosters(),
          api.providerStatuses().catch(() => [] as ProviderStatus[]),
          settingsApi.getSettings().then(
            (s) => s.defaultRosterId,
            () => null,
          ),
        ]);
        if (!current()) return;
        setPresets(loadedPresets);
        setStatuses(loadedStatuses);
        setDefaultRosterId(loadedDefault);

        const target =
          (selectPresetId && loadedPresets.find((p) => p.id === selectPresetId)) || loadedPresets[0] || null;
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
    },
    [beginLoad],
  );

  useEffect(() => {
    void loadData();
  }, [loadData]);

  useEffect(() => {
    let alive = true;
    loadCatalog()
      .then((c) => {
        const ids = (list: { id: string }[] = []) => list.map((m) => m.id);
        const source = (id: string) => ids(c.local.find((s) => s.id === id)?.models);
        if (alive)
          setLiveModels({
            claudeCode: ids(c.claude),
            antigravity: ids(c.antigravity),
            codex: ids(c.codex),
            anthropicApi: source("anthropic"),
            openAi: source("openai"),
          });
      })
      // The dialog then offers the built-in lists.
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  const providerStatusMap = useMemo(() => {
    const map: Partial<Record<ProviderKind, ProviderStatus>> = {};
    for (const st of statuses) {
      const kind = mapStatusToProvider(st.id);
      if (kind) map[kind] = st;
    }
    return map;
  }, [statuses]);

  const activePreset = useMemo(() => presets.find((p) => p.id === activePresetId) ?? null, [presets, activePresetId]);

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
    setError(null);
  }

  function openAddAgent() {
    setEditingAgent(null);
    setModalModels(liveModels);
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
    const orchestrator = isOrchestratorAgent(agent);

    if (action === "edit") {
      setEditingAgent(agent);
      setModalModels(liveModels);
      setAgentModalOpen(true);
      return;
    }

    if (action === "duplicate") {
      if (orchestrator) {
        showToast("Each roster has one Assistant orchestrator.", "info");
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
        showToast("The Assistant row cannot be removed.", "info");
        return;
      }
      if (workingAgents.length <= 1) {
        showToast("A roster must keep at least one agent.", "info");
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

  // The team new jobs start from: the saved id if that preset still exists, else the first one.
  const effectiveDefaultId = presets.find((p) => p.id === defaultRosterId)?.id ?? presets[0]?.id ?? null;

  // Turning the switch on makes the active preset the default; it can't be switched off, only
  // replaced by choosing another team (one team is always the default). Re-reads settings first
  // so no other setting is overwritten.
  async function handleSetDefault(next: boolean) {
    if (!next || !activePreset) return;
    setError(null);
    try {
      const current = await settingsApi.getSettings();
      await settingsApi.saveSettings({ ...current, defaultRosterId: activePreset.id });
      setDefaultRosterId(activePreset.id);
      showToast(`"${activePreset.name}" is now the default team.`);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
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

  return (
    <div data-area="chat" className="flex h-full min-h-0 flex-col bg-bg text-text">
      <header className="flex h-14 shrink-0 items-center justify-between gap-3 border-b border-line px-6">
        <div className="flex min-w-0 items-center gap-3">
          <h1 className="text-title text-text">Roster</h1>
          <div className="h-4 w-px bg-line" />
          <div className="flex min-w-0 items-center gap-2">
            <label htmlFor="roster-preset-select" className="text-[11px] text-text-muted">
              Preset
            </label>
            <select
              id="roster-preset-select"
              value={activePresetId}
              onChange={(e) => handlePresetChange(e.target.value)}
              disabled={loading || presets.length === 0}
              aria-label="Roster preset"
              className="h-7 min-w-[170px] rounded-lg border border-line-strong bg-surface-overlay px-2 text-[12px] text-text"
            >
              {presets.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
            {activePreset && (
              <span className="rounded-md border border-line bg-surface-card px-1.5 py-0.5 text-[11px] text-text-muted">
                {activePreset.builtIn ? "Built-in" : "Custom"}
              </span>
            )}
            {isDirty && (
              <span className="rounded-md bg-warning-tint px-1.5 py-0.5 text-[11px] font-medium text-warning">
                Unsaved changes
              </span>
            )}
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          {activePreset && (
            <Switch
              label="Default team"
              checked={activePreset.id === effectiveDefaultId}
              disabled={loading || activePreset.id === effectiveDefaultId}
              onChange={(v) => void handleSetDefault(v)}
            />
          )}
          <Button
            variant="ghost"
            size="sm"
            iconOnly
            icon="refresh"
            onClick={() => void loadData(activePresetId)}
            aria-label="Refresh rosters"
            title="Refresh rosters and provider status"
          />
          {activePreset && !activePreset.builtIn && (
            <Button variant="danger" size="sm" onClick={() => void handleDeletePreset()}>
              Delete preset
            </Button>
          )}
          <Button size="sm" onClick={() => setSaveDialogOpen(true)}>
            Save preset
          </Button>
          <Button variant="primary" size="sm" icon="plus" onClick={openAddAgent}>
            Add agent
          </Button>
        </div>
      </header>

      <div className="flex shrink-0 items-center justify-between gap-4 border-b border-line bg-surface-card px-4 py-2.5">
        <div className="text-[12px] text-text-secondary">
          {loading
            ? "Loading roster…"
            : `${summary.orchestrators} orchestrator + ${summary.workers} active worker${
                summary.workers === 1 ? "" : "s"
              } across ${summary.installedRoles} available role${summary.installedRoles === 1 ? "" : "s"}`}
        </div>
        {summary.hasUninstalled && (
          <Callout tone="warning" className="py-1">
            Rows for unavailable providers are skipped when a job starts.
          </Callout>
        )}
      </div>

      {error && (
        <Callout tone="danger" className="mx-4 mt-3">
          {error}
        </Callout>
      )}

      <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
        <div className="overflow-hidden rounded-lg border border-line bg-surface-card">
          <table className="w-full border-collapse text-left">
            <thead>
              <tr className="border-b border-line bg-surface-card text-[11px] text-text-muted">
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
                  <td colSpan={7} className="px-4 py-8 text-center text-[12px] text-text-muted">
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
                        ? "transition-colors hover:bg-surface-raised"
                        : "bg-surface-card/40 opacity-55 transition-colors"
                    }
                  >
                    <td className="px-3 py-2.5">
                      <div className="flex items-center gap-1.5 font-medium">
                        <span className={available ? "text-text" : "text-text-muted"}>{agent.role}</span>
                        {orchestrator && <Badge>Orchestrator</Badge>}
                      </div>
                    </td>
                    <td className="px-3 py-2.5">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <ProviderChip provider={agent.provider}>
                          {meta.label}
                          {meta.billed && <span className="font-mono"> $</span>}
                        </ProviderChip>
                        {!available && <span className="text-[11px] text-text-muted">Not installed</span>}
                      </div>
                    </td>
                    <td className="px-3 py-2.5">
                      <span
                        className={`font-mono text-[12px] ${available ? "text-text-secondary" : "text-text-muted"}`}
                      >
                        {agent.model}
                      </span>
                    </td>
                    <td className="px-3 py-2.5">
                      <span className={available ? "text-text-secondary" : "text-text-muted"}>
                        {agent.effort ? EFFORT_LABELS[agent.effort] : "Off"}
                      </span>
                    </td>
                    <td className="px-3 py-2.5">
                      <span className={available ? "text-text-secondary" : "text-text-muted"}>
                        {HARNESS_LABELS[agent.harness]}
                      </span>
                    </td>
                    <td
                      className={`px-3 py-2.5 text-right font-medium tabular-nums ${
                        available ? "text-text" : "text-text-muted"
                      }`}
                    >
                      {agent.count}
                    </td>
                    <td className="px-2 py-2.5 text-right">
                      <Menu
                        label={`Actions for ${agent.role}`}
                        placement="bottom-end"
                        width={168}
                        trigger={(props) => (
                          <Button
                            {...props}
                            variant="ghost"
                            size="sm"
                            iconOnly
                            icon="more"
                            aria-label={`Row actions for ${agent.role}`}
                          />
                        )}
                      >
                        <MenuItem onSelect={() => handleRowAction("edit", agent)}>Edit agent</MenuItem>
                        <MenuItem onSelect={() => handleRowAction("duplicate", agent)}>Duplicate row</MenuItem>
                        <MenuSeparator />
                        <MenuItem icon="trash" tone="danger" onSelect={() => handleRowAction("remove", agent)}>
                          Remove
                        </MenuItem>
                      </Menu>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>

        <div className="mt-3 flex flex-wrap items-center justify-between gap-2 text-[11px] text-text-muted">
          <span>
            Each worker runs in its own git worktree. Raw-model and FreeLLMAPI workers use either Claude Code CLI
            (Harness A) or the Hub tool loop (Harness B).
          </span>
          <span className="font-mono">rosters.json</span>
        </div>
      </div>

      <AgentModal
        open={agentModalOpen}
        agent={editingAgent}
        existingIds={workingAgents.map((a) => a.id)}
        providerStatusMap={providerStatusMap}
        liveModels={modalModels}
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
