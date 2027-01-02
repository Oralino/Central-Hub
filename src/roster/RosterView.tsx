// The Roster (T-012, T-144, redesigned in T-160; mockup brain/design/mockups/roster-redesign.html): the
// owner's teams, for chats and build jobs alike. Two views: the team, one row per member that opens in
// place to its form, and the limits chats work under. Switches save by themselves, a member's form on
// Save; editing the built-in team first makes a copy of it, which takes its place.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { loadCatalog, loadStrataInstalled } from "../components/NewChatControls";
import { useLatestRequest } from "../components/useLatestRequest";
import { api as settingsApi } from "../settings/client";
import type { SubagentSettings } from "../settings/api";
import type { SavedLoad } from "../strata/api";
import { api as strataApi } from "../strata/client";
import {
  Button,
  Callout,
  ConfirmDialog,
  Menu,
  MenuItem,
  MenuSeparator,
  SectionHeader,
  Segmented,
  Toggle,
  inputClass,
  useToast,
} from "../ui";
import { TeamAnswer } from "./Answer";
import {
  isOrchestratorAgent,
  mapStatusToProvider,
  slugifyId,
  type AgentSpec,
  type ProviderStatus,
  type RosterPreset,
} from "./api";
import { ChatLimits } from "./ChatLimits";
import { api } from "./client";
import { MemberEditor, type LiveModels, type MemberSave, type ProviderStatuses } from "./MemberEditor";
import { MemberRow } from "./MemberRow";
import { warmStrataModels } from "./StrataLoads";
import { TeamNameDialog } from "./TeamNameDialog";
import { freeId, legacyMembers, membersOf } from "./team";
import { useTeamStatus } from "./useTeamStatus";

const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Columns a narrow page (window less sidebar) folds into a line under the member's name. */
/** More teams than this are picked from a dropdown. */
const TEAMS_SIDE_BY_SIDE = 5;
/** The open row's id for the form that adds a member. */
const NEW = "";

type Naming = { kind: "rename" | "duplicate" | "new"; initial: string };

const NAMING: Record<Naming["kind"], { title: string; confirm: string }> = {
  rename: { title: "Rename team", confirm: "Rename team" },
  duplicate: { title: "Duplicate team", confirm: "Duplicate team" },
  new: { title: "New team", confirm: "Create team" },
};

