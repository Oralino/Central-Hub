import { lazy, Suspense, useEffect, useRef, useState, type CSSProperties } from "react";
import Sidebar, { type View } from "./components/Sidebar";
import { useSidebarWidth } from "./components/SidebarResizer";
import ChatView from "./components/ChatView";
import ContextPanel from "./components/ContextPanel";
import { ON_THIS_PC, ThisComputerCard, type LocalModel } from "./components/ThisComputerCard";
import { ChatPanelRows } from "./components/ChatPanelRows";
import { ChatContextCard, type ChatContextPanelState } from "./components/ChatContextCard";
import { StrataLoadHost } from "./strata/StrataLoadHost";
import { HomeSidePanel } from "./home/HomeSidePanel";
import ExtensionsView from "./extensions/ExtensionsView";
import JobsView, { type JobFocusRequest, type JobLimitConfig } from "./jobs/JobsView";
import type { Job } from "./jobs/api";
import { toTimestampMs } from "./lib/time";
import type { RosterPresetOption } from "./jobs/StartJobDialog";
import { api as rosterApi } from "./roster/client";
import { isOrchestratorAgent, type RosterPreset } from "./roster/api";
import { api as chatsApi } from "./chats/client";
import RosterView from "./roster/RosterView";
import UsageView from "./usage/UsageView";
import SettingsView, { type SettingsFocus, type SettingsSection } from "./settings/SettingsView";
import { api as settingsApi } from "./settings/client";
import { applyTheme } from "./theme";
import ThemeBackground from "./components/ThemeBackground";
import type { AppSettings, CustomTheme } from "./settings/api";
import type { ChatSummary, PlanTask } from "./chats/api";
import { useUpdater } from "./updater/useUpdater";
import { ConfirmDialog } from "./ui";
import { useBrowserOpenRequests } from "./artifacts/browserEvents";
import { openArtifact, useArtifacts } from "./artifacts/store";
import { useArtifactsWidth } from "./artifacts/useArtifactsWidth";

// The artifacts panel (T-064) and everything it shows load only once an artifact opens.
const ArtifactPanel = lazy(() => import("./artifacts/ArtifactPanel"));
import { ApprovalHost } from "./approvals/ApprovalHost";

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

