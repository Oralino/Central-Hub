import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { createPortal } from "react-dom";
import Sidebar, { type View } from "./components/Sidebar";
import { syncModelOptions } from "./chats/modelOptions";
import { useSidebarWidth } from "./components/SidebarResizer";
import ChatView, { type ChatLead } from "./components/ChatView";
import { NEW_CHAT_KEY, useFrontTabs, usePanel, useRailDrag } from "./components/usePanel";
import { PanelRail } from "./components/PanelRail";
import { PanelStatus } from "./components/PanelStatus";
import { FIXED_TABS, fixedSpec, toolForKey, toolInfo, toolOf, type PanelTool } from "./components/panelTools";
import { SidePanel, type SidePanelHalf } from "./components/SidePanel";
import { ON_THIS_PC, ThisComputerCard, type LocalModel } from "./components/ThisComputerCard";
import { ChatOverview, OverviewMenu, useHiddenSections } from "./components/ChatOverview";
import { ChatContextCard, type ChatContextPanelState } from "./components/ChatContextCard";
import { StrataLoadHost } from "./strata/StrataLoadHost";
import { HomeSidePanel } from "./home/HomeSidePanel";
import { useAwayJobs } from "./home/useAwayJobs";
import ClaudeArtifactsView from "./claudeweb/ClaudeArtifactsView";
import ExploreView from "./claudeweb/ExploreView";
import { START_CHAT_EVENT, type ChatSeed, type StartChatRequest } from "./claudeweb/seed";
import ExtensionsView from "./extensions/ExtensionsView";
import JobsView, { type JobFocusRequest, type JobLimitConfig } from "./jobs/JobsView";
import { mockInitialView } from "./jobs/mockGate";
import type { Job } from "./jobs/api";
import { toTimestampMs } from "./lib/time";
import type { RosterPresetOption } from "./jobs/StartJobDialog";
import { api as rosterApi } from "./roster/client";
import { isOrchestratorAgent, type RosterPreset } from "./roster/api";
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
import { ConfirmDialog, Icon, PanelBox, RAIL_WIDTH, type TabItem } from "./ui";
import { useBrowserOpenRequests } from "./artifacts/browserEvents";
import {
  artifactId,
  closeArtifactsOf,
  JOBS_OWNER,
  markSeen,
  moveArtifacts,
  openArtifact,
  openBrowserTab,
  openTerminalTab,
  setActiveArtifact,
  setFrontOwner,
  setFullscreen,
  useArtifacts,
} from "./artifacts/store";
import { TerminalRunningDot } from "./artifacts/TerminalRunningDot";
import { useCloseArtifacts } from "./artifacts/useCloseArtifacts";
import { KIND_ICON } from "./artifacts/kinds";

// The artifact bodies (T-064) load only once an artifact opens: the Jobs drawer and the side panel's host.
const ArtifactPanel = lazy(() => import("./artifacts/ArtifactPanel"));
const ArtifactHost = lazy(() => import("./artifacts/ArtifactPanel").then((m) => ({ default: m.ArtifactHost })));
const ArtifactActions = lazy(() => import("./artifacts/ArtifactPanel").then((m) => ({ default: m.ArtifactActions })));
import { ApprovalHost } from "./approvals/ApprovalHost";
import { useWorktrees, worktreeFor } from "./chats/worktrees";
import { ChatSearchHost } from "./components/ChatSearch";
import { useApprovals } from "./approvals/store";

