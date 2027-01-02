// The side panel's Overview of an open chat (T-151): the Context card, then a clear box per question.
// Now: what is it doing. Team: who helps. Result: what did it make. Setup: what does it run with. The
// owner chooses which show (`OverviewMenu` in the panel's header). Used by App.
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { ChatSpend, ChatSummary, PlanTask } from "../chats/api";
import { useLiveChat } from "../chats/liveRuns";
import type { Job } from "../jobs/api";
import { useLoaded } from "../lib/useLoaded";
import { api as usageApi } from "../usage/client";
import { capitalized, longWindowName } from "../usage/api";
import { Button, LedgerRow, Menu, MenuItem, Meter, PanelBlock, PanelBox, StatusDot, toProvider } from "../ui";
import { BackgroundTasksRow } from "./BackgroundTasksRow";
import { ChatConnectorsSection } from "./ChatConnectorsSection";
import { ChatEnvironmentRow } from "./ChatEnvironmentRow";
import { ChatPlanSection } from "./ChatPlanSection";
import { ChatResultSection } from "./ChatResultSection";
import { ChatRulesRow } from "./ChatRulesRow";
import { ChatStepsSection } from "./ChatStepsSection";
import { ChatTeamSection, type ChatTeams } from "./ChatTeamSection";
import { ChatTotals } from "./ChatTotalsSection";

const SECTIONS = [
  { id: "context", label: "Context" },
  { id: "now", label: "Now" },
  { id: "team", label: "Team" },
  { id: "result", label: "Result" },
  { id: "setup", label: "Setup" },
] as const;
export type OverviewSection = (typeof SECTIONS)[number]["id"];

const HIDDEN_KEY = "hub.overview.hidden";

/** Which sections the owner took off Overview, remembered on this PC. */
export function useHiddenSections(): [ReadonlySet<OverviewSection>, (id: OverviewSection) => void] {
  const [hidden, setHidden] = useState<ReadonlySet<OverviewSection>>(() => {
    try {
      const saved: unknown = JSON.parse(localStorage.getItem(HIDDEN_KEY) ?? "[]");
      return new Set(SECTIONS.map((s) => s.id).filter((id) => Array.isArray(saved) && saved.includes(id)));
    } catch {
      return new Set();
    }
  });
  const toggle = (id: OverviewSection) => {
    const next = new Set(hidden);
    if (!next.delete(id)) next.add(id);
    setHidden(next);
    try {
      localStorage.setItem(HIDDEN_KEY, JSON.stringify([...next]));
    } catch {
      // Storage can be unavailable; the choice still holds for this session.
    }
  };
  return [hidden, toggle];
}

/** The panel header's menu that shows and hides Overview's sections. */
export function OverviewMenu({
  hidden,
  onToggle,
}: {
  hidden: ReadonlySet<OverviewSection>;
  onToggle: (id: OverviewSection) => void;
}) {
  return (
    <Menu
      label="Show in Overview"
      placement="bottom-end"
      width={180}
      trigger={(props) => (
        <Button
          {...props}
          variant="ghost"
          size="sm"
          iconOnly
          icon="settings"
          aria-label="Choose what Overview shows"
          title="Choose what Overview shows"
        />
      )}
    >
      {SECTIONS.map((s) => (
        <MenuItem key={s.id} multiple checked={!hidden.has(s.id)} onSelect={() => onToggle(s.id)}>
          {s.label}
        </MenuItem>
      ))}
    </Menu>
  );
}

/** "Working", "2 in background" or "Idle", read apart so a streamed reply re-renders only these words. */
function NowMeta({ chat }: { chat: ChatSummary }) {
  const live = useLiveChat(chat);
  const background = live.backgroundTasks?.length ?? 0;
  if (!live.run && background === 0) return "Idle";
  return (
    <>
      <StatusDot status="running" />
      {live.run ? "Working" : `${background} in background`}
    </>
  );
}