export function RosterView() {
  const [view, setView] = useState<"team" | "limits">("team");
  const [teams, setTeams] = useState<RosterPreset[]>([]);
  const [activeId, setActiveId] = useState("");
  const [defaultId, setDefaultId] = useState<string | null>(null);
  const [chats, setChats] = useState<SubagentSettings | null>(null);
  const [providers, setProviders] = useState<ProviderStatus[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  // The open row: a member's id, NEW for the form that adds one, or null.
  const [openId, setOpenId] = useState<string | null>(null);
  // Whether the open form has unsaved changes, and the step that waits for the owner to drop them.
  const dirty = useRef(false);
  const onDirty = useCallback((d: boolean) => void (dirty.current = d), []);
  const [leaving, setLeaving] = useState<{ go: () => void } | null>(null);
  const [naming, setNaming] = useState<Naming | null>(null);
  const [deleting, setDeleting] = useState(false);
  // Each provider's own model list (T-131).
  const [liveModels, setLiveModels] = useState<LiveModels>({});
  const listRef = useRef<HTMLDivElement>(null);
  const toast = useToast();
  const say = useCallback(
    (message: string, undo?: () => void) =>
      toast.show({ tone: "success", message, action: undo && { label: "Undo", onClick: undo } }),
    [toast],
  );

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
  useEffect(warmStrataModels, []);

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
            grok: ids(c.grok),
            grokApi: source("xai"),
            anthropicApi: source("anthropic"),
            openAi: source("openai"),
            ollama: source("ollama"),
            strata: [...new Set([...source("strata"), ...strata])],
            freeLlmApi: source("freellm"),
          });
      })
      // The form then offers the built-in lists.
      .catch(() => {});
    return () => void (alive = false);
  }, []);

  const providerStatusMap = useMemo(() => {
    const map: ProviderStatuses = {};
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
  const inOrder = (job: () => Promise<unknown>, done?: string, undo?: () => void) => {
    saving.current = saving.current.then(job).then(
      () => done && say(done, undo),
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
  const saveTeam = (changed: RosterPreset, message?: string, after?: () => Promise<unknown>, undo?: () => void) => {
    let next = changed;
    if (changed.builtIn) {
      const taken = new Set(teams.map((t) => t.id));
      next = { ...changed, id: freeId("my-team", taken), name: "My team", builtIn: false };
      const names = new Set(teams.map((t) => t.name));
      for (let n = 2; names.has(next.name); n += 1) next.name = `My team ${n}`;
    }
    const isNew = !teams.some((t) => t.id === next.id);
    setTeams((list) => (isNew ? [...list, next] : list.map((t) => (t.id === next.id ? next : t))));
    if (isNew) setActiveId(next.id);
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
      changed.builtIn ? undefined : undo,
    );
  };
  // Undo works on the team as it is by then, so changes made in between stay.
  const latestTeams = useRef(teams);
  latestTeams.current = teams;
  const saveAgents = (
    agents: AgentSpec[],
    message?: string,
    {
      after,
      undo,
      afterUndo,
    }: {
      after?: () => Promise<unknown>;
      undo?: (now: AgentSpec[]) => AgentSpec[];
      afterUndo?: () => Promise<unknown>;
    } = {},
  ) => {
    if (!team) return;
    const id = team.id;
    saveTeam(
      { ...team, agents },
      message,
      after,
      undo &&
        (() => {
          const now = latestTeams.current.find((t) => t.id === id);
          if (now) saveTeam({ ...now, agents: undo(now.agents) }, "Change undone.", afterUndo);
        }),
    );
  };

  /** Runs a step that closes the open form, first asking when that would lose unsaved changes. */
  const leave = (go: () => void) => (dirty.current ? setLeaving({ go }) : go());
  const openRow = (id: string | null) => leave(() => setOpenId(id));
  /** Opens a member from the answer at the top and brings its row into view. */
  const revealMember = (a: AgentSpec) =>
    leave(() => {
      setOpenId(a.id);
      requestAnimationFrame(() => {
        const row = rowButton(a.id);
        row?.focus({ preventScroll: true });
        const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
        row?.scrollIntoView({ behavior: calm ? "auto" : "smooth", block: "center" });
      });
    });
  const rowButton = (id: string) => listRef.current?.querySelector<HTMLElement>(`[data-row-id="${CSS.escape(id)}"]`);

  const saveMember = ({ agent: saved, load: loadSave }: MemberSave) => {
    if (!team) return;
    const saveLoad = (l: SavedLoad) => () => strataApi.strataSaveLoad(l);
    if (!saved) {
      // Only the model's load settings changed: the team stays as it is.
      if (loadSave)
        inOrder(saveLoad(loadSave.now), "Saved the load settings.", () =>
          inOrder(saveLoad(loadSave.before), "Change undone."),
        );
      const id = openId;
      setOpenId(null);
      if (id) requestAnimationFrame(() => rowButton(id)?.focus());
      return;
    }
    const loads = loadSave && { after: saveLoad(loadSave.now), afterUndo: saveLoad(loadSave.before) };
    const before = team.agents.find((a) => a.id === saved.id);
    const name = isOrchestratorAgent(saved) ? "the build job lead" : `"${saved.role}"`;
    if (before)
      saveAgents(
        team.agents.map((a) => (a.id === saved.id ? saved : a)),
        `Saved ${name}.`,
        { ...loads, undo: (now) => now.map((a) => (a.id === saved.id ? before : a)) },
      );
    else
      saveAgents([...team.agents, saved], `Added ${name}.`, {
        ...loads,
        undo: (now) => now.filter((a) => a.id !== saved.id),
      });
    setOpenId(null);
    if (before) requestAnimationFrame(() => rowButton(saved.id)?.focus());
  };
  const duplicateMember = (agent: AgentSpec) => {
    if (!team) return;
    const id = freeId(slugifyId(`${agent.id}-copy`, "member"), new Set(team.agents.map((a) => a.id)));
    saveAgents([...team.agents, { ...agent, id, role: `${agent.role} copy` }], `Duplicated "${agent.role}".`, {
      undo: (now) => now.filter((a) => a.id !== id),
    });
    setOpenId(null);
  };
  const removeMember = (agent: AgentSpec) => {
    if (!team) return;
    const at = team.agents.findIndex((a) => a.id === agent.id);
    saveAgents(
      team.agents.filter((a) => a.id !== agent.id),
      `Removed "${agent.role}".`,
      { undo: (now) => (now.some((a) => a.id === agent.id) ? now : [...now.slice(0, at), agent, ...now.slice(at)]) },
    );
    setOpenId(null);
  };
  const addLegacy = () => {
    if (!team) return;
    const message = legacy.length === 1 ? "Added to the team." : "Added all to the team.";
    // The old settings are emptied only once the members are saved.
    saveAgents([...team.agents, ...legacy], message, { after: () => saveSettings({ subagents: { models: {} } }) });
  };

  const confirmName = (name: string) => {
    if (!team || !naming) return;
    if (naming.kind === "rename") saveTeam({ ...team, name }, `Renamed to "${name}".`);
    else {
      const id = freeId(slugifyId(name, "team"), new Set(teams.map((t) => t.id)));
      // A new team starts with this one's build job lead and no members.
      const agents = naming.kind === "new" ? team.agents.filter(isOrchestratorAgent) : team.agents;
      saveTeam({ ...team, id, name, agents, builtIn: false }, `Added "${name}".`);
      setOpenId(null);
    }
    setNaming(null);
  };
  const deleteTeam = () => {
    if (!team) return;
    const next = teams.filter((t) => t.id !== team.id);
    const id = team.id;
    setDeleting(false);
    setOpenId(null);
    setTeams(next);
    const def = id === defaultId ? (next[0]?.id ?? null) : defaultId;
    setActiveId(def ?? "");
    setDefaultId(def);
    inOrder(async () => {
      await api.deleteRoster(id);
      if (def && def !== defaultId) await saveSettings({ defaultRosterId: def });
    }, `Deleted "${team.name}".`);
  };

  const pickTeam = (id: string) =>
    leave(() => {
      setActiveId(id);
      setOpenId(null);
      setError(null);
    });

  // Esc closes the open row, unless a dialog or menu is on top.
  const escape = useRef(() => {});
  escape.current = () => {
    if (openId === null || document.querySelector('[role="dialog"], [role="menu"]')) return;
    const id = openId;
    leave(() => {
      setOpenId(null);
      if (id !== NEW) rowButton(id)?.focus();
    });
  };
  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => ev.key === "Escape" && !ev.defaultPrevented && escape.current();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Up and Down move between the rows.
  function onArrow(ev: React.KeyboardEvent) {
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp") return;
    const rows = [...(listRef.current?.querySelectorAll<HTMLElement>("[data-row-id]") ?? [])];
    const i = rows.indexOf(ev.target as HTMLElement);
    if (i < 0) return;
    ev.preventDefault();
    rows[i + (ev.key === "ArrowDown" ? 1 : -1)]?.focus();
  }

  const editor = (agent: AgentSpec | null) => (
    <MemberEditor
      key={agent?.id ?? NEW}
      agent={agent}
      status={(agent && statuses?.get(agent.id)) ?? null}
      existingIds={team?.agents.map((a) => a.id) ?? []}
      statuses={providerStatusMap}
      liveModels={liveModels}
      onDirty={onDirty}
      onSave={saveMember}
      onCancel={() => setOpenId(null)}
      onDuplicate={() => agent && leave(() => duplicateMember(agent))}
      onRemove={() => agent && removeMember(agent)}
    />
  );
  const row = (agent: AgentSpec) => (
    <MemberRow
      key={agent.id}
      agent={agent}
      status={statuses?.get(agent.id) ?? null}
      chatsOn={chatsOn}
      open={openId === agent.id}
      onOpen={() => openRow(openId === agent.id ? null : agent.id)}
      onUseInChats={(useInChats) =>
        team && saveAgents(team.agents.map((a) => (a.id === agent.id ? { ...a, useInChats } : a)))
      }
    >
      {editor(agent)}
    </MemberRow>
  );
  const addButton = (
    <Button size="sm" icon="plus" disabled={!team} onClick={() => openRow(NEW)}>
      Add member
    </Button>
  );

  return (
    <div data-area="chat" className="flex h-full min-h-0 flex-col bg-bg text-text">
      <header className="flex min-h-14 shrink-0 flex-wrap items-center gap-x-3.5 gap-y-1.5 border-b border-line px-4 py-2 sm:px-6">
        <h1 className="text-title text-text">Roster</h1>
        <Segmented
          size="sm"
          aria-label="Roster view"
          value={view}
          onChange={(v) =>
            v !== view &&
            leave(() => {
              setView(v);
              setOpenId(null);
            })
          }
          options={[
            { value: "team", label: "Team" },
            { value: "limits", label: "Chat limits" },
          ]}
        />
        {view === "team" && <span className="ml-auto">{addButton}</span>}
      </header>

      <div className="min-h-0 flex-1 overflow-y-auto px-4 pt-5 pb-5 sm:px-6">
        <div className="@container mx-auto flex max-w-400 flex-col gap-5">
          {error && <Callout tone="danger">{error}</Callout>}
          {view === "limits" ? (
            chats ? (
              <ChatLimits value={chats} onChange={changeChats} />
            ) : (
              <p className="text-text-muted">{loading ? "Loading the limits" : "The limits couldn't be read."}</p>
            )
          ) : !team ? (
            <p className="text-text-muted">{loading ? "Loading your team" : "No team yet."}</p>
          ) : (
            <>
              <TeamAnswer
                team={team}
                statuses={statuses}
                chatsOn={chatsOn}
                defaultName={team.id === defaultId ? null : (teams.find((t) => t.id === defaultId)?.name ?? null)}
                onOpen={revealMember}
              />
              {legacy.length > 0 && (
                <Callout tone="info">
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <span className="min-w-0 flex-1 basis-60">
                      {legacy.map((a) => a.role).join(", ")} {legacy.length === 1 ? "was" : "were"} allowed in chats
                      under the old Subagents settings, but {legacy.length === 1 ? "isn't" : "aren't"} on this team.
                    </span>
                    <span className="flex gap-2 sm:-my-1.25">
                      <Button
                        size="sm"
                        variant="ghost"
                        className="max-sm:-ml-2.75"
                        onClick={() => changeChats({ models: {} })}
                      >
                        Dismiss
                      </Button>
                      <Button size="sm" onClick={addLegacy}>
                        {legacy.length === 1 ? "Add to team" : `Add all ${legacy.length}`}
                      </Button>
                    </span>
                  </div>
                </Callout>
              )}
              <div className="flex flex-wrap items-center gap-2.5">
                {teams.length > TEAMS_SIDE_BY_SIDE ? (
                  <div className="w-56">
                    <select
                      value={activeId}
                      onChange={(e) => pickTeam(e.target.value)}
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
                ) : (
                  <div className="max-w-full overflow-x-auto">
                    <Segmented
                      size="sm"
                      aria-label="Team"
                      value={activeId}
                      onChange={pickTeam}
                      options={teams.map((t) => ({ value: t.id, label: t.name }))}
                    />
                  </div>
                )}
                {team.id === defaultId ? (
                  <span className="text-[12px] text-text-muted">Default for new chats</span>
                ) : (
                  <Button size="sm" onClick={() => makeDefault(team)}>
                    Make default
                  </Button>
                )}
                <Menu
                  label="Team actions"
                  width={184}
                  trigger={(props) => (
                    <Button {...props} variant="ghost" size="sm" iconOnly icon="more" aria-label="Team actions" />
                  )}
                >
                  <MenuItem disabled={!lead} onSelect={() => leave(() => setNaming({ kind: "new", initial: "" }))}>
                    New team
                  </MenuItem>
                  <MenuItem
                    disabled={!team || team.builtIn}
                    onSelect={() => team && setNaming({ kind: "rename", initial: team.name })}
                  >
                    Rename team
                  </MenuItem>
                  <MenuItem
                    disabled={!team}
                    onSelect={() => leave(() => setNaming({ kind: "duplicate", initial: `${team.name} copy` }))}
                  >
                    Duplicate team
                  </MenuItem>
                  <MenuItem icon="refresh" onSelect={() => leave(() => void load())}>
                    Refresh
                  </MenuItem>
                  <MenuSeparator />
                  <MenuItem
                    icon="trash"
                    tone="danger"
                    disabled={!team || team.builtIn}
                    onSelect={() => setDeleting(true)}
                  >
                    Delete team
                  </MenuItem>
                </Menu>
                {chats && (
                  <span className="ml-auto flex items-center gap-2 pr-9 text-[12px] text-text-secondary">
                    <span aria-hidden="true">Use in chats</span>
                    <Toggle
                      checked={chats.enabled}
                      aria-label="Use the team in chats"
                      onChange={(enabled) => changeChats({ enabled })}
                    />
                  </span>
                )}
              </div>

              <div ref={listRef} onKeyDown={onArrow} className="flex flex-col gap-7">
                <section>
                  <SectionHeader title="Members" meta={members.length > 0 ? "In chats" : undefined} className="mb-2" />
                  {members.map(row)}
                  {openId === NEW ? (
                    <div className="border-t border-line bg-surface-sunk px-2 pt-3 pb-3.5 text-[12px] text-text-secondary">
                      <h3 className="mb-2.5 text-[13px] text-text">New member</h3>
                      {editor(null)}
                    </div>
                  ) : (
                    members.length === 0 && <div className="py-3">{addButton}</div>
                  )}
                </section>
                {lead && (
                  <section>
                    <SectionHeader title="Build jobs only" className="mb-2" />
                    {row(lead)}
                  </section>
                )}
              </div>
              {team.builtIn && (
                <p className="text-[12px] text-text-muted">
                  This team comes with Central. Changing it makes your own copy, and this one stays as it is.
                </p>
              )}
            </>
          )}
        </div>
      </div>

      <TeamNameDialog
        open={naming !== null}
        title={NAMING[naming?.kind ?? "rename"].title}
        initial={naming?.initial ?? ""}
        confirmLabel={NAMING[naming?.kind ?? "rename"].confirm}
        taken={teams.filter((t) => naming?.kind !== "rename" || t.id !== activeId).map((t) => t.name)}
        onClose={() => setNaming(null)}
        onConfirm={confirmName}
      />
      <ConfirmDialog
        open={leaving !== null}
        title="Discard your changes?"
        tone="danger"
        confirmLabel="Discard changes"
        cancelLabel="Keep editing"
        onConfirm={() => {
          dirty.current = false;
          setLeaving(null);
          leaving?.go();
        }}
        onCancel={() => setLeaving(null)}
      >
        The open member has changes you haven't saved.
      </ConfirmDialog>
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

export default RosterView;
