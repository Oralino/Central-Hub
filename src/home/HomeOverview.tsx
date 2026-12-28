// Home (T-165, mockups/home-redesign.html): what a new chat shows above its message box. First one sentence
// with what matters now and its one button, then today's numbers in a line, then the chats to pick up again.
// Rendered by ChatView; every number comes from the core, and one that can't be read says so.
import { useState, type ReactNode } from "react";
import type { ChatSummary } from "../chats/api";
import { api as chatsApi } from "../chats/client";
import type { Job } from "../jobs/api";
import { jobSpan } from "../jobs/display";
import { TaskStrip } from "../jobs/TaskStrip";
import { formatTokens, formatUsd } from "../lib/format";
import { formatAge, formatDuration } from "../lib/time";
import { useLoaded } from "../lib/useLoaded";
import { useNow } from "../lib/useNow";
import type { NeedsYouItem, NotifyTarget } from "../needsyou/api";
import { openLabel, waitingFor } from "../needsyou/display";
import { reviewApi } from "../review/client";
import { isUnreadablePrItem } from "../review/prUnreadable";
import { api as usageApi } from "../usage/client";
import { Answer, Button, Icon, StatusDot, useToast, type AnswerTone, type IconName } from "../ui";
import { awayJob, jobProgress, recentChats, runningJobs, waitingRows, type NowRow } from "./home";
import { RecentChats, useRecentChats } from "./RecentChats";

/** What App knows and Home needs; passed through ChatView. */
export interface HomeLinks {
  needsYou: { items: NeedsYouItem[]; loading: boolean; error: string | null };
  /** Chats with an open approval or a blocked job. */
  blockedChatIds: ReadonlySet<string>;
  /** Jobs that ended while the owner was in another window, newest first. */
  awayJobs: string[];
  onOpenTarget: (target: NotifyTarget) => void;
  onOpenView: (view: "usage" | "jobs" | "needsyou") => void;
}

/** The picked model's plan when it is used up. */
export interface PausedPlan {
  name: string;
  /** "7:51 PM"; null when the provider gave no time. */
  until: string | null;
}

const MAX_ROWS = 5;
const ROW_TONE = { waiting: "text-warning", finished: "text-success", failed: "text-danger" } as const;

export function HomeOverview({
  jobs,
  home,
  folder,
  paused,
  onPickModel,
  onOpenChat,
  onNewChatIn,
}: {
  jobs: Job[];
  home: HomeLinks;
  folder: string | null;
  paused: PausedPlan | null;
  onPickModel: () => void;
  onOpenChat: (chat: ChatSummary) => void;
  onNewChatIn: (folder: string) => void;
}) {
  const [chats, retryChats] = useRecentChats(() => chatsApi.listChats().then(recentChats));
  const empty = chats.status === "ready" && chats.value.length === 0;
  return (
    <div className="@container mx-auto flex w-full max-w-198 flex-col gap-8 pt-2">
      <section aria-label="Right now" className="flex flex-col">
        <p className="mb-1 pl-8 text-[13px] text-text-muted">{greeting(new Date())}</p>
        <Now jobs={jobs} home={home} paused={paused} first={empty && jobs.length === 0} onPickModel={onPickModel} />
        {!(empty && jobs.length === 0) && <Numbers jobs={jobs} onOpenView={home.onOpenView} />}
      </section>
      {!empty && (
        <RecentChats
          chats={chats}
          onRetry={retryChats}
          folder={folder}
          blockedChatIds={home.blockedChatIds}
          onOpenChat={onOpenChat}
          onNewChatIn={onNewChatIn}
        />
      )}
    </div>
  );
}

/**
 * The sentence. What waits for the owner comes first, then a used-up plan (it stops the next message), then
 * a job that ended while they were away, then what runs. The rest of what goes on is listed under it.
 */
