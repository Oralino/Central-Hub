import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import Sidebar, { type View } from "./components/Sidebar";
import { syncModelOptions } from "./chats/modelOptions";
import { syncLiveRuns } from "./chats/liveRuns";
import { useSidebarWidth } from "./components/SidebarResizer";
import ChatView, { type ChatLead } from "./components/ChatView";
import { NEW_CHAT_KEY } from "./components/usePanel";
import { PanelRail } from "./components/PanelRail";
import { PanelStatus } from "./components/PanelStatus";
import { toolInfo } from "./components/panelTools";
import { SidePanel } from "./components/SidePanel";
import { ON_THIS_PC, ThisComputerCard, type LocalModel } from "./components/ThisComputerCard";
import { ChatOverview } from "./components/ChatOverview";
import { ChatContextCard, type ChatContextPanelState } from "./components/ChatContextCard";
import { StrataLoadHost } from "./strata/StrataLoadHost";
import { HomeSidePanel } from "./home/HomeSidePanel";
import { useAwayJobs } from "./home/useAwayJobs";
import ClaudeArtifactsView from "./claudeweb/ClaudeArtifactsView";
import ExploreView from "./claudeweb/ExploreView";
import { START_CHAT_EVENT, type ChatSeed, type StartChatRequest } from "./claudeweb/seed";
import GeminiWebView from "./geminiweb/GeminiWebView";
import ExtensionsView from "./extensions/ExtensionsView";
import JobsView, { type JobFocusRequest, type JobLimitConfig } from "./jobs/JobsView";
import { mockInitialView } from "./jobs/mockGate";
import type { Job } from "./jobs/api";
import { toTimestampMs } from "./lib/time";
import { api as rosterApi } from "./roster/client";
import { type RosterPreset } from "./roster/api";
import { api as chatsApi } from "./chats/client";
import NeedsYouView from "./needsyou/NeedsYouView";
import { api as needsYouApi } from "./needsyou/client";
import type { NotifyTarget } from "./needsyou/api";
import { blockedChatIds } from "./needsyou/display";
import { useNeedsYou } from "./needsyou/useNeedsYou";
import RosterView from "./roster/RosterView";
import { NO_TEAM } from "./roster/team";
import UsageView from "./usage/UsageView";
import SettingsView, { type SettingsFocus, type SettingsSection } from "./settings/SettingsView";
import { api as settingsApi } from "./settings/client";
import { applyTheme } from "./theme";
import { applyTextSettings } from "./settings/textStyle";
import { DEFAULT_TEXT } from "./settings/api";
import ThemeBackground from "./components/ThemeBackground";
import type { AppSettings, CustomTheme } from "./settings/api";
import { chatKey, type ChatSummary, type PlanTask } from "./chats/api";
import { useUpdater } from "./updater/useUpdater";
import { Icon, PanelBox, RAIL_WIDTH } from "./ui";
import { closeArtifactsOf, moveArtifacts, openArtifact, setFullscreen } from "./artifacts/store";
import { useCloseArtifacts } from "./artifacts/useCloseArtifacts";

// The artifact bodies (T-064) load only once an artifact opens: the Jobs drawer and the side panel's host.
const ArtifactPanel = lazy(() => import("./artifacts/ArtifactPanel"));
const ArtifactHost = lazy(() => import("./artifacts/ArtifactPanel").then((m) => ({ default: m.ArtifactHost })));
import { ApprovalHost } from "./approvals/ApprovalHost";
import { refreshWorktrees, useWorktrees, worktreeFor } from "./chats/worktrees";
import { ChatSearchHost } from "./components/ChatSearch";
import { useApprovals } from "./approvals/store";
import { rosterToOption } from "./app/rosterOption";
import { UpdateDialog } from "./app/UpdateDialog";
import { useChatPanel } from "./app/useChatPanel";
import { useFileDropGuard } from "./app/useFileDropGuard";

