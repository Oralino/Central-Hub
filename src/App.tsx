import { useEffect, useState } from "react";
import Sidebar, { type View } from "./components/Sidebar";
import ChatView from "./components/ChatView";
import ContextPanel from "./components/ContextPanel";
import ExtensionsView from "./extensions/ExtensionsView";
import JobsView, { type JobLimitConfig } from "./jobs/JobsView";
import RosterView from "./roster/RosterView";
import UsageView from "./usage/UsageView";
import SettingsView from "./settings/SettingsView";
import { api as settingsApi } from "./settings/client";
import { applyTheme } from "./theme";
import type { ChatSummary } from "./chats/api";

// App shell from DESIGN.md "Layout": sidebar 240px | main | context panel 260px.
// The context panel hides below 1200px window width and on non-chat views.
export default function App() {
  const [view, setView] = useState<View>("chat");
  // The imported chat open in the chat view (T-009); null is a new hub chat.
  const [chat, setChat] = useState<ChatSummary | null>(null);
  // A new chat (T-011) starts in the folder of the chat the owner was last in.
  const [lastFolder, setLastFolder] = useState<string | null>(null);
  const [runningJobsCount, setRunningJobsCount] = useState(0);
  const [limitConfig, setLimitConfig] = useState<JobLimitConfig>({
    costLimitUsd: null,
    tokenLimit: null,
  });

  useEffect(() => {
    if (chat?.folder) setLastFolder(chat.folder);
  }, [chat]);

  useEffect(() => {
    let alive = true;
    settingsApi
      .getSettings()
      .then((s) => {
        if (!alive) return;
        applyTheme(s.theme);
        setLimitConfig({ costLimitUsd: s.costLimitUsd, tokenLimit: s.tokenLimit });
      })
      .catch(() => {
        /* defaults apply if settings cannot be read */
      });
    return () => {
      alive = false;
    };
  }, [view]);

  const cols =
    view === "chat"
      ? "grid-cols-[240px_minmax(0,1fr)] min-[1200px]:grid-cols-[240px_minmax(0,1fr)_260px]"
      : "grid-cols-[240px_minmax(0,1fr)]";
  return (
    <div className={`grid h-full grid-rows-1 ${cols}`}>
      <Sidebar
        view={view}
        onView={setView}
        selected={chat}
        onSelect={setChat}
        runningJobsCount={runningJobsCount}
      />
      {view === "chat" ? (
        <>
          <ChatView chat={chat} defaultFolder={lastFolder} onOpenChat={setChat} />
          <ContextPanel />
        </>
      ) : view === "jobs" ? (
        <JobsView
          limitConfig={limitConfig}
          onOpenSettings={() => setView("settings")}
          onRunningCountChange={setRunningJobsCount}
        />
      ) : view === "roster" ? (
        <RosterView />
      ) : view === "extensions" ? (
        <ExtensionsView />
      ) : view === "usage" ? (
        <UsageView />
      ) : (
        <SettingsView onThemeChange={applyTheme} />
      )}
    </div>
  );
}
