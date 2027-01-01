// Root shell for the Central phone web app (T-188). Manages hash routing, live data refresh
// across approvals/needs/jobs/chats, offline banner, bottom tabs and the 428 confirmation sheet.
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ApprovalRequest } from "../approvals/api";
import { api as approvalsApi } from "../approvals/client";
import type { ChatIndex } from "../chats/api";
import { api as chatsApi } from "../chats/client";
import { syncLiveRuns } from "../chats/liveRuns";
import type { Job } from "../jobs/api";
import { api as jobsApi } from "../jobs/client";
import type { NeedsYouItem } from "../needsyou/api";
import { api as needsYouApi } from "../needsyou/client";
import { blockedChatIds } from "../needsyou/display";
import type { RosterPreset } from "../roster/api";
import { api as rosterApi } from "../roster/client";
import type { AppSettings } from "../settings/api";
import { api as settingsApi } from "../settings/client";
import { applyTheme } from "../theme";
import { Button, Icon, Spinner, ToastProvider, type IconName } from "../ui";
import { allChats, ChatsScreen } from "./ChatsScreen";
import { ConfirmSheetHost } from "./ConfirmSheet";
import { HomeScreen } from "./HomeScreen";
import { InstallScreen } from "./InstallScreen";
import { MoreScreen } from "./MoreScreen";
import { NeedsScreen, partitionNeedsItems } from "./NeedsScreen";
import { PairScreen } from "./PairScreen";
import { isInstalledApp } from "./passkey";
import { PhoneScreen } from "./PhoneScreen";
import { chatHref, parentOf, readRoute, toolsHref, type PhoneTab, type Route } from "./routes";
import { useSession } from "./session";

// The desktop's own screens are loaded when first opened, so Home appears fast on a phone.
const DeskScreen = lazy(() => import("./DeskScreen"));

const TABS: { id: PhoneTab; label: string; icon: IconName }[] = [
  { id: "home", label: "Home", icon: "monitor" },
  { id: "chats", label: "Chats", icon: "chat" },
  { id: "jobs", label: "Jobs", icon: "jobs" },
  { id: "needs", label: "Needs you", icon: "alert" },
  { id: "more", label: "More", icon: "more" },
];

const TITLES: Partial<Record<Route["screen"], string>> = {
  home: "Central",
  chats: "Chats",
  "new-chat": "New chat",
  jobs: "Jobs",
  job: "Jobs",
  needs: "Needs you",
  more: "More",
  usage: "Usage and plans",
  roster: "Roster",
  extensions: "Extensions",
  computer: "This computer",
  settings: "Settings",
  phone: "This phone",
};

const REFRESH_DEBOUNCE_MS = 150;

/** Loads and refreshes live approvals, needs-you items, jobs and chats while paired. */
function usePhoneLiveData(enabled: boolean) {
  const [approvals, setApprovals] = useState<ApprovalRequest[]>([]);
  const [needsItems, setNeedsItems] = useState<NeedsYouItem[]>([]);
  const [jobs, setJobs] = useState<Job[]>([]);
  const [chatIndex, setChatIndex] = useState<ChatIndex | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const alive = useRef(true);
  const timer = useRef<number | null>(null);

  const refresh = useCallback(() => {
    if (!enabled) return;
    Promise.allSettled([
      approvalsApi.listApprovals(),
      needsYouApi.needsYouList(),
      jobsApi.listJobs(),
      chatsApi.listChats(),
    ]).then(([aRes, nRes, jRes, cRes]) => {
      if (!alive.current) return;
      let firstErr: string | null = null;
      if (aRes.status === "fulfilled") setApprovals(aRes.value);
      else firstErr = String(aRes.reason);
      if (nRes.status === "fulfilled") setNeedsItems(nRes.value);
      else firstErr ??= String(nRes.reason);
      if (jRes.status === "fulfilled") setJobs(jRes.value);
      if (cRes.status === "fulfilled") setChatIndex(cRes.value);
      setError(firstErr);
      setLoading(false);
    });
  }, [enabled]);

  const scheduleRefresh = useCallback(() => {
    if (!enabled) return;
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      timer.current = null;
      refresh();
    }, REFRESH_DEBOUNCE_MS);
  }, [enabled, refresh]);

  useEffect(() => {
    alive.current = true;
    if (!enabled) return;

    refresh();
    void syncLiveRuns();
    let disposed = false;
    const unlisteners: (() => void)[] = [];
    const register = (promise: Promise<() => void>) => {
      promise
        .then((fn) => {
          if (disposed) fn();
          else unlisteners.push(fn);
        })
        .catch(() => {});
    };

    register(approvalsApi.onApprovalRequested(() => scheduleRefresh()));
    register(approvalsApi.onApprovalResolved(() => scheduleRefresh()));
    register(
      jobsApi.onJobEvent((event) => {
        if (event.kind === "job_updated" || event.kind === "task_updated") scheduleRefresh();
      }),
    );

    register(chatsApi.onChatsChanged(() => scheduleRefresh()));

    const onReload = () => {
      refresh();
      void syncLiveRuns();
    };
    window.addEventListener("central-phone-reload", onReload);

    return () => {
      alive.current = false;
      disposed = true;
      window.removeEventListener("central-phone-reload", onReload);
      for (const unlisten of unlisteners) unlisten();
      if (timer.current !== null) window.clearTimeout(timer.current);
    };
  }, [enabled, refresh, scheduleRefresh]);

  return { approvals, needsItems, jobs, chatIndex, loading, error, refresh };
}