// App shell from DESIGN.md "Layout": sidebar (240px, resizable 200 to 420, T-022) | main | on the chat
// screen the side panel and its rail (T-151). Below 1200px window width the panel slides over the chat.
export default function App() {
  const { closeTabs, dialog: closeDialog } = useCloseArtifacts();
  // `?mock=<state>` (plain-browser dev mock only) opens the screen of a "Waiting for you" state.
  const [view, setView] = useState<View>(() => mockInitialView() ?? "chat");
  const [sidebarWidth, setSidebarWidth] = useSidebarWidth();
  const updater = useUpdater();
  // Settings is a pop-up over the current view (T-027); null when closed.
  const [settingsSection, setSettingsSection] = useState<SettingsSection | null>(null);
  // A control Settings scrolls to and focuses when opened from elsewhere (T-065).
  const [settingsFocus, setSettingsFocus] = useState<SettingsFocus | undefined>(undefined);
  const [settingsVersion, setSettingsVersion] = useState(0);
  // The imported chat open in the chat view (T-009); null is a new hub chat.
  const [chat, setChat] = useState<ChatSummary | null>(null);
  // T-088: Explore and Claude artifacts hand over a prepared first message for a new chat.
  const [seed, setSeed] = useState<ChatSeed | null>(null);
  const seedCount = useRef(0);
  const clearSeed = useCallback(() => setSeed(null), []);
  const startFromArtifact = useCallback((s: Omit<ChatSeed, "n">) => {
    setChat(null);
    setSeed({ ...s, n: ++seedCount.current });
    setView("chat");
  }, []);
  // T-161: a finished job's CI failure goes to a new chat in the job's folder.
  useEffect(() => {
    const onStart = (ev: Event) => {
      const { text, folder } = (ev as CustomEvent<StartChatRequest>).detail;
      startFromArtifact({ text, mode: null, folder });
    };
    window.addEventListener(START_CHAT_EVENT, onStart);
    return () => window.removeEventListener(START_CHAT_EVENT, onStart);
  }, [startFromArtifact]);
  // T-039: the new-chat picker's Local · API model, reported by ChatView.
  const [pickedLocal, setPickedLocal] = useState<LocalModel | null>(null);
  // T-046: live chat context card state reported by ChatView.
  const [chatContext, setChatContext] = useState<ChatContextPanelState | null>(null);
  const [chatTasks, setChatTasks] = useState<PlanTask[] | null>(null);
  // A new chat (T-011) starts in the folder of the chat the owner was last in.
  const [lastFolder, setLastFolder] = useState<string | null>(null);
  // /clear emptied the open chat: show an empty chat instead of the home overview (T-089).
  const [cleared, setCleared] = useState(false);
  useEffect(() => {
    if (chat || view !== "chat") setCleared(false);
  }, [chat, view]);
  const [runningJobsCount, setRunningJobsCount] = useState(0);
  const [waitingJobsCount, setWaitingJobsCount] = useState(0);
  const [jobs, setJobs] = useState<Job[]>([]);
  const [jobFocus, setJobFocus] = useState<JobFocusRequest | null>(null);
  const jobFocusSeq = useRef(0);
  // Saved rosters and known project folders for StartJobDialog, loaded for Chat & Jobs.
  // The first team is the default one.
  const [teams, setTeams] = useState<RosterPreset[] | undefined>(undefined);
  const rosters = useMemo(() => teams?.map(rosterToOption), [teams]);
  // T-144: whether chats use a team, the one picked for the next new chat (null: the default), and
  // the model that leads, reported by ChatView.
  const [teamInChats, setTeamInChats] = useState(true);
  const [newTeam, setNewTeam] = useState<string | null>(null);
  const [chatLead, setChatLead] = useState<ChatLead | null>(null);
  const turnOnTeam = () => {
    setTeamInChats(true);
    settingsApi
      .getSettings()
      .then((s) => settingsApi.saveSettings({ ...s, subagents: { ...s.subagents, enabled: true } }))
      .catch(() => setTeamInChats(false));
  };
  const [projectFolders, setProjectFolders] = useState<string[]>([]);
  // The saved theme choice (T-030): applied to <html> and, for a custom theme, its background.
  const [appearance, setAppearance] = useState<
    Pick<AppSettings, "theme" | "customThemes" | "activeCustomTheme" | "text">
  >({
    theme: "dark",
    customThemes: [],
    activeCustomTheme: null,
    text: DEFAULT_TEXT,
  });
  const [limitConfig, setLimitConfig] = useState<JobLimitConfig>({
    costLimitUsd: null,
    tokenLimit: null,
  });

  // The core starts with its own model options: hand it the saved ones once, whatever is on screen.
  useFileDropGuard();
  useEffect(() => {
    syncModelOptions();
    void syncLiveRuns();
  }, []);

  // A chat in its own worktree (T-101) counts as its repo: New chat must never start inside
  // another chat's worktree.
  const worktrees = useWorktrees();
  useEffect(() => {
    if (chat?.folder) setLastFolder(worktreeFor(worktrees, chat.folder)?.repo ?? chat.folder);
  }, [chat, worktrees]);

  // Shows a job on the Jobs screen; `startedJob` lets it appear before the core lists it.
  function openJob(jobId: string, startedJob?: Job, taskId?: string) {
    setJobFocus({ id: jobId, seq: ++jobFocusSeq.current, job: startedJob, focus: true, taskId });
    setView("jobs");
  }

  // What waits for the owner (T-090): the "Needs you" screen, the sidebar count and the chats marked Blocked.
  const needsYou = useNeedsYou();
  const approvals = useApprovals();
  const blockedChats = useMemo(
    () => blockedChatIds(jobs, approvals.pending, needsYou.items),
    [jobs, approvals.pending, needsYou.items],
  );

  // Jobs that ended while the owner was in another window, for Home (T-165); the Jobs tab shows them too.
  const { awayJobs, clearAwayJobs } = useAwayJobs(jobs);
  useEffect(() => {
    if (view !== "jobs") return;
    clearAwayJobs();
    return clearAwayJobs;
  }, [view, clearAwayJobs]);

  // Jumps to the chat, job or task a "Needs you" row or a clicked toast is about.
  function openTarget(target: NotifyTarget) {
    if (target.kind === "job") openJob(target.jobId);
    else if (target.kind === "task") openJob(target.jobId, undefined, target.taskId);
    else {
      setView("chat");
      const wanted = target.chatId;
      if (!wanted) return;
      chatsApi
        .listChats()
        .then((index) => {
          const all = [...index.loose, ...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats))];
          const found = all.find((c) => c.id === wanted);
          if (found) setChat(found);
        })
        .catch(() => {});
    }
  }
  const openTargetRef = useRef(openTarget);
  openTargetRef.current = openTarget;

  // A clicked toast brings the window up (the core does that) and names what to open.
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    needsYouApi
      .onNotifyOpen((target) => openTargetRef.current(target))
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // The open chat's title is a copy: follow a rename, or the name its model just gave it (T-186).
  const openChatRef = useRef(chat);
  openChatRef.current = chat;
  useEffect(() => {
    const off = chatsApi
      .onChatsChanged(() => {
        const open = openChatRef.current;
        if (!open) return;
        const key = chatKey(open);
        void chatsApi
          .chatTitle(open.tool, open.id)
          .then((title) => {
            if (title) setChat((cur) => (cur && chatKey(cur) === key && cur.title !== title ? { ...cur, title } : cur));
          })
          .catch(() => {});
      })
      .catch(() => null);
    return () => void off.then((f) => f?.());
  }, []);

  // The open chat moved to another branch's folder (T-228), by the owner or by its own agent during a
  // reply. The worktree list first: without it the new folder would show as a project of its own.
  const movedTo = useRef(new Map<string, string>());
  useEffect(() => {
    const off = chatsApi
      .onChatMoved((moved) => {
        movedTo.current.set(chatKey(moved), moved.folder);
        void refreshWorktrees().then(() =>
          setChat((cur) => (cur && chatKey(cur) === chatKey(moved) ? { ...cur, folder: moved.folder } : cur)),
        );
      })
      .catch(() => null);
    return () => void off.then((f) => f?.());
  }, []);

  // A chat opened from a list read before it moved still has its old folder.
  useEffect(() => {
    const folder = chat && movedTo.current.get(chatKey(chat));
    if (folder && folder !== chat.folder) setChat({ ...chat, folder });
  }, [chat]);

  // The newest job started from the open chat, for the panel's Team row (T-084).
  const chatJob = chat
    ? jobs.reduce<Job | undefined>(
        (best, j) =>
          j.chatId === chat.id && (!best || toTimestampMs(j.createdAt) >= toTimestampMs(best.createdAt)) ? j : best,
        undefined,
      )
    : undefined;

  // Shows an agent's live log as a tab of the artifacts panel (T-084).
  function openAgentLog(job: Job, agent: Job["agents"][number]) {
    openArtifact({ kind: "agentlog", root: job.repoPath, jobId: job.id, agentId: agent.id, title: agent.model });
  }

  // The model menu's "Add key" and the usage dial's "Open Usage page" (T-089) ask App to navigate.
  useEffect(() => {
    const onSettings = (e: Event) => {
      const section = (e as CustomEvent<string>).detail as SettingsSection;
      if (typeof section === "string") setSettingsSection(section);
    };
    const onView = (e: Event) => {
      const v = (e as CustomEvent<string>).detail;
      if (v === "usage") setView("usage");
    };
    window.addEventListener("hub:open-settings", onSettings);
    window.addEventListener("hub:open-view", onView);
    return () => {
      window.removeEventListener("hub:open-settings", onSettings);
      window.removeEventListener("hub:open-view", onView);
    };
  }, []);

  // Shortcuts shown in the sidebar: Ctrl+N new chat, Ctrl+, settings.
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (!e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) return;
      if (e.key === "n" || e.key === "N") {
        e.preventDefault();
        setCleared(false);
        setChat(null);
        setView("chat");
      } else if (e.key === ",") {
        e.preventDefault();
        setSettingsSection((open) => open ?? "appearance");
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Theme on start; job limits again on each visit to Jobs and when Settings closes over it.
  const refreshSettings = view === "jobs" && settingsSection === null;
  useEffect(() => {
    let alive = true;
    settingsApi
      .getSettings()
      .then((s) => {
        if (!alive) return;
        setAppearance({
          theme: s.theme,
          customThemes: s.customThemes,
          activeCustomTheme: s.activeCustomTheme,
          text: s.text,
        });
        setLimitConfig({ costLimitUsd: s.costLimitUsd, tokenLimit: s.tokenLimit });
      })
      .catch(() => {
        /* defaults apply if settings cannot be read */
      });
    return () => {
      alive = false;
    };
  }, [refreshSettings]);

  const customTheme: CustomTheme | null =
    appearance.theme === "custom"
      ? (appearance.customThemes.find((t) => t.id === appearance.activeCustomTheme) ?? null)
      : null;
  useEffect(() => {
    applyTheme(appearance.theme, customTheme?.base);
  }, [appearance.theme, customTheme?.base]);
  // Text size, fonts, line spacing and chat width (T-089), as CSS variables on <html>.
  useEffect(() => {
    applyTextSettings(appearance.text);
  }, [appearance.text]);

  useEffect(() => {
    if (view !== "jobs" && view !== "chat") return;
    let alive = true;
    // The default team (set in the Roster tab) goes first: StartJobDialog and the Home panel
    // both start from the first entry. A missing or deleted id leaves the order unchanged.
    Promise.all([
      rosterApi.listRosters(),
      settingsApi.getSettings().then(
        (s) => s,
        () => null,
      ),
    ])
      .then(([list, settings]) => {
        if (!alive) return;
        const def = list.find((r) => r.id === settings?.defaultRosterId);
        setTeams(def ? [def, ...list.filter((r) => r !== def)] : list);
        // A team picked for the next chat may have been deleted in the Roster since.
        setNewTeam((id) => (id === NO_TEAM || list.some((r) => r.id === id) ? id : null));
        if (settings) setTeamInChats(settings.subagents.enabled);
      })
      .catch(() => alive && setTeams(undefined));
    chatsApi
      .listChats()
      .then((index) => alive && setProjectFolders(index.folders.map((f) => f.path)))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [view]);

  const chatPanel = useChatPanel(chat, view, closeTabs);
  const { panel, tool, below, chatFolder, hiddenSections, parkedBrowsers, mine, hostIds, drag } = chatPanel;
  const { topActiveId, belowActiveId, switchTop } = chatPanel;
  const [drawerWidth, setDrawerWidth] = useState(560);
  const cols =
    view === "chat"
      ? "grid-cols-[var(--sidebar-w)_minmax(0,1fr)_var(--panel-w)_auto]"
      : "grid-cols-[var(--sidebar-w)_minmax(0,1fr)]";
  // The chat keeps at least 380px beside a docked panel, whatever width the owner dragged it to.
  const panelColumn =
    panel.mode === "docked"
      ? `max(280px, min(${panel.width}px, calc(100vw - ${sidebarWidth + RAIL_WIDTH + 380}px)))`
      : "0px";
  const thisPcModel = pickedLocal && ON_THIS_PC.includes(pickedLocal.source) ? pickedLocal : null;
  return (
    <>
      <ThemeBackground theme={customTheme} sidebarWidth={sidebarWidth} />
      <div
        data-app-root
        className={`relative z-10 grid h-full grid-rows-1 bg-bg text-text ${cols}`}
        style={
          {
            "--sidebar-w": `${sidebarWidth}px`,
            "--panel-w": panelColumn,
          } as CSSProperties
        }
      >
        <Sidebar
          view={view}
          onView={setView}
          selected={chat}
          onSelect={(c) => {
            if (!c) setCleared(false);
            setNewTeam(null);
            setChat(c);
          }}
          onChatRemoved={(removed) => {
            // A deleted or archived chat's tabs close, its browsers with them (T-125).
            closeArtifactsOf(chatKey(removed));
            setChat((cur) => {
              if (!cur) return cur;
              if (cur.tool === removed.tool && cur.id === removed.id) return null;
              if (cur.thread && removed.thread && cur.thread === removed.thread) return null;
              return cur;
            });
          }}
          runningJobsCount={runningJobsCount}
          waitingJobsCount={waitingJobsCount}
          needsYouCount={needsYou.items.length}
          blockedChatIds={blockedChats}
          width={sidebarWidth}
          onWidth={setSidebarWidth}
          settingsOpen={settingsSection !== null}
          onOpenSettings={() => setSettingsSection("appearance")}
          readyUpdateVersion={updater.showBanner ? updater.snapshot.availableVersion : null}
          installingUpdate={updater.installing}
          onRestartToUpdate={() => void updater.requestInstall()}
          onDismissUpdate={updater.dismissBanner}
        />
        {/* Jobs stays mounted (hidden) so its logs, live listener and the sidebar's running
          count survive switching tabs; `contents` keeps it a direct grid cell when shown. */}
        <div className={view === "jobs" ? "contents" : "hidden"}>
          <JobsView
            jobRequest={jobFocus}
            rosters={rosters}
            projectFolders={projectFolders}
            limitConfig={limitConfig}
            onOpenSettings={() => setSettingsSection("limits")}
            onOpenWorkerSettings={() => setSettingsSection("workers")}
            onRunningCountChange={setRunningJobsCount}
            onWaitingCountChange={setWaitingJobsCount}
            onJobsChange={setJobs}
            visible={view === "jobs"}
          />
        </div>
        {chatPanel.jobsDrawer && (
          <Suspense fallback={null}>
            <ArtifactPanel width={drawerWidth} onWidth={setDrawerWidth} />
          </Suspense>
        )}
        {parkedBrowsers.length > 0 && (
          <div hidden>
            <Suspense fallback={null}>
              <ArtifactHost ids={parkedBrowsers} activeId={null} visible={false} />
            </Suspense>
          </div>
        )}
        {/* Strata's Load form, opened by the card's switch, by Send (T-041) or by a waiting
          subagent (T-141), in every view. */}
        <StrataLoadHost />
        {view === "chat" ? (
          <>
            <ChatView
              chat={chat}
              seed={seed}
              onSeedUsed={clearSeed}
              defaultFolder={lastFolder}
              onOpenChat={(c) => {
                if (c) setCleared(false);
                // The new chat being written got its id: its artifacts go with it (T-125). Only
                // then: opening another chat leaves the new chat's tabs where they are.
                if (c?.isNew && !chat) moveArtifacts(NEW_CHAT_KEY, chatKey(c));
                // A team is picked for one new chat; the next one starts from the default again.
                setNewTeam(null);
                setChat(c);
              }}
              blank={cleared}
              onCleared={() => setCleared(true)}
              jobs={jobs}
              rosters={rosters}
              projectFolders={projectFolders}
              onOpenJob={openJob}
              onPickedLocal={setPickedLocal}
              onChatContextChange={setChatContext}
              onTasksChange={setChatTasks}
              onLeadChange={setChatLead}
              newTeam={newTeam ?? teams?.[0]?.id ?? null}
              settingsVersion={settingsVersion}
              onChangeApprovalTimeout={() => {
                setSettingsFocus("approvalTimeout");
                setSettingsSection("workers");
              }}
              home={{ needsYou, blockedChatIds: blockedChats, awayJobs, onOpenTarget: openTarget, onOpenView: setView }}
              onJobStarted={(startedJob) => {
                setJobFocus({ id: startedJob.id, seq: ++jobFocusSeq.current, job: startedJob, focus: false });
              }}
            />
            {/* Stays mounted (hidden) while closed, so pages in its tabs keep running. */}
            <SidePanel
              mode={panel.mode}
              top={chatPanel.top}
              below={chatPanel.belowHalf}
              split={panel.split}
              onSplit={panel.setSplit}
              onSwitchTop={switchTop}
              onSwitchBelow={chatPanel.switchBelow}
              onSwap={panel.swap}
              onCloseBelow={panel.closeBelow}
              width={panel.width}
              onWidth={panel.setWidth}
              onHide={panel.hide}
              full={chatPanel.panelFull}
              onFull={setFullscreen}
              folder={chatFolder}
              drag={drag}
              panelRef={chatPanel.panelRef}
              status={
                chat && tool !== "overview" && below !== "overview" ? (
                  <PanelStatus
                    chat={chat}
                    context={chatContext}
                    tasks={chatTasks}
                    onOpenOverview={() => switchTop("overview")}
                  />
                ) : undefined
              }
              overview={
                <>
                  {chat && (
                    <ChatOverview
                      chat={chat}
                      hidden={hiddenSections}
                      context={chatContext && <ChatContextCard {...chatContext} />}
                      thisComputer={thisPcModel && <ThisComputerCard local={thisPcModel} named />}
                      spend={chatContext?.spend ?? null}
                      tasks={chatTasks}
                      teams={{
                        teams: teams ?? [],
                        chatsOn: teamInChats,
                        leadName: chatLead?.label ?? null,
                        onEdit: () => setView("roster"),
                      }}
                      job={chatJob}
                      onOpenJob={openJob}
                      onOpenAgent={openAgentLog}
                    />
                  )}
                  {!chat && thisPcModel && (
                    <PanelBox title="This computer" storageKey="hub.home.folded.computer">
                      <ThisComputerCard local={thisPcModel} compact />
                    </PanelBox>
                  )}
                  {!chat && (
                    <HomeSidePanel
                      team={{
                        teams: teams ?? [],
                        defaultId: teams?.[0]?.id ?? null,
                        picked: newTeam ?? teams?.[0]?.id ?? NO_TEAM,
                        chatsOn: teamInChats,
                        lead: chatLead,
                        onPick: setNewTeam,
                        onTurnOn: turnOnTeam,
                        onEdit: () => setView("roster"),
                      }}
                    />
                  )}
                </>
              }
            >
              {hostIds.length > 0 && (
                <Suspense fallback={null}>
                  <ArtifactHost
                    ids={hostIds}
                    activeId={topActiveId}
                    belowActiveId={belowActiveId}
                    visible={panel.mode !== null && (topActiveId !== null || belowActiveId !== null)}
                    grid
                  />
                </Suspense>
              )}
            </SidePanel>
            <PanelRail
              chat={chat}
              contextPct={
                chat && chatContext && chatContext.info.windowTokens > 0
                  ? Math.min(100, (chatContext.info.usedTokens / chatContext.info.windowTokens) * 100)
                  : null
              }
              agentPage={mine.some((a) => a.unseen && a.spec.kind === "browser")}
              shown={panel.mode ? (below ? [tool, below] : [tool]) : []}
              onTool={chatPanel.pressTool}
              onDragTool={chatPanel.startDrag}
              onToggle={panel.toggle}
              onOpenPhoneSettings={() => setSettingsSection("phones")}
            />
            {drag &&
              createPortal(
                <div
                  aria-hidden="true"
                  style={{ left: drag.x + 10, top: drag.y + 10 }}
                  className="pointer-events-none fixed z-50 flex items-center gap-2 rounded-md border border-line-strong bg-surface-overlay px-3 py-1.5 text-xs font-medium text-text shadow-overlay"
                >
                  <Icon name={toolInfo(drag.tool).icon} size={14} />
                  <span>{toolInfo(drag.tool).label}</span>
                </div>,
                document.body,
              )}
          </>
        ) : view === "jobs" ? null : view === "needsyou" ? (
          <NeedsYouView
            items={needsYou.items}
            loading={needsYou.loading}
            error={needsYou.error}
            onOpen={openTarget}
            onOpenWorkerSettings={() => setSettingsSection("workers")}
          />
        ) : view === "roster" ? (
          <RosterView />
        ) : view === "extensions" ? (
          <ExtensionsView />
        ) : view === "explore" ? (
          <ExploreView onStart={startFromArtifact} />
        ) : view === "claude-artifacts" ? (
          <ClaudeArtifactsView onStart={startFromArtifact} />
        ) : view === "gemini" ? (
          <GeminiWebView onStart={startFromArtifact} />
        ) : (
          <UsageView />
        )}
        {settingsSection && (
          <SettingsView
            onAppearanceChange={(s) =>
              setAppearance({
                theme: s.theme,
                customThemes: s.customThemes,
                activeCustomTheme: s.activeCustomTheme,
                text: s.text,
              })
            }
            initialSection={settingsSection}
            initialFocus={settingsFocus}
            updater={updater}
            onClose={() => {
              setSettingsSection(null);
              setSettingsFocus(undefined);
              setSettingsVersion((v) => v + 1);
            }}
          />
        )}
        {/* "Ask every time" requests (T-065): a modal for the chat in view, else a docked card. */}
        <ApprovalHost
          chatInView={view === "chat" && settingsSection === null ? (chat?.id ?? null) : null}
          newChatShowing={view === "chat" && !chat && settingsSection === null}
          jobs={jobs}
        />
        {/* Ctrl+K: search chat titles and messages (T-089). */}
        <ChatSearchHost
          onOpenChat={(c) => {
            setChat(c);
            setView("chat");
          }}
        />
        {closeDialog}
        <UpdateDialog updater={updater} />
      </div>
    </>
  );
}