/** The 5-hour and long plan limits of the chat's own plan (used share), as one row of Setup. */
function PlanLimitsRow({ chat }: { chat: ChatSummary }) {
  const provider = chat.tool;
  const running = !!useLiveChat(chat).run;
  const [quotas, reload] = useLoaded(() => usageApi.getProviderQuotas());
  // A reply spends the plan: read it again when one ends.
  const wasRunning = useRef(running);
  useEffect(() => {
    if (wasRunning.current && !running) reload();
    wasRunning.current = running;
  }, [running, reload]);
  if (quotas.status !== "ready") return null;
  const found = quotas.value.find(
    (q) => toProvider(q.provider) === toProvider(provider) && q.status === "available" && q.pools.length === 1,
  );
  const pool = found?.pools[0];
  if (!pool) return null;
  const limits = [
    { label: "5 hours", left: pool.fiveHourRemainingPct },
    {
      label: capitalized(longWindowName(pool).replace(/^(week|month)ly$/, "$1")),
      left: pool.weeklyRemainingPct,
    },
  ].flatMap((l) => (l.left === null ? [] : [{ label: l.label, used: Math.round(100 - l.left) }]));
  if (limits.length === 0) return null;
  return (
    <LedgerRow
      icon="gauge"
      label="Plan limits"
      value={`${Math.max(...limits.map((l) => l.used))}% used`}
      storageKey="hub.ledger.panel.plan-limits"
    >
      {limits.map((l) => (
        <Meter key={l.label} label={l.label} value={l.used} max={100} warnAt={75} dangerAt={90} />
      ))}
    </LedgerRow>
  );
}

export function ChatOverview({
  chat,
  hidden,
  context,
  thisComputer,
  spend,
  tasks,
  teams,
  job,
  onOpenJob,
  onOpenAgent,
}: {
  chat: ChatSummary;
  hidden: ReadonlySet<OverviewSection>;
  /** The Context card; nothing until the chat's figures are read. */
  context: ReactNode;
  /** The local model's memory and Load button, for a chat on a local model. */
  thisComputer: ReactNode;
  /** What the whole chat used, subagents included; null until read. */
  spend: ChatSpend | null;
  /** The chat's task list as the chat shows it (live, or the transcript's while unfinished). */
  tasks: PlanTask[] | null;
  teams: ChatTeams;
  job: Job | undefined;
  onOpenJob: (jobId: string) => void;
  onOpenAgent: (job: Job, agent: Job["agents"][number]) => void;
}) {
  const ref = { tool: chat.tool, id: chat.id };
  return (
    <>
      {!hidden.has("context") && context}
      {!hidden.has("now") && (
        <PanelBox title="Now" storageKey="hub.overview.folded.now" meta={<NowMeta chat={chat} />}>
          <ChatStepsSection key={`${chat.tool}:${chat.id}`} chat={ref} />
          <BackgroundTasksRow chat={ref} />
          <ChatPlanSection chat={ref} saved={tasks} />
          {thisComputer}
        </PanelBox>
      )}
      {!hidden.has("team") && (
        <ChatTeamSection chat={ref} teams={teams} job={job} onOpenJob={onOpenJob} onOpenAgent={onOpenAgent} />
      )}
      {!hidden.has("result") && (
        <ChatResultSection key={`${chat.tool}:${chat.id}`} chat={ref} folder={chat.folder ?? null} />
      )}
      {!hidden.has("setup") && (
        <PanelBox title="Setup" storageKey="hub.overview.folded.setup">
          <div className="pb-1.5">
            <ChatTotals chat={chat} spend={spend} />
            {/* A chat on a local or API model doesn't use its tool's plan. */}
            {!chat.via && <PlanLimitsRow key={chat.tool} chat={chat} />}
            <ChatEnvironmentRow chat={ref} />
            <ChatRulesRow chat={ref} />
            <ChatConnectorsSection chat={chat} />
          </div>
        </PanelBox>
      )}
      {hidden.size === SECTIONS.length && (
        <PanelBlock>
          <p className="text-center text-[12px] text-text-muted">
            Every section is hidden. Choose what to show with the settings button above.
          </p>
        </PanelBlock>
      )}
    </>
  );
}