/** The teams and settings the shared chat and job screens take, read when a screen opens. */
function useDeskData(enabled: boolean, screen: string) {
  const [teams, setTeams] = useState<RosterPreset[]>([]);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  useEffect(() => {
    if (!enabled) return;
    let alive = true;
    Promise.all([rosterApi.listRosters(), settingsApi.getSettings()])
      .then(([list, current]) => {
        if (!alive) return;
        const first = list.find((t) => t.id === current.defaultRosterId);
        setTeams(first ? [first, ...list.filter((t) => t !== first)] : list);
        setSettings(current);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [enabled, screen]);
  return { teams, settings };
}

/** The phone looks like the PC: its theme, or a custom theme's base, also behind the status bar. */
function useDeskTheme(settings: AppSettings | null) {
  useEffect(() => {
    if (!settings) return;
    applyTheme(settings.theme, settings.customThemes.find((t) => t.id === settings.activeCustomTheme)?.base);
    document
      .querySelector('meta[name="theme-color"]')
      ?.setAttribute("content", getComputedStyle(document.documentElement).getPropertyValue("--color-bg"));
  }, [settings]);
}

/** The screen to show. The app on the home screen has no use for the install step. */
function useRoute(): Route {
  const [route, setRoute] = useState<Route>(() => readRoute(window.location.hash));
  useEffect(() => {
    const onHash = () => setRoute(readRoute(window.location.hash));
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);
  return route.screen === "install" && isInstalledApp() ? { screen: "home" } : route;
}

const go = (hash: string) => {
  window.location.hash = hash;
};

function PhoneShell() {
  const session = useSession();
  const route = useRoute();
  const tab = parentOf(route);
  const mainRef = useRef<HTMLElement>(null);
  const where = JSON.stringify(route);
  useEffect(() => {
    mainRef.current?.scrollTo({ top: 0 });
  }, [where]);

  const paired = session.status === "paired";
  const live = usePhoneLiveData(paired);
  const desk = useDeskData(paired, route.screen);
  useDeskTheme(desk.settings);
  const { blocked, unmatchedApprovals } = partitionNeedsItems(live.approvals, live.needsItems);
  const needsCount = live.approvals.length + blocked.length + unmatchedApprovals.length;
  const waitingIds = useMemo(
    () => blockedChatIds(live.jobs, live.approvals, live.needsItems),
    [live.jobs, live.approvals, live.needsItems],
  );

  if (session.status === "loading") {
    return (
      <div className="flex h-full items-center justify-center bg-surface-sunk">
        <div className="phone-shell flex w-full flex-col items-center justify-center gap-3 bg-bg text-text-muted">
          <Spinner />
          <p className="text-sm">Connecting to Central…</p>
        </div>
      </div>
    );
  }

  if (session.status === "unpaired" || route.screen === "install") {
    return (
      <div className="flex h-full justify-center bg-surface-sunk">
        <div className="phone-shell flex w-full flex-col overflow-y-auto bg-bg sm:border-x sm:border-line-strong">
          {session.status === "unpaired" ? (
            <PairScreen />
          ) : (
            <InstallScreen onClose={() => window.location.replace("#/home")} />
          )}
        </div>
      </div>
    );
  }

  const chat =
    route.screen === "chat" || route.screen === "tools"
      ? (allChats(live.chatIndex).find((c) => c.tool === route.tool && c.id === route.id) ?? null)
      : null;
  const title = chat?.title ?? TITLES[route.screen] ?? "Chat";
  const isTab = route.screen === tab;
  // These screens bring their own scrolling and padding from the desktop.
  const full = !["home", "chats", "needs", "more", "computer", "phone"].includes(route.screen);

  return (
    <div className="flex h-full justify-center bg-surface-sunk">
      <div className="phone-shell relative flex w-full flex-col overflow-hidden bg-bg sm:border-x sm:border-line-strong">
        <header className="phone-header flex min-h-13 shrink-0 items-center gap-1 border-b border-line px-0.75 pb-1">
          {!isTab && (
            <Button
              size="touch"
              variant="ghost"
              iconOnly
              icon="arrow-left"
              aria-label="Back"
              onClick={() => {
                if (window.history.length > 1) window.history.back();
                else go(route.screen === "tools" ? chatHref(route) : `#/${tab}`);
              }}
            />
          )}
          <h1 className={`min-w-0 flex-1 truncate text-base font-semibold text-text ${isTab ? "pl-3.25" : ""}`}>
            {title}
          </h1>
          {route.screen === "chat" && chat && (
            <Button
              size="touch"
              variant="ghost"
              iconOnly
              icon="panel"
              aria-label="Changes, files, terminal and browser"
              onClick={() => go(toolsHref(chat))}
            />
          )}
          {(route.screen === "home" || route.screen === "chats") && (
            <Button
              size="touch"
              variant="ghost"
              iconOnly
              icon="plus"
              aria-label="New chat"
              onClick={() => go("#/new-chat")}
            />
          )}
        </header>

        {!session.online && (
          <div
            role="status"
            className="flex shrink-0 items-center gap-2 bg-warning-tint px-4 py-2.5 text-xs text-warning"
          >
            <Icon name="alert" size={16} className="shrink-0" />
            <span>Can't reach your PC. Check that Central and Tailscale are running. Trying again…</span>
          </div>
        )}

        <main
          ref={mainRef}
          data-screen={route.screen}
          className={full ? "phone-desk flex min-h-0 flex-1 flex-col" : "min-h-0 flex-1 overflow-y-auto px-4 pt-4 pb-6"}
        >
          {route.screen === "home" && (
            <HomeScreen
              needsCount={needsCount}
              jobs={live.jobs}
              chatIndex={live.chatIndex}
              waitingIds={waitingIds}
              loading={live.loading}
              onNavigate={(next) => go(`#/${next}`)}
            />
          )}
          {route.screen === "chats" && (
            <ChatsScreen index={live.chatIndex} loading={live.loading} waitingIds={waitingIds} />
          )}
          {route.screen === "needs" && (
            <NeedsScreen
              approvals={live.approvals}
              needsItems={live.needsItems}
              loading={live.loading}
              error={live.error}
              onRefresh={live.refresh}
            />
          )}
          {route.screen === "more" && <MoreScreen />}
          {route.screen === "phone" && <PhoneScreen />}
          <Suspense
            fallback={
              <div className="flex flex-1 items-center justify-center">
                <Spinner />
              </div>
            }
          >
            <DeskScreen
              route={route}
              index={live.chatIndex}
              jobs={live.jobs}
              needsItems={live.needsItems}
              waitingIds={waitingIds}
              teams={desk.teams}
              settings={desk.settings}
            />
          </Suspense>
        </main>

        <nav
          aria-label="Main"
          className="phone-tabs grid shrink-0 grid-cols-5 border-t border-line-strong bg-surface-sunk"
        >
          {TABS.map((item) => {
            const active = tab === item.id;
            return (
              <a
                key={item.id}
                href={`#/${item.id}`}
                aria-current={active ? "page" : undefined}
                className={`relative flex min-h-13 flex-col items-center justify-center gap-1 text-xs no-underline ${
                  active ? "font-medium text-text" : "text-text-muted"
                }`}
              >
                <Icon name={item.icon} size={20} />
                <span>{item.label}</span>
                {item.id === "needs" && needsCount > 0 && (
                  <span className="absolute top-1.5 left-1/2 ml-1.5 flex h-4 min-w-4 items-center justify-center rounded-full bg-warning px-1 text-xs font-semibold text-bg tabular-nums">
                    {needsCount}
                    <span className="sr-only"> waiting</span>
                  </span>
                )}
              </a>
            );
          })}
        </nav>

        <ConfirmSheetHost />
      </div>
    </div>
  );
}

/** Top-level PhoneApp component mounted by src/phone/main.tsx. */
export default function PhoneApp() {
  return (
    <ToastProvider>
      <PhoneShell />
    </ToastProvider>
  );
}
