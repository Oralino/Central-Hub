// The Roster (T-012, T-144; mockup brain/design/mockups/roster-in-chats-interactive.html): the
// owner's teams, for chats and build jobs alike. Members with what each may do and whether it can
// work now, the build job lead, and how chats use a team. Every change saves by itself; editing the
// built-in team first makes a copy of it, which takes its place.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { loadCatalog, loadStrataInstalled } from "../components/NewChatControls";
import { useLatestRequest } from "../components/useLatestRequest";
import { api as settingsApi } from "../settings/client";
import type { SubagentSettings } from "../settings/api";
import {
  Badge,
  Button,
  Callout,
  ConfirmDialog,
  Icon,
  Menu,
  MenuItem,
  MenuSeparator,
  ProviderMark,
  SectionHeader,
  StatusDot,
  Toggle,
  inputClass,
  toProvider,
  useToast,
} from "../ui";
import { AgentModal, type LiveModels } from "./AgentModal";
import {
  EFFORT_LABELS,
  isOrchestratorAgent,
  mapStatusToProvider,
  slugifyId,
  type AgentSpec,
  type MemberStatus,
  type ProviderKind,
  type ProviderStatus,
  type RosterPreset,
} from "./api";
import { ChatLimitsCard, UseInChatsCard } from "./ChatTeamSettings";
import { api } from "./client";
import { TeamNameDialog } from "./TeamNameDialog";
import { canDo, freeId, inChats, kindLabel, legacyMembers, memberState, membersOf } from "./team";
import { useTeamStatus } from "./useTeamStatus";

const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Columns a narrow page (window less sidebar) folds into a line under the member's name. */
const WIDE_COLUMNS = ["Effort", "Can", "Count"];

type Naming = { kind: "rename" | "duplicate"; initial: string };