// App shell from DESIGN.md "Layout": sidebar (240px, resizable 200 to 420, T-022) | main | context panel.
// The context panel hides below 1200px window width and on non-chat views.
export default function App() {
  const [view, setView] = useState<View>("chat");
  const [sidebarWidth, setSidebarWidth] = useSidebarWidth();
  const updater = useUpdater();
  // Settings is a pop-up over the current view (T-027); null when closed.
  const [settingsSection, setSettingsSection] = useState<SettingsSection | null>(null);
  // A control Settings scrolls to and focuses when opened from elsewhere (T-065).
  const [settingsFocus, setSettingsFocus] = useState<SettingsFocus | undefined>(undefined);
  const [settingsVersion, setSettingsVersion] = useState(0);
  // The imported chat open in the chat view (T-009); null is a new hub chat.
  const [chat, setChat] = useState<ChatSummary | null>(null);
  // T-039: the new-chat picker's Local · API model, reported by ChatView.
  const [pickedLocal, setPickedLocal] = useState<LocalModel | null>(null);
  // T-046: live chat context card state reported by ChatView.
  const [chatContext, setChatContext] = useState<ChatContextPanelState | null>(null);
  const [chatTasks, setChatTasks] = useState<PlanTask[] | null>(null);
  // A new chat (T-011) starts in the folder of the chat the owner was last in.
  const [lastFolder, setLastFolder] = useState<string | null>(null);
  const [runningJobsCount, setRunningJobsCount] = useState(0);
  const [jobs, setJobs] = useState<Job[]>([]);
  const [jobFocus, setJobFocus] = useState<JobFocusRequest | null>(null);
  const jobFocusSeq = useRef(0);
  // Saved rosters and known project folders for StartJobDialog, loaded for Chat & Jobs.
  const [rosters, setRosters] = useState<RosterPresetOption[] | undefined>(undefined);
  const [projectFolders, setProjectFolders] = useState<string[]>([]);
  // The saved theme choice (T-030): applied to <html> and, for a custom theme, its background.
  const [appearance, setAppearance] = useState<Pick<AppSettings, "theme" | "customThemes" | "activeCustomTheme">>({
    theme: "dark",
    customThemes: [],
    activeCustomTheme: null,
  });
  const [limitConfig, setLimitConfig] = useState<JobLimitConfig>({
    costLimitUsd: null,
    tokenLimit: null,
  });

  useEffect(() => {
    if (chat?.folder) setLastFolder(chat.folder);
  }, [chat]);

  // Shows a job on the Jobs screen; `startedJob` lets it appear before the core lists it.
  function openJob(jobId: string, startedJob?: Job) {
    setJobFocus({ id: jobId, seq: ++jobFocusSeq.current, job: startedJob, focus: true });
    setView("jobs");
  }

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

  // Shortcuts shown in the sidebar: Ctrl+N new chat, Ctrl+, settings.
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (!e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) return;
      if (e.key === "n" || e.key === "N") {
        e.preventDefault();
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
        setAppearance({ theme: s.theme, customThemes: s.customThemes, activeCustomTheme: s.activeCustomTheme });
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

  useEffect(() => {
    if (view !== "jobs" && view !== "chat") return;
    let alive = true;
    rosterApi
      .listRosters()
      .then((list) => alive && setRosters(list.map(rosterToOption)))
      .catch(() => alive && setRosters(undefined));
    chatsApi
      .listChats()
      .then((index) => alive && setProjectFolders(index.folders.map((f) => f.path)))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [view]);

  // Open artifacts take the context panel's place in Chat; in Jobs, whose screen is already
  // two columns wide, they open as a drawer over the job's right side (T-064).
  const artifacts = useArtifacts();
  useBrowserOpenRequests();
  const [artifactsWidth, setArtifactsWidth] = useArtifactsWidth();
  const hasArtifacts = artifacts.open.length > 0;
  const showArtifacts = hasArtifacts && view === "chat";
  // One panel for every screen, so switching screens never unmounts it (unsaved edits and
  // running terminal commands live in it); screens without it just hide it.
  const cols = showArtifacts
    ? "grid-cols-[var(--sidebar-w)_minmax(0,1fr)_var(--artifacts-w)]"
    : view === "chat"
      ? "grid-cols-[var(--sidebar-w)_minmax(0,1fr)] min-[1200px]:grid-cols-[var(--sidebar-w)_minmax(0,1fr)_300px]"
      : "grid-cols-[var(--sidebar-w)_minmax(0,1fr)]";
  // The model the "This computer" card is about (T-039, T-046): ChatView reports the active
  // or pending-switch Local · API model for both open chats and new chats.
  const thisPcModel = pickedLocal && ON_THIS_PC.includes(pickedLocal.source) ? pickedLocal : null;
  return (
    <>
      <ThemeBackground theme={customTheme} sidebarWidth={sidebarWidth} />
      <div
        data-app-root
        className={`relative z-10 grid h-full grid-rows-1 bg-bg text-text ${cols}`}
        style={{ "--sidebar-w": `${sidebarWidth}px`, "--artifacts-w": `${artifactsWidth}px` } as CSSProperties}
      >
        <Sidebar
          view={view}
          onView={setView}
          selected={chat}
          onSelect={setChat}
          onChatRemoved={(removed) => {
            setChat((cur) => {
              if (!cur) return cur;
              if (cur.tool === removed.tool && cur.id === removed.id) return null;
              if (cur.thread && removed.thread && cur.thread === removed.thread) return null;
              return cur;
            });
          }}
          runningJobsCount={runningJobsCount}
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
            onRunningCountChange={setRunningJobsCount}
            onJobsChange={setJobs}
            visible={view === "jobs"}
          />
        </div>
        {hasArtifacts && (
          <Suspense fallback={null}>
            <ArtifactPanel
              width={artifactsWidth}
              onWidth={setArtifactsWidth}
              overlay={view === "jobs"}
              hidden={view !== "chat" && view !== "jobs"}
            />
          </Suspense>
        )}
        {view === "chat" ? (
          <>
            <ChatView
              chat={chat}
              defaultFolder={lastFolder}
              onOpenChat={setChat}
              jobs={jobs}
              rosters={rosters}
              projectFolders={projectFolders}
              onOpenJob={openJob}
              onPickedLocal={setPickedLocal}
              onChatContextChange={setChatContext}
              onTasksChange={setChatTasks}
              settingsVersion={settingsVersion}
              onChangeApprovalTimeout={() => {
                setSettingsFocus("approvalTimeout");
                setSettingsSection("workers");
              }}
              onJobStarted={(startedJob) => {
                setJobFocus({ id: startedJob.id, seq: ++jobFocusSeq.current, job: startedJob, focus: false });
              }}
            />
            {/* Strata's Load form, opened by the card's switch or by Send (T-041). */}
            <StrataLoadHost />
            {!showArtifacts && (
              <ContextPanel>
                {/* Disclosure rows sit close together (T-053); Home's sections keep the panel's gap. */}
                <div className="flex flex-col gap-2 empty:hidden">
                  {thisPcModel && <ThisComputerCard local={thisPcModel} />}
                  {chat && chatContext && <ChatContextCard {...chatContext} />}
                  {chat && (
                    <ChatPanelRows
                      chat={chat}
                      tasks={chatTasks}
                      job={chatJob}
                      onOpenJob={openJob}
                      onOpenAgent={openAgentLog}
                    />
                  )}
                </div>
                {!chat && (
                  <HomeSidePanel
                    jobs={jobs}
                    team={rosters?.[0]}
                    onOpenJob={openJob}
                    onEditTeam={() => setView("roster")}
                  />
                )}
              </ContextPanel>
            )}
          </>
        ) : view === "jobs" ? null : view === "roster" ? (
          <RosterView />
        ) : view === "extensions" ? (
          <ExtensionsView />
        ) : (
          <UsageView />
        )}
        {settingsSection && (
          <SettingsView
            onAppearanceChange={(s) =>
              setAppearance({ theme: s.theme, customThemes: s.customThemes, activeCustomTheme: s.activeCustomTheme })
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
          chatInView={view === "chat" && chat?.tool === "claudeCode" && settingsSection === null ? chat.id : null}
          jobs={jobs}
        />
        <ConfirmDialog
          open={updater.confirmWork !== null}
          title={`Restart to install Central Hub v${updater.snapshot.availableVersion ?? ""}?`}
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