function Now({
  jobs,
  home,
  paused,
  first,
  onPickModel,
}: {
  jobs: Job[];
  home: HomeLinks;
  paused: PausedPlan | null;
  first: boolean;
  onPickModel: () => void;
}) {
  const now = useNow(30_000);
  const toast = useToast();
  const [dismissingId, setDismissingId] = useState<string | null>(null);
  const { items, loading, error } = home.needsYou;
  const dismissPr = async (jobId: string) => {
    setDismissingId(jobId);
    try {
      await reviewApi.dismissUnreadablePr(jobId);
    } catch (e) {
      toast.show({ tone: "danger", message: e instanceof Error ? e.message : String(e) });
    } finally {
      setDismissingId(null);
    }
  };
  const waiting = waitingRows(items, jobs);
  const running = runningJobs(jobs, waiting);
  const away = awayJob(home.awayJobs, jobs, waiting);
  const runningFor = (job: Job) => formatDuration(now - jobSpan(job, now).startMs);
  const runningRow = (job: Job): NowRow => ({
    id: job.id,
    kind: "running",
    title: job.title,
    detail: `Running, ${jobProgress(job)}`,
    sinceMs: jobSpan(job, now).startMs,
    target: { kind: "job", jobId: job.id },
    sentence: "",
  });
  // Said in a line of its own when something else has the sentence, so a finished job is never lost.
  const awayRow: NowRow[] = away
    ? [
        {
          ...runningRow(away),
          kind: away.status === "failed" ? "failed" : "finished",
          detail: `${away.status === "failed" ? "Failed" : "Finished"} while you were away`,
          sinceMs: jobSpan(away, now).endMs,
        },
      ]
    : [];
  const working = running.map(runningRow);
  const rows = [...awayRow, ...working];
  const openJob = (job: Job) => home.onOpenTarget({ kind: "job", jobId: job.id });
  const line = (rest: Omit<Parameters<typeof Sentence>[0], "now" | "onOpen" | "dismissingId" | "onDismissPr">) => (
    <Sentence
      {...rest}
      now={now}
      onOpen={home.onOpenTarget}
      dismissingId={dismissingId}
      onDismissPr={(id) => void dismissPr(id)}
    />
  );

  if (waiting.length === 1) {
    const [one] = waiting;
    const dismissJobId = isUnreadablePrItem(one) && one.target.kind === "job" ? one.target.jobId : null;
    return line({
      icon: "alert",
      tone: "warn",
      title: one.sentence,
      detail: `${endSentence(one.title)} ${endSentence(one.detail)} Waiting ${waitedFor(one, now)}`,
      action: (
        <div className="flex flex-wrap items-center gap-2">
          <Button variant="primary" size="sm" onClick={() => home.onOpenTarget(one.target)}>
            {openLabel(one.target)}
          </Button>
          {dismissJobId && (
            <Button
              size="sm"
              variant="ghost"
              icon="x"
              busy={dismissingId === dismissJobId}
              onClick={() => void dismissPr(dismissJobId)}
            >
              Dismiss
            </Button>
          )}
        </div>
      ),
      rows,
    });
  }
  if (waiting.length > 1)
    return line({
      icon: "alert",
      tone: "warn",
      title: `${waiting.length} things are waiting for you`,
      detail: "The one waiting longest is first",
      action: items.length > 0 && (
        <Button size="sm" onClick={() => home.onOpenView("needsyou")}>
          Open Needs you
        </Button>
      ),
      rows: [...waiting, ...rows],
    });
  if (error)
    return line({
      icon: "alert",
      tone: "warn",
      title: "Couldn't check what needs you",
      detail: error,
      rows,
    });
  if (loading) return line({ icon: "clock", tone: "muted", title: "Checking what's going on", rows: [] });
  if (paused)
    return line({
      icon: "alert",
      tone: "warn",
      title: paused.until ? `${paused.name} is paused until ${paused.until}` : `${paused.name} is used up for now`,
      detail: "The picked model's plan is used up. Pick another model to start now",
      action: (
        <Button size="sm" onClick={onPickModel}>
          Pick a model
        </Button>
      ),
      rows,
    });
  if (away) {
    const failed = away.status === "failed";
    const { startMs, endMs } = jobSpan(away, now);
    return line({
      icon: failed ? "alert" : "check",
      tone: failed ? "danger" : "ok",
      title: `A job ${failed ? "failed" : "finished"} while you were away`,
      detail: `${endSentence(away.title)} ${jobProgress(away)}, in ${formatDuration(endMs - startMs)}`,
      action: (
        <Button size="sm" onClick={() => openJob(away)}>
          Open job
        </Button>
      ),
      rows: working,
    });
  }
  if (running.length === 1) {
    const [job] = running;
    return line({
      icon: "jobs",
      tone: "running",
      title: job.tasks.length === 0 ? "A job is starting" : `A job is running, ${jobProgress(job)}`,
      detail: `${job.title}, ${runningFor(job)} so far`,
      extra: job.tasks.length > 0 && <TaskStrip tasks={job.tasks} label={jobProgress(job)} />,
      action: (
        <Button size="sm" onClick={() => openJob(job)}>
          Open job
        </Button>
      ),
      rows: [],
    });
  }
  if (running.length > 1)
    return line({
      icon: "jobs",
      tone: "running",
      title: `${running.length} jobs are running`,
      detail: "Nothing needs you",
      rows,
    });
  if (first)
    return line({
      icon: "chat",
      tone: "muted",
      title: "What are we building?",
      detail: "Pick a folder and a model below, then ask",
      rows: [],
    });
  const last = jobs.filter((j) => j.status === "completed").sort((a, b) => jobSpan(b).endMs - jobSpan(a).endMs)[0];
  return line({
    icon: "check",
    tone: "muted",
    title: "Nothing needs you",
    detail: last ? (
      <>
        <span className="shrink-0">Last finished:</span>
        <Button variant="ghost" size="sm" className="-mx-1 max-w-full min-w-0 shrink!" onClick={() => openJob(last)}>
          <span className="truncate">{last.title}</span>
        </Button>
        <span className="shrink-0 text-text-muted">{agoOf(jobSpan(last).endMs, now)}</span>
      </>
    ) : (
      "No jobs running"
    ),
    rows: [],
  });
}