export function RosterView() {
  const [teams, setTeams] = useState<RosterPreset[]>([]);
  const [activeId, setActiveId] = useState("");
  const [defaultId, setDefaultId] = useState<string | null>(null);
  const [chats, setChats] = useState<SubagentSettings | null>(null);
  const [providers, setProviders] = useState<ProviderStatus[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<{ agent: AgentSpec | null } | null>(null);
  const [naming, setNaming] = useState<Naming | null>(null);
  const [deleting, setDeleting] = useState(false);
  // Each provider's own model list (T-131). The dialog's form gets this and the provider statuses as
  // they were when it opened, so one that arrives late can't reset a half-filled form (T-147).
  const [liveModels, setLiveModels] = useState<LiveModels>({});
  const [modalModels, setModalModels] = useState<LiveModels>({});
  const [modalStatuses, setModalStatuses] = useState<Partial<Record<ProviderKind, ProviderStatus>>>({});
  const toast = useToast();
  const say = useCallback((message: string) => toast.show({ tone: "success", message }), [toast]);

  // Only the newest load may update the view, and none after unmount.
  const beginLoad = useLatestRequest();
  const load = useCallback(async () => {
    const current = beginLoad();
    setLoading(true);
    try {
      const [list, settings] = await Promise.all([api.listRosters(), settingsApi.getSettings().catch(() => null)]);
      if (!current()) return;
      setTeams(list);
      setChats(settings?.subagents ?? null);
      const def = list.find((t) => t.id === settings?.defaultRosterId)?.id ?? list[0]?.id ?? null;
      setDefaultId(def);
      setActiveId((id) => (list.some((t) => t.id === id) ? id : (def ?? "")));
      setError(null);
    } catch (e) {
      if (current()) setError(errorText(e));
    } finally {
      if (current()) setLoading(false);
    }
  }, [beginLoad]);
  useEffect(() => void load(), [load]);

  // Only the member form needs these, and asking every tool takes seconds.
  useEffect(() => {
    let alive = true;
    api
      .providerStatuses()
      .then((list) => alive && setProviders(list))
      .catch(() => {});
    return () => void (alive = false);
  }, []);

  useEffect(() => {
    let alive = true;
    // Strata's installed models, served or not, as in the chat's picker (T-147). The list read at
    // startup shows at once; a fresh read and the catalog take seconds.
    const showStrata = (strata: string[]) => alive && setLiveModels((m) => ({ ...m, strata }));
    const installed = loadStrataInstalled().then(async (cached) => {
      showStrata(cached);
      const fresh = await loadStrataInstalled(true);
      return fresh.length > 0 ? fresh : cached; // a failed read is empty too
    });
    void installed.then(showStrata);
    Promise.all([loadCatalog(), installed])
      .then(([c, strata]) => {
        const ids = (list: { id: string }[] = []) => list.map((m) => m.id);
        const source = (id: string) => ids(c.local.find((s) => s.id === id)?.models);
        if (alive)
          setLiveModels({
            claudeCode: ids(c.claude),
            antigravity: ids(c.antigravity),
            codex: ids(c.codex),
            anthropicApi: source("anthropic"),
            openAi: source("openai"),
            ollama: source("ollama"),
            strata: [...new Set([...source("strata"), ...strata])],
            freeLlmApi: source("freellm"),
          });
      })
      // The dialog then offers the built-in lists.
      .catch(() => {});
    return () => void (alive = false);
  }, []);

  const providerStatusMap = useMemo(() => {
    const map: Partial<Record<ProviderKind, ProviderStatus>> = {};
    for (const st of providers) {
      const kind = mapStatusToProvider(st.id);
      if (kind) map[kind] = st;
    }
    return map;
  }, [providers]);

  const team = teams.find((t) => t.id === activeId);
  const statuses = useTeamStatus(team);
  const lead = team?.agents.find(isOrchestratorAgent);
  const members = membersOf(team);
  const chatsOn = !!chats?.enabled;
  const legacy = team && chats && team.id === defaultId ? legacyMembers(chats.models, team) : [];

  // Saves run one after another, so two quick switches can't write the older team last. Changes
  // that belong together go in one job: when its first step fails the rest doesn't run, and the
  // page shows what is really saved before the next job starts.
  const saving = useRef<Promise<unknown>>(Promise.resolve());
  const inOrder = (job: () => Promise<unknown>, done?: string) => {
    saving.current = saving.current.then(job).then(
      () => done && say(done),
      async (e) => {
        await load();
        setError(errorText(e));
      },
    );
  };

  /** Reads the settings fresh and changes only what is asked, so no other setting is overwritten. */
  const saveSettings = async (change: { defaultRosterId?: string; subagents?: Partial<SubagentSettings> }) => {
    const now = await settingsApi.getSettings();
    const saved = await settingsApi.saveSettings({
      ...now,
      ...(change.defaultRosterId ? { defaultRosterId: change.defaultRosterId } : {}),
      subagents: { ...now.subagents, ...change.subagents },
    });
    setChats(saved.subagents);
  };
  const changeChats = (change: Partial<SubagentSettings>) => {
    setChats((c) => c && { ...c, ...change });
    inOrder(() => saveSettings({ subagents: change }));
  };
  const makeDefault = (t: RosterPreset) => {
    setDefaultId(t.id);
    inOrder(() => saveSettings({ defaultRosterId: t.id }), `"${t.name}" is now the default team.`);
  };

  /** Shows and saves a changed team, then runs `after`. The built-in one can't change: a copy takes
   * its place, as the default too. */
  const saveTeam = (changed: RosterPreset, message?: string, after?: () => Promise<unknown>) => {
    let next = changed;
    if (changed.builtIn) {
      const taken = new Set(teams.map((t) => t.id));
      next = { ...changed, id: freeId("my-team", taken), name: "My team", builtIn: false };
      const names = new Set(teams.map((t) => t.name));
      for (let n = 2; names.has(next.name); n += 1) next.name = `My team ${n}`;
    }
    const isNew = !teams.some((t) => t.id === next.id);
    setTeams((list) => (isNew ? [...list, next] : list.map((t) => (t.id === next.id ? next : t))));
    setActiveId(next.id);
    setError(null);
    const newDefault = changed.builtIn && changed.id === defaultId;
    if (newDefault) setDefaultId(next.id);
    inOrder(
      async () => {
        await api.saveRoster(next);
        if (newDefault) await saveSettings({ defaultRosterId: next.id });
        await after?.();
      },
      changed.builtIn ? `Saved as your own team, "${next.name}". The built-in one stays as it was.` : message,
    );
  };
  const saveAgents = (agents: AgentSpec[], message?: string, after?: () => Promise<unknown>) =>
    team && saveTeam({ ...team, agents }, message, after);

  const openMember = (agent: AgentSpec | null) => {
    setModalModels(liveModels);
    setModalStatuses(providerStatusMap);
    setEditing({ agent });
  };
  const saveMember = (saved: AgentSpec) => {
    if (!team) return;
    const known = team.agents.some((a) => a.id === saved.id);
    saveAgents(
      known ? team.agents.map((a) => (a.id === saved.id ? saved : a)) : [...team.agents, saved],
      known ? `Saved "${saved.role}".` : `Added "${saved.role}".`,
    );
    setEditing(null);
  };
  const duplicateMember = (agent: AgentSpec) => {
    if (!team) return;
    const id = freeId(slugifyId(`${agent.id}-copy`, "member"), new Set(team.agents.map((a) => a.id)));
    saveAgents([...team.agents, { ...agent, id, role: `${agent.role} copy` }], `Duplicated "${agent.role}".`);
  };
  const addLegacy = () => {
    if (!team) return;
    const message = legacy.length === 1 ? "Added to the team." : "Added all to the team.";
    // The old settings are emptied only once the members are saved.
    saveAgents([...team.agents, ...legacy], message, () => saveSettings({ subagents: { models: {} } }));
  };

  const confirmName = (name: string) => {
    if (!team || !naming) return;
    if (naming.kind === "rename") saveTeam({ ...team, name }, `Renamed to "${name}".`);
    else {
      const id = freeId(slugifyId(name, "team"), new Set(teams.map((t) => t.id)));
      saveTeam({ ...team, id, name, builtIn: false }, `Added "${name}".`);
    }
    setNaming(null);
  };
  const deleteTeam = () => {
    if (!team) return;
    const next = teams.filter((t) => t.id !== team.id);
    const id = team.id;
    setDeleting(false);
    setTeams(next);
    const def = id === defaultId ? (next[0]?.id ?? null) : defaultId;
    setActiveId(def ?? "");
    setDefaultId(def);
    inOrder(async () => {
      await api.deleteRoster(id);
      if (def && def !== defaultId) await saveSettings({ defaultRosterId: def });
    }, `Deleted "${team.name}".`);
  };

  return (
    <div data-area="chat" className="flex h-full min-h-0 flex-col bg-bg text-text">
      <header className="flex min-h-14 shrink-0 flex-wrap items-center gap-3 border-b border-line px-6 py-2">
        <h1 className="text-title text-text">Roster</h1>
        <div className="w-56">
          <select
            value={activeId}
            onChange={(e) => {
              setActiveId(e.target.value);
              setError(null);
            }}
            disabled={teams.length === 0}
            aria-label="Team"
            className={inputClass({ size: "sm" })}
          >
            {teams.map((t) => (
              <option key={t.id} value={t.id}>
                {t.name}
              </option>
            ))}
          </select>
        </div>
        {team &&
          (team.id === defaultId ? (
            <Badge>Default team</Badge>
          ) : (
            <Button size="sm" onClick={() => makeDefault(team)}>
              Make default
            </Button>
          ))}
        <div className="ml-auto flex items-center gap-2">
          <Menu
            label="Team actions"
            placement="bottom-end"
            width={184}
            trigger={(props) => (
              <Button {...props} variant="ghost" size="sm" iconOnly icon="more" aria-label="Team actions" />
            )}
          >
            <MenuItem
              disabled={!team || team.builtIn}
              onSelect={() => team && setNaming({ kind: "rename", initial: team.name })}
            >
              Rename team
            </MenuItem>
            <MenuItem
              disabled={!team}
              onSelect={() => team && setNaming({ kind: "duplicate", initial: `${team.name} copy` })}
            >
              Duplicate team
            </MenuItem>
            <MenuItem icon="refresh" onSelect={() => void load()}>
              Refresh
            </MenuItem>
            <MenuSeparator />
            <MenuItem icon="trash" tone="danger" disabled={!team || team.builtIn} onSelect={() => setDeleting(true)}>
              Delete team
            </MenuItem>
          </Menu>
          <Button variant="primary" size="sm" icon="plus" disabled={!team} onClick={() => openMember(null)}>
            Add member
          </Button>
        </div>
      </header>

      <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
        <div className="@container mx-auto flex max-w-6xl flex-col gap-4">
          {error && <Callout tone="danger">{error}</Callout>}
          {legacy.length > 0 && (
            <Callout tone="info">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <span className="min-w-0 flex-1">
                  {legacy.map((a) => a.role).join(", ")} {legacy.length === 1 ? "was" : "were"} allowed in chats under
                  the old Subagents settings, but {legacy.length === 1 ? "isn't" : "aren't"} on this team.
                </span>
                <span className="flex gap-2">
                  <Button size="sm" variant="ghost" onClick={() => changeChats({ models: {} })}>
                    Dismiss
                  </Button>
                  <Button size="sm" onClick={addLegacy}>
                    {legacy.length === 1 ? "Add to team" : `Add all ${legacy.length}`}
                  </Button>
                </span>
              </div>
            </Callout>
          )}
          {chats && <UseInChatsCard value={chats} onChange={changeChats} />}

          {/* relative: hidden labels inside must scroll with the table, not widen the page. */}
          <div className="relative overflow-x-auto rounded-lg border border-line bg-surface-card">
            <table className="w-full border-collapse text-left text-[13px]">
              <thead>
                <tr className="border-b border-line text-[11px] text-text-muted">
                  {["Member", "Model", ...WIDE_COLUMNS, "Status", "Use in chats"].map((h) => (
                    <th
                      key={h}
                      className={`px-3 py-2 font-medium whitespace-nowrap @min-[900px]:px-4 ${WIDE_COLUMNS.includes(h) ? "@max-[900px]:hidden" : h === "Model" ? "@max-[640px]:hidden" : ""}`}
                    >
                      {h}
                    </th>
                  ))}
                  <th className="px-4 py-2">
                    <span className="sr-only">Actions</span>
                  </th>
                </tr>
              </thead>
              <tbody className="divide-y divide-line">
                {members.length === 0 && (
                  <tr>
                    <td colSpan={8} className="px-4 py-8 text-center text-[12px] text-text-muted">
                      {loading ? "Loading your team…" : "No members yet. Add member puts the first one on the team."}
                    </td>
                  </tr>
                )}
                {members.map((a) => (
                  <MemberRow
                    key={a.id}
                    agent={a}
                    status={statuses?.get(a.id) ?? null}
                    chatsOn={chatsOn}
                    onEdit={() => openMember(a)}
                    onDuplicate={() => duplicateMember(a)}
                    onRemove={() =>
                      team &&
                      saveAgents(
                        team.agents.filter((x) => x.id !== a.id),
                        `Removed "${a.role}".`,
                      )
                    }
                    onUseInChats={(useInChats) =>
                      team && saveAgents(team.agents.map((x) => (x.id === a.id ? { ...x, useInChats } : x)))
                    }
                  />
                ))}
              </tbody>
            </table>
          </div>

          {lead && (
            <section aria-label="Build jobs only" className="flex flex-col gap-2.5">
              <SectionHeader title="Build jobs only" />
              <div className="flex items-center justify-between gap-4 rounded-lg border border-line bg-surface-card px-4 py-3">
                <div className="min-w-0 flex-1">
                  <div className="text-[13px] text-text">Build job lead</div>
                  <div className="text-[11px] text-text-muted">
                    Splits a build job across the members. Chats never use it: there, the model you're talking to leads.
                  </div>
                </div>
                <ModelName agent={lead} />
                <Button size="sm" aria-label="Edit build job lead" onClick={() => openMember(lead)}>
                  Edit
                </Button>
              </div>
            </section>
          )}

          {chats && <ChatLimitsCard value={chats} onChange={changeChats} />}
        </div>
      </div>

      <AgentModal
        open={editing !== null}
        agent={editing?.agent ?? null}
        existingIds={team?.agents.map((a) => a.id) ?? []}
        providerStatusMap={providerStatusMap}
        statusesAtOpen={modalStatuses}
        liveModels={modalModels}
        onClose={() => setEditing(null)}
        onSave={saveMember}
      />
      <TeamNameDialog
        open={naming !== null}
        title={naming?.kind === "duplicate" ? "Duplicate team" : "Rename team"}
        initial={naming?.initial ?? ""}
        confirmLabel={naming?.kind === "duplicate" ? "Duplicate team" : "Rename team"}
        taken={teams.filter((t) => naming?.kind === "duplicate" || t.id !== activeId).map((t) => t.name)}
        onClose={() => setNaming(null)}
        onConfirm={confirmName}
      />
      <ConfirmDialog
        open={deleting}
        title={`Delete "${team?.name ?? ""}"?`}
        tone="danger"
        confirmLabel="Delete team"
        cancelLabel="Keep team"
        onConfirm={deleteTeam}
        onCancel={() => setDeleting(false)}
      >
        Its {members.length} {members.length === 1 ? "member goes" : "members go"} with it. Chats that use it move to
        the default team.
      </ConfirmDialog>
    </div>
  );
}

/** The provider's logo and the model's name, as in the table and the lead's card. */
function ModelName({ agent }: { agent: AgentSpec }) {
  const provider = toProvider(agent.provider);
  return (
    <span className="flex min-w-0 items-center gap-2">
      {provider && <ProviderMark provider={provider} size="sm" />}
      <span className="min-w-0 truncate font-mono text-[12px] text-text-secondary" title={agent.model}>
        {agent.model}
      </span>
    </span>
  );
}

function MemberRow({
  agent,
  status,
  chatsOn,
  onEdit,
  onDuplicate,
  onRemove,
  onUseInChats,
}: {
  agent: AgentSpec;
  status: MemberStatus | null;
  chatsOn: boolean;
  onEdit: () => void;
  onDuplicate: () => void;
  onRemove: () => void;
  onUseInChats: (on: boolean) => void;
}) {
  const state = memberState(agent, status, chatsOn);
  const broken = !!status && status.state !== "ready";
  const effort = agent.effort ? EFFORT_LABELS[agent.effort] : "Default";
  const why = !chatsOn ? 'Turn on "Use the team in chats" first' : broken ? "Fix its model first" : undefined;
  return (
    <tr className="transition-colors hover:bg-surface-raised">
      <td className="px-3 py-2.5 @min-[900px]:px-4">
        <span className="flex items-center gap-2 @max-[640px]:flex-wrap @max-[640px]:gap-y-1">
          <span className="max-w-44 truncate text-text @min-[900px]:max-w-56" title={agent.role}>
            {agent.role}
          </span>
          <Badge>{kindLabel(agent)}</Badge>
        </span>
        <span className="mt-1 hidden max-w-44 @max-[640px]:block">
          <ModelName agent={agent} />
        </span>
        <span className="block text-[11px] text-text-muted @min-[900px]:hidden">
          {[effort, canDo(agent), agent.count > 1 && `×${agent.count}`].filter(Boolean).join(" · ")}
        </span>
      </td>
      <td className="max-w-44 px-3 py-2.5 @max-[640px]:hidden @min-[900px]:max-w-64 @min-[900px]:px-4">
        <ModelName agent={agent} />
      </td>
      <td className="px-4 py-2.5 text-text-secondary @max-[900px]:hidden">{effort}</td>
      <td className="px-4 py-2.5 whitespace-nowrap text-text-secondary @max-[900px]:hidden">{canDo(agent)}</td>
      <td className="px-4 py-2.5 text-text-secondary tabular-nums @max-[900px]:hidden">{agent.count}</td>
      <td className="px-3 py-2.5 @min-[900px]:px-4">
        <span
          className={`flex items-center gap-1.5 whitespace-nowrap ${
            state.tone === "warn" ? "text-warning" : state.tone === "ok" ? "text-text" : "text-text-muted"
          }`}
        >
          {state.tone === "warn" ? (
            <Icon name="alert" size={12} />
          ) : (
            state.tone === "ok" && <StatusDot status="done" label={undefined} />
          )}
          {state.word}
        </span>
        {state.detail && <span className="block text-[11px] text-text-muted">{state.detail}</span>}
      </td>
      <td className="px-3 py-2.5 @min-[900px]:px-4">
        <Toggle
          checked={inChats(agent) && !broken}
          disabled={!chatsOn || broken}
          title={why}
          aria-label={`Use ${agent.role} in chats`}
          onChange={onUseInChats}
        />
      </td>
      <td className="py-2.5 pr-2 @min-[900px]:pr-4">
        <span className="flex items-center justify-end gap-1">
          <Button
            size="sm"
            variant={broken ? "secondary" : "ghost"}
            aria-label={broken ? `Pick a model for ${agent.role}` : `Edit ${agent.role}`}
            onClick={onEdit}
          >
            {status?.state === "notFound" ? "Pick a model" : "Edit"}
          </Button>
          <Menu
            label={`More for ${agent.role}`}
            placement="bottom-end"
            width={176}
            trigger={(props) => (
              <Button {...props} variant="ghost" size="sm" iconOnly icon="more" aria-label={`More for ${agent.role}`} />
            )}
          >
            <MenuItem onSelect={onDuplicate}>Duplicate member</MenuItem>
            <MenuSeparator />
            <MenuItem icon="trash" tone="danger" onSelect={onRemove}>
              Remove from team
            </MenuItem>
          </Menu>
        </span>
      </td>
    </tr>
  );
}

export default RosterView;
