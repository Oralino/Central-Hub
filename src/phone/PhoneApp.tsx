// Root shell for the Central phone web app (T-188). Manages hash routing, live data refresh
// across approvals/needs/jobs/chats, offline banner, bottom tabs and the 428 confirmation sheet.
import { useCallback, useEffect, useRef, useState } from "react";
import type { ApprovalRequest } from "../approvals/api";
import { api as approvalsApi } from "../approvals/client";
import type { ChatIndex } from "../chats/api";
import { api as chatsApi } from "../chats/client";
import type { Job } from "../jobs/api";
import { api as jobsApi } from "../jobs/client";
import type { NeedsYouItem } from "../needsyou/api";
import { api as needsYouApi } from "../needsyou/client";
import { EmptyState, Icon, Spinner, ToastProvider, type IconName } from "../ui";
import { ConfirmSheetHost } from "./ConfirmSheet";
import { HomeScreen } from "./HomeScreen";
import { MoreScreen } from "./MoreScreen";
import { NeedsScreen, partitionNeedsItems } from "./NeedsScreen";
import { PairScreen } from "./PairScreen";
import { useSession } from "./session";

type PhoneTab = "home" | "chats" | "jobs" | "needs" | "more";

const TABS: { id: PhoneTab; label: string; icon: IconName }[] = [
  { id: "home", label: "Home", icon: "monitor" },
  { id: "chats", label: "Chats", icon: "chat" },
  { id: "jobs", label: "Jobs", icon: "jobs" },
  { id: "needs", label: "Needs you", icon: "alert" },
  { id: "more", label: "More", icon: "more" },
];

const TITLES: Record<PhoneTab, string> = {
  home: "Central",
  chats: "Chats",
  jobs: "Jobs",
  needs: "Needs you",
  more: "More",
};

const REFRESH_DEBOUNCE_MS = 150;

function readTabFromHash(): PhoneTab {
  const raw = window.location.hash.replace(/^#\/?/, "").split(/[/?]/)[0];
  if (raw === "chats" || raw === "jobs" || raw === "needs" || raw === "more") return raw;
  return "home";
}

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

    const onReload = () => refresh();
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

function PhoneShell() {
  const session = useSession();
  const [tab, setTab] = useState<PhoneTab>(() => readTabFromHash());
  const mainRef = useRef<HTMLElement>(null);

  useEffect(() => {
    const onHash = () => {
      setTab(readTabFromHash());
      mainRef.current?.scrollTo({ top: 0 });
    };
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  const live = usePhoneLiveData(session.status === "paired");
  const { blocked, unmatchedApprovals } = partitionNeedsItems(live.approvals, live.needsItems);
  const needsCount = live.approvals.length + blocked.length + unmatchedApprovals.length;

  const navigate = (next: PhoneTab) => {
    window.location.hash = `#/${next}`;
  };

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

  if (session.status === "unpaired") {
    return (
      <div className="flex h-full justify-center bg-surface-sunk">
        <div className="phone-shell flex w-full flex-col overflow-y-auto bg-bg sm:border-x sm:border-line-strong">
          <PairScreen />
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full justify-center bg-surface-sunk">
      <div className="phone-shell relative flex w-full flex-col overflow-hidden bg-bg sm:border-x sm:border-line-strong">
        <header className="phone-header flex min-h-13 shrink-0 items-center border-b border-line px-4 pb-1">
          <h1 className="min-w-0 flex-1 truncate text-base font-semibold text-text">{TITLES[tab]}</h1>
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

        <main ref={mainRef} className="min-h-0 flex-1 overflow-y-auto px-4 pt-4 pb-6">
          {tab === "home" && (
            <HomeScreen
              needsCount={needsCount}
              jobs={live.jobs}
              chatIndex={live.chatIndex}
              loading={live.loading}
              onNavigate={navigate}
            />
          )}
          {tab === "chats" && (
            <EmptyState icon="chat" title="Chats">
              Coming in the next step
            </EmptyState>
          )}
          {tab === "jobs" && (
            <EmptyState icon="jobs" title="Jobs">
              Coming in the next step
            </EmptyState>
          )}
          {tab === "needs" && (
            <NeedsScreen
              approvals={live.approvals}
              needsItems={live.needsItems}
              loading={live.loading}
              error={live.error}
              onRefresh={live.refresh}
            />
          )}
          {tab === "more" && <MoreScreen />}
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