/** The Answer with its one button beside it, a job's progress under it and up to five lines below. */
function Sentence({
  icon,
  tone,
  title,
  detail,
  extra,
  action,
  rows,
  now,
  onOpen,
  dismissingId,
  onDismissPr,
}: {
  icon: IconName;
  tone: AnswerTone;
  title: string;
  detail?: ReactNode;
  extra?: ReactNode;
  action?: ReactNode;
  rows: NowRow[];
  now: number;
  onOpen: (target: NotifyTarget) => void;
  dismissingId: string | null;
  onDismissPr: (jobId: string) => void;
}) {
  const hidden = rows.length - MAX_ROWS;
  return (
    <>
      <div className="flex flex-col gap-x-4 gap-y-2.5 @xl:flex-row @xl:items-start">
        <Answer icon={icon} tone={tone} title={title} className="min-w-0 flex-1">
          {typeof detail === "string" ? <span className="line-clamp-2 min-w-0 break-words">{detail}</span> : detail}
        </Answer>
        {action && <div className="ml-8 @xl:mt-0.5 @xl:ml-0">{action}</div>}
      </div>
      {extra && <div className="mt-2.5 ml-8 max-w-65">{extra}</div>}
      {rows.length > 0 && (
        <ul className="mt-3 ml-8 divide-y divide-line border-t border-line">
          {rows.slice(0, MAX_ROWS).map((row) => {
            const dismissJobId = isUnreadablePrItem(row) && row.target.kind === "job" ? row.target.jobId : null;
            return (
              <li key={row.id} className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => onOpen(row.target)}
                  className="flex min-h-9.5 min-w-0 flex-1 cursor-pointer items-center gap-2.5 rounded-md py-1.5 pr-2 pl-1 text-left text-[13px] outline-none hover:bg-surface-sunk focus-visible:shadow-focus"
                >
                  <span className="flex w-3 shrink-0 justify-center">
                    {row.kind === "running" ? (
                      <StatusDot status="running" />
                    ) : (
                      <Icon
                        name={row.kind === "finished" ? "check" : "alert"}
                        size={12}
                        className={ROW_TONE[row.kind]}
                      />
                    )}
                  </span>
                  {row.kind === "waiting" && <span className="sr-only">Waiting for you: </span>}
                  <span className="flex min-w-0 flex-1 flex-col @xl:flex-row @xl:items-baseline @xl:gap-2.5">
                    <span className="max-w-full truncate text-text @xl:max-w-3/5 @xl:shrink-0">{row.title}</span>
                    <span className="sr-only">, </span>
                    <span className="min-w-0 truncate text-[12px] text-text-muted">{row.detail}</span>
                  </span>
                  <span className="sr-only">, </span>
                  <span className="shrink-0 font-mono text-[11px] text-text-muted">{formatAge(row.sinceMs, now)}</span>
                </button>
                {dismissJobId && (
                  <Button
                    size="sm"
                    variant="ghost"
                    icon="x"
                    busy={dismissingId === dismissJobId}
                    onClick={() => onDismissPr(dismissJobId)}
                  >
                    Dismiss
                  </Button>
                )}
              </li>
            );
          })}
          {hidden > 0 && <li className="py-2 pl-6.5 text-[12px] text-text-muted">And {hidden} more</li>}
        </ul>
      )}
    </>
  );
}