// Turns a saved roster into what the Start job dialog takes: the Assistant row becomes the
// orchestrator, and a worker row with count N becomes N workers with their own ids.
function rosterToOption(r: RosterPreset): RosterPresetOption {
  const lead = r.agents.find(isOrchestratorAgent);
  const workers = r.agents
    .filter((a) => !isOrchestratorAgent(a))
    .flatMap((a) =>
      Array.from({ length: Math.max(1, a.count || 1) }, (_, i) => ({
        id: a.count > 1 ? `${a.id}-${i + 1}` : a.id,
        role: a.count > 1 ? `${a.role} #${i + 1}` : a.role,
        provider: a.provider,
        model: a.model,
        effort: a.effort ?? undefined,
        harness: a.harness,
      })),
    );
  return {
    id: r.id,
    name: r.name,
    orchestratorProvider: lead?.provider,
    orchestratorModel: lead?.model,
    orchestratorEffort: lead?.effort ?? undefined,
    workers,
  };
}

// App shell from DESIGN.md "Layout": sidebar (240px, resizable 200 to 420, T-022) | main | on the chat
// screen the side panel and its rail (T-151). Below 1200px window width the panel slides over the chat.
/** Puts the keyboard in a terminal of the side panel; its code is a chunk of its own. */
const focusTerminal = (id: string) => void import("./terminal/sessions").then((s) => s.focusTerminal(id));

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

  // A file dropped anywhere but the message box must not load in place of the app: with the
  // window's own drop handling off (the message box takes drops itself), the webview would open it.
  // The core starts with its own model options: hand it the saved ones once, whatever is on screen.
  useEffect(() => {
    syncModelOptions();
  }, []);

  useEffect(() => {
    const root = document.documentElement;
    const hasFiles = (e: DragEvent) => !!e.dataTransfer && Array.from(e.dataTransfer.types).includes("Files");
    // While a file is dragged, frames (the PDF viewer, the HTML preview) let the drag through to the
    // page: a window listener never sees an event that happens over a frame.
    const enter = (e: DragEvent) => hasFiles(e) && root.classList.add("hub-file-drag");
    const over = (e: DragEvent) => hasFiles(e) && e.preventDefault();
    const end = () => root.classList.remove("hub-file-drag");
    const drop = (e: DragEvent) => {
      if (hasFiles(e)) e.preventDefault();
      end();
    };
    window.addEventListener("dragenter", enter);
    window.addEventListener("dragover", over);
    window.addEventListener("drop", drop);
    window.addEventListener("dragend", end);
    window.addEventListener("dragleave", (e) => !e.relatedTarget && end());
    return () => {
      window.removeEventListener("dragenter", enter);
      window.removeEventListener("dragover", over);
      window.removeEventListener("drop", drop);
      window.removeEventListener("dragend", end);
      end();
    };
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

  // The open chat's title is a copy: follow a rename, or the name its model just gave it (T-175).
  useEffect(() => {
    const off = chatsApi
      .onChatsChanged(() => {
        void chatsApi
          .listChats()
          .then((index) => {
            const all = [...index.loose, ...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats))];
            setChat((cur) => {
              const found = cur && all.find((c) => c.tool === cur.tool && c.id === cur.id);
              return cur && found && found.title !== cur.title ? { ...cur, title: found.title } : cur;
            });
          })
          .catch(() => {});
      })
      .catch(() => null);
    return () => void off.then((f) => f?.());
  }, []);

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

  // The side panel (T-151): one or two stacked tools, picked on the rail or from each half's header.
  // It stays as it is when the chat changes; only the tab in front belongs to each chat.
  const panelKey = chat ? chatKey(chat) : NEW_CHAT_KEY;
  const panel = usePanel();
  const panelRef = useRef<HTMLDivElement>(null);
  const [fronts, setFront] = useFrontTabs(panelKey);
  const [hiddenSections, toggleSection] = useHiddenSections();
  // Every artifact belongs to the chat it was opened in (T-125): code, changes, files, history,
  // terminals, browsers, task output and agent logs show in that chat's side panel only, even when
  // two chats share a folder. A chat's agent opens its browser in its own chat, whichever chat is in
  // front. Other chats' browsers stay mounted, hidden, so their pages keep running and their agents
  // can use them. Artifacts live in their own store; in Jobs they open as a drawer.
  const artifacts = useArtifacts();
  useBrowserOpenRequests();
  const chatFolder = chat?.folder ?? null;
  // What an artifact opened from here belongs to (the store reads it when no owner is given).
  const frontOwner = view === "jobs" ? JOBS_OWNER : panelKey;
  useLayoutEffect(() => setFrontOwner(frontOwner), [frontOwner]);
  const mine = artifacts.open.filter((a) => a.owner === panelKey);
  const hostIds = artifacts.open.filter((a) => a.owner === panelKey || a.spec.kind === "browser").map((a) => a.id);
  // Off the chat screen the side panel is gone: other chats' browsers wait in a hidden host
  // instead (in Jobs, the drawer holds Jobs' own).
  const parkedBrowsers =
    view === "chat"
      ? []
      : artifacts.open
          .filter((a) => a.spec.kind === "browser" && !(view === "jobs" && a.owner === JOBS_OWNER))
          .map((a) => a.id);

  const panelShown = view === "chat" && panel.mode !== null;
  const [drawerWidth, setDrawerWidth] = useState(560);

  // Opens one of a tool's items. A shell or a page starts only when the owner asks for one.
  const openIn = (t: PanelTool) => {
    if (t === "browser") openBrowserTab(chatFolder ?? "");
    else if (t === "terminal" && chatFolder) focusTerminal(openTerminalTab(chatFolder));
  };

  /** Builds the tabs, active artifact, handlers and header actions for one half of the side panel. */
  const buildHalf = (t: PanelTool) => {
    const ofTool = mine.filter((a) => toolOf(a.spec.kind) === t);
    const fixed = chatFolder
      ? (FIXED_TABS[t] ?? []).map((ft) => {
          const spec = fixedSpec(ft.kind, chatFolder);
          return { ...ft, spec, id: ofTool.find((a) => a.key === artifactId(spec))?.id ?? `open:${ft.kind}` };
        })
      : [];
    const others = ofTool.filter((a) => !fixed.some((ft) => ft.id === a.id));
    const wantedFront = fronts[t];
    // Overview is itself unless one of its logs was picked; a tool without a choice shows its first tab.
    const active = ofTool.some((a) => a.id === wantedFront)
      ? wantedFront!
      : t === "overview"
        ? null
        : ([...fixed, ...others].find((x) => ofTool.some((a) => a.id === x.id))?.id ?? null);
    const tabs: TabItem[] = [
      ...(t === "overview" ? [{ id: "overview", label: "Overview", icon: "list" as const, closable: false }] : []),
      ...fixed.map((ft) => ({ id: ft.id, label: ft.label, icon: KIND_ICON[ft.kind], closable: false })),
      ...others.map((a) => ({
        id: a.id,
        label: a.title,
        icon: a.spec.kind === "task" && a.spec.agent ? ("robot" as const) : KIND_ICON[a.spec.kind],
        marker: a.spec.kind === "terminal" && panelShown ? <TerminalRunningDot id={a.id} /> : undefined,
        title:
          a.spec.kind === "task" || a.spec.kind === "agentlog" || a.spec.kind === "subagent"
            ? a.spec.title
            : "path" in a.spec && a.spec.path
              ? a.spec.path
              : a.spec.root || undefined,
      })),
    ];
    const onActivate = (id: string) => {
      const missing = fixed.find((ft) => ft.id === id && id.startsWith("open:"));
      if (missing) openArtifact(missing.spec);
      else if (id === "new") openIn(t);
      else {
        setFront(t, id === "overview" ? undefined : id);
        if (id !== "overview") setActiveArtifact(id);
        // Arrow keys on the tabs keep the keyboard there.
        if (t === "terminal" && !document.activeElement?.matches("[role=tab]:focus-visible")) focusTerminal(id);
      }
    };
    const actions = active ? (
      <Suspense fallback={null}>
        <ArtifactActions activeId={active} />
      </Suspense>
    ) : t === "overview" && chat ? (
      <OverviewMenu hidden={hiddenSections} onToggle={toggleSection} />
    ) : undefined;
    const half: SidePanelHalf = {
      tool: t,
      tabs,
      active,
      onActivate,
      onClose: (id) => closeTabs([id]),
      onNew: t === "browser" || (t === "terminal" && chatFolder) ? () => openIn(t) : undefined,
      actions,
    };
    return {
      half,
      wantedFront,
      tabIds: tabs.map((tab) => tab.id).join("\n"),
      firstFixed: panelShown && chatFolder && !active ? (FIXED_TABS[t]?.[0]?.kind ?? null) : null,
    };
  };

  const { tool, below } = panel;
  const topBuilt = buildHalf(tool);
  const belowBuilt = below ? buildHalf(below) : null;

  // Closing the tab in front shows the one to its left: a commit opened from History goes back there.
  const tabOrder = useRef<Partial<Record<PanelTool, string[]>>>({});
  const topTabIds = topBuilt.tabIds;
  const topWantedFront = topBuilt.wantedFront;
  const belowTabIds = belowBuilt?.tabIds ?? "";
  const belowWantedFront = belowBuilt?.wantedFront;
  useEffect(() => {
    const sync = (t: PanelTool, idsJoined: string, wanted: string | undefined) => {
      const ids = idsJoined ? idsJoined.split("\n") : [];
      const prev = tabOrder.current[t] ?? [];
      if (wanted && !ids.includes(wanted)) {
        const left = prev[prev.indexOf(wanted) - 1];
        setFront(t, left === "overview" ? undefined : left);
      }
      tabOrder.current[t] = ids;
    };
    sync(tool, topTabIds, topWantedFront);
    if (below) sync(below, belowTabIds, belowWantedFront);
  }, [tool, topTabIds, topWantedFront, below, belowTabIds, belowWantedFront, setFront]);

  /** Prepares a tool before showing it: focuses Overview/unseen items and opens a first shell or page. */
  const prepareTool = (t: PanelTool) => {
    if (t === "overview") setFront("overview", undefined);
    // The page the rail's dot is about, rather than the one the owner looked at last.
    const news = mine.find((a) => a.unseen && toolOf(a.spec.kind) === t);
    if (news) setFront(t, news.id);
    const items = mine.filter((a) => toolOf(a.spec.kind) === t);
    if ((t === "browser" || t === "terminal") && !items.length) openIn(t);
    else if (t === "terminal") focusTerminal(items.some((a) => a.id === fronts[t]) ? fronts[t]! : items[0].id);
  };

  const switchTop = (t: PanelTool) => {
    prepareTool(t);
    panel.setTop(t);
  };
  const switchBelow = (t: PanelTool) => {
    prepareTool(t);
    panel.setBelow(t);
  };

  const { drag, startDrag, consumeDragClick } = useRailDrag({
    panelRef,
    panelShown,
    onOpenPanel: () => {
      if (!panelShown) panel.toggle();
    },
    onDrop: (t, zone) => {
      if (zone === "below") switchBelow(t);
      else switchTop(t);
    },
  });

  // The rail: pressing a shown tool removes it; pressing another replaces the top half.
  const pressTool = (t: PanelTool) => {
    if (consumeDragClick()) return;
    const removing = panelShown && (t === tool || t === below);
    if (!removing) prepareTool(t);
    panel.pressTool(t);
  };

  // Changes and Files show the chat's folder as soon as they are on screen, in whichever half.
  const topFirstFixed = topBuilt.firstFixed;
  const belowFirstFixed = belowBuilt?.firstFixed ?? null;
  useEffect(() => {
    if (topFirstFixed && chatFolder) openArtifact(fixedSpec(topFirstFixed, chatFolder));
    if (belowFirstFixed && chatFolder) openArtifact(fixedSpec(belowFirstFixed, chatFolder));
  }, [topFirstFixed, belowFirstFixed, chatFolder]);
  // The owner asked for an artifact (a file in a reply, Review, an agent's row): show it in its tool.
  const lastFocus = useRef(artifacts.focus);
  useEffect(() => {
    if (artifacts.focus === lastFocus.current) return;
    lastFocus.current = artifacts.focus;
    const wanted = artifacts.open.find((a) => a.id === artifacts.activeId);
    if (!wanted || view !== "chat" || wanted.owner !== panelKey) return;
    const t = toolOf(wanted.spec.kind);
    setFront(t, wanted.id);
    panel.show(t);
  }, [artifacts.focus, artifacts.open, artifacts.activeId, view, panelKey, panel, setFront]);
  // What the agent opened by itself stops being news once it is on screen.
  const topActiveId = topBuilt.half.active;
  const belowActiveId = belowBuilt?.half.active ?? null;
  useEffect(() => {
    if (panelShown && topActiveId) markSeen(topActiveId);
    if (panelShown && belowActiveId) markSeen(belowActiveId);
  }, [panelShown, topActiveId, belowActiveId, artifacts.open]);
  // Filling the window ends with the panel or the chat screen.
  const panelFull = panelShown && artifacts.fullscreen;
  useEffect(() => {
    if (view === "chat" && !panelShown) setFullscreen(false);
  }, [view, panelShown]);
  // Ctrl+Shift+A, D, F and B, Ctrl+` and Ctrl+\ (panelTools.ts).
  const pressRef = useRef({ pressTool, toggle: panel.toggle });
  pressRef.current = { pressTool, toggle: panel.toggle };
  useEffect(() => {
    if (view !== "chat") return;
    const onKey = (e: KeyboardEvent) => {
      const t = toolForKey(e);
      if (!t || e.repeat) return;
      e.preventDefault();
      if (t === "toggle") pressRef.current.toggle();
      else pressRef.current.pressTool(t);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [view]);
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
        {view === "jobs" && artifacts.open.some((a) => a.owner === JOBS_OWNER) && (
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
              top={topBuilt.half}
              below={belowBuilt?.half ?? null}
              split={panel.split}
              onSplit={panel.setSplit}
              onSwitchTop={switchTop}
              onSwitchBelow={switchBelow}
              onSwap={panel.swap}
              onCloseBelow={panel.closeBelow}
              width={panel.width}
              onWidth={panel.setWidth}
              onHide={panel.hide}
              full={panelFull}
              onFull={setFullscreen}
              folder={chatFolder}
              drag={drag}
              panelRef={panelRef}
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
              onTool={pressTool}
              onDragTool={startDrag}
              onToggle={panel.toggle}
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
        <ConfirmDialog
          open={updater.confirmWork !== null}
          title={`Restart to install Central v${updater.snapshot.availableVersion ?? ""}?`}
          tone="danger"
          cancelLabel="Keep working"
          confirmLabel="Restart to update"
          busy={updater.installing}
          onCancel={updater.cancelConfirm}
          onConfirm={() => void updater.confirmInstall()}
        >
          {updater.confirmWork && (
            <p>
              {[
                updater.confirmWork.runningJobs > 0
                  ? `${updater.confirmWork.runningJobs} build job${updater.confirmWork.runningJobs === 1 ? "" : "s"}`
                  : null,
                updater.confirmWork.activeChats > 0
                  ? `${updater.confirmWork.activeChats} chat${updater.confirmWork.activeChats === 1 ? "" : "s"}`
                  : null,
              ]
                .filter(Boolean)
                .join(" and ")}{" "}
              {updater.confirmWork.runningJobs + updater.confirmWork.activeChats === 1 ? "is" : "are"} still running.
              Restarting now will stop active work and launch the installer.
            </p>
          )}
        </ConfirmDialog>
      </div>
    </>
  );
}
