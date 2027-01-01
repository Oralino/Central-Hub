// The desktop's own screens inside the phone shell (T-189): chats, jobs, usage, roster, extensions,
// memory and settings. They talk to the PC through the same `api.ts` files, so what is added there is on the
// phone too; phone.css adapts their size and layout. Loaded by PhoneApp when first opened.
import { lazy, Suspense, useCallback, useMemo, useRef, useState } from "react";
import { rosterToOption } from "../app/rosterOption";
import { chatKey, type ChatIndex, type ChatSummary } from "../chats/api";
import ChatView from "../components/ChatView";
import ExtensionsView from "../extensions/ExtensionsView";
import type { Job } from "../jobs/api";
import JobsView from "../jobs/JobsView";
import type { NeedsYouItem } from "../needsyou/api";
import type { RosterPreset } from "../roster/api";
import RosterView from "../roster/RosterView";
import type { AppSettings } from "../settings/api";
import SettingsView, { type SettingsSection } from "../settings/SettingsView";
import { StrataLoadHost } from "../strata/StrataLoadHost";
import { Spinner } from "../ui";
import { useUpdater } from "../updater/useUpdater";
import { MemorySection } from "../usage/MemorySection";
import UsageView from "../usage/UsageView";
import { allChats } from "./ChatsScreen";
import { chatHref, jobHref, type Route } from "./routes";
import { OpenInTools } from "./toolsChoice";

// Its own chunk, so the chat stays light.
const ToolsScreen = lazy(() => import("./ToolsScreen"));

const go = (hash: string) => {
  window.location.hash = hash;
};

type Props = {
  route: Route;
  index: ChatIndex | null;
  jobs: Job[];
  needsItems: NeedsYouItem[];
  waitingIds: ReadonlySet<string>;
  teams: RosterPreset[];
  settings: AppSettings | null;
};

export default function DeskScreen(props: Props) {
  const { route } = props;
  // The chat a new one turned into: it isn't in the index until its first reply ends. Kept here, so its
  // tools screen finds it too.
  const [started, setStarted] = useState<ChatSummary | null>(null);
  switch (route.screen) {
    case "chat":
    case "new-chat":
      return <Chat {...props} started={started} onStarted={setStarted} />;
    case "tools":
      return <Tools {...props} started={started} />;
    case "jobs":
    case "job":
      return <Jobs {...props} />;
    case "usage":
      return <UsageView />;
    case "roster":
      return <RosterView />;
    case "extensions":
      return <ExtensionsView />;
    case "computer":
      return (
        <div className="@container flex flex-col gap-7">
          <MemorySection />
        </div>
      );
    case "settings":
      return <Settings section={route.section} />;
    default:
      return null;
  }
}

/** One chat, or the new-chat box. A new chat gets its address as soon as its tool names it. */
function Chat({
  route,
  index,
  jobs,
  needsItems,
  waitingIds,
  teams,
  started,
  onStarted,
}: Props & { started: ChatSummary | null; onStarted: (chat: ChatSummary | null) => void }) {
  const listed =
    route.screen === "chat" ? allChats(index).find((c) => c.tool === route.tool && c.id === route.id) : null;
  const known = route.screen === "chat" && started?.tool === route.tool && started.id === route.id ? started : null;
  // Kept while the list reloads, so the open chat doesn't blink.
  const last = useRef<ChatSummary | null>(null);
  const kept = route.screen === "chat" && last.current?.id === route.id ? last.current : null;
  const chat = known?.isNew && !listed ? known : (listed ?? known ?? kept);
  last.current = chat;
  const rosters = useMemo(() => teams.map(rosterToOption), [teams]);
  const folders = useMemo(() => index?.folders.map((f) => f.path) ?? [], [index]);

  const open = useCallback(
    (next: ChatSummary | null) => {
      onStarted(next);
      const hash = next ? chatHref(next) : "#/new-chat";
      if (window.location.hash === hash) return;
      // The new-chat screen is replaced, so Back goes to the list and not to an empty box.
      window.location.replace(hash);
    },
    [onStarted],
  );

  if (route.screen === "chat" && !chat)
    return (
      <div className="flex flex-1 items-center justify-center gap-2 text-sm text-text-muted">
        {index ? "This chat isn't on your PC any more." : <Spinner />}
      </div>
    );

  return (
    <>
      <StrataLoadHost />
      <OpenInTools chat={chat} />
      <ChatView
        chat={chat}
        defaultFolder={null}
        onOpenChat={open}
        blank="new"
        jobs={jobs}
        rosters={rosters}
        projectFolders={folders}
        onOpenJob={(id) => go(jobHref(id))}
        newTeam={teams[0]?.id ?? null}
        onChangeApprovalTimeout={() => go("#/settings/workers")}
        home={{
          needsYou: { items: needsItems, loading: false, error: null },
          blockedChatIds: waitingIds,
          awayJobs: [],
          onOpenTarget: (t) => go(t.kind === "chat" ? "#/needs" : jobHref(t.jobId)),
          onOpenView: (view) => go(view === "needsyou" ? "#/needs" : `#/${view}`),
        }}
      />
    </>
  );
}

/** A chat's tools screen, once the chat is found in the list. */
function Tools({ route, index, jobs, teams, settings, started }: Props & { started: ChatSummary | null }) {
  const chat =
    route.screen === "tools"
      ? [...allChats(index), ...(started ? [started] : [])].find((c) => c.tool === route.tool && c.id === route.id)
      : null;
  if (!chat)
    return (
      <div className="flex flex-1 items-center justify-center text-sm text-text-muted">
        {index ? "This chat isn't on your PC any more." : <Spinner />}
      </div>
    );
  return (
    <Suspense fallback={<Spinner />}>
      <ToolsScreen
        key={chatKey(chat)}
        chat={chat}
        jobs={jobs}
        teams={teams}
        teamInChats={settings?.subagents.enabled ?? true}
      />
    </Suspense>
  );
}

function Jobs({ route, index, teams, settings }: Props) {
  const jobId = route.screen === "job" ? route.jobId : null;
  const taskId = route.screen === "job" ? route.taskId : null;
  const request = useMemo(() => (jobId ? { id: jobId, seq: 1, taskId: taskId ?? undefined } : null), [jobId, taskId]);
  const rosters = useMemo(() => teams.map(rosterToOption), [teams]);
  return (
    <JobsView
      key={jobId ?? "list"}
      jobRequest={request}
      rosters={rosters}
      projectFolders={index?.folders.map((f) => f.path) ?? []}
      limitConfig={settings ? { costLimitUsd: settings.costLimitUsd, tokenLimit: settings.tokenLimit } : undefined}
      onOpenSettings={() => go("#/settings/limits")}
      onOpenWorkerSettings={() => go("#/settings/workers")}
    />
  );
}

function Settings({ section }: { section: string | null }) {
  const updater = useUpdater();
  return (
    <SettingsView
      initialSection={(section as SettingsSection | null) ?? "general"}
      updater={updater}
      hidden={["phones"]}
      onClose={() => window.history.back()}
    />
  );
}