/** Today's numbers in one quiet line; each opens the tab it comes from. */
function Numbers({ jobs, onOpenView }: { jobs: Job[]; onOpenView: HomeLinks["onOpenView"] }) {
  const [today, retryToday] = useLoaded(() => usageApi.getUsageSummary("today"));
  const [week, retryWeek] = useLoaded(() => usageApi.getUsageSummary("week"));
  const merged = jobs.reduce((n, job) => n + job.tasks.filter((t) => t.mergedCommit).length, 0);
  const failed = today.status === "failed" || week.status === "failed";
  const loading = today.status === "loading" || week.status === "loading";
  const cached = () => {
    if (today.status !== "ready") return undefined;
    const { inputTokens, cacheReadTokens } = today.value.tokens;
    const read = inputTokens + cacheReadTokens;
    return read > 0 ? `${Math.round((cacheReadTokens / read) * 100)}% of what was read came from the cache` : undefined;
  };
  return (
    <div className="mt-3.5 ml-5.5 flex flex-wrap items-center gap-x-1 text-[12px] text-text-muted">
      {today.status === "ready" && (
        <Figure
          value={formatTokens(today.value.tokens.totalTokens)}
          label="tokens today"
          hint={cached()}
          onClick={() => onOpenView("usage")}
        />
      )}
      {week.status === "ready" && (
        <Figure
          value={formatUsd(week.value.apiCostUsd)}
          label="API spend in 7 days"
          hint="API keys only, plans not included"
          onClick={() => onOpenView("usage")}
        />
      )}
      {merged > 0 && (
        <Figure
          value={String(merged)}
          label={merged === 1 ? "task merged" : "tasks merged"}
          hint={`In ${jobs.length} ${jobs.length === 1 ? "job" : "jobs"}`}
          onClick={() => onOpenView("jobs")}
        />
      )}
      {loading && <span className="px-2.5 leading-7">Reading your usage…</span>}
      {failed && (
        <span className="flex items-center pl-2.5">
          Couldn't read your usage.
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              if (today.status === "failed") retryToday();
              if (week.status === "failed") retryWeek();
            }}
          >
            Try again
          </Button>
        </span>
      )}
    </div>
  );
}

function Figure({ value, label, hint, onClick }: { value: string; label: string; hint?: string; onClick: () => void }) {
  return (
    <Button variant="ghost" size="sm" tooltip={hint} onClick={onClick} className="gap-1.5! font-normal!">
      <span className="font-mono tabular-nums">{value}</span>
      <span className="text-text-muted">{label}</span>
    </Button>
  );
}

const waitedFor = (row: NowRow, now: number) => waitingFor(row.sinceMs / 1000, now).replace(/ ago$/, "");
const endSentence = (text: string) => (/[.!?…]$/.test(text.trim()) ? text.trim() : `${text.trim()}.`);

function agoOf(ms: number, now: number): string {
  const age = formatAge(ms, now);
  return age === "now" ? "just now" : `${age} ago`;
}

/** "Good morning, it's Friday". */
function greeting(now: Date): string {
  const hour = now.getHours();
  const hello = hour < 12 ? "Good morning" : hour < 18 ? "Good afternoon" : "Good evening";
  return `${hello}, it's ${now.toLocaleDateString("en", { weekday: "long" })}`;
}
