// Home tab for the phone web app (T-188). Shows a greeting, waiting count with CTA to Needs you,
// active build jobs with a task progress strip, and recent chats from the PC's real chat index.
import { chatKey, type ChatIndex } from "../chats/api";
import { useRunningChatKeys } from "../chats/liveRuns";
import type { Job } from "../jobs/api";
import { Badge, Button, Card, SectionHeader } from "../ui";
import { allChats, ChatRow } from "./ChatsScreen";
import { jobHref, type PhoneTab } from "./routes";

function greeting(): string {
  const hour = new Date().getHours();
  if (hour < 12) return "Good morning";
  if (hour < 18) return "Good afternoon";
  return "Good evening";
}

function activeJobSummary(job: Job): string {
  if (job.blocked?.reason) return job.blocked.reason;
  const running = job.tasks.find((t) => t.status === "running");
  if (running) return running.title;
  const queued = job.tasks.find((t) => t.status === "queued");
  if (queued) return queued.title;
  return job.goal;
}

function TaskStrip({ job }: { job: Job }) {
  if (job.tasks.length === 0) return null;
  return (
    <div className="flex gap-1" aria-hidden="true">
      {job.tasks.map((task) => {
        const tone =
          task.status === "done"
            ? "bg-success"
            : task.status === "running"
              ? "run-dot bg-accent"
              : task.status === "blocked"
                ? "bg-warning"
                : task.status === "failed"
                  ? "bg-danger"
                  : "bg-line-strong";
        return <span key={task.id} className={`h-1.5 flex-1 rounded-xs ${tone}`} />;
      })}
    </div>
  );
}

/** Phone Home screen backed by live approvals/needs count, jobs and chats. */
export function HomeScreen({
  needsCount,
  jobs,
  chatIndex,
  waitingIds,
  loading,
  onNavigate,
}: {
  needsCount: number;
  jobs: Job[];
  chatIndex: ChatIndex | null;
  waitingIds: ReadonlySet<string>;
  loading: boolean;
  onNavigate: (tab: PhoneTab) => void;
}) {
  const runningKeys = useRunningChatKeys();
  const runningJobs = jobs.filter((j) => j.status === "running" || j.status === "blocked" || j.status === "pending");
  const chats = allChats(chatIndex).slice(0, 5);

  return (
    <div className="flex flex-col gap-6">
      <section className="flex flex-col gap-3">
        <div className="flex flex-col gap-0.5">
          <p className="text-sm text-text-muted">{greeting()}</p>
          <p className="text-2xl font-light tracking-tight text-text">
            {needsCount === 0
              ? "Nothing needs you"
              : `${needsCount} ${needsCount === 1 ? "thing is" : "things are"} waiting for you`}
          </p>
        </div>
        {needsCount > 0 && (
          <div>
            <Button variant="primary" size="touch" onClick={() => onNavigate("needs")}>
              See what's waiting
            </Button>
          </div>
        )}
      </section>

      <section className="flex flex-col gap-3">
        <SectionHeader title="Running now" meta={runningJobs.length > 0 ? `${runningJobs.length} active` : undefined} />
        {runningJobs.length === 0 ? (
          <p className="text-sm text-text-muted">{loading ? "Loading jobs…" : "No jobs running right now."}</p>
        ) : (
          <div className="flex flex-col gap-2.5">
            {runningJobs.map((job) => {
              const doneCount = job.tasks.filter((t) => t.status === "done").length;
              const total = job.tasks.length;
              return (
                <a
                  key={job.id}
                  href={jobHref(job.id)}
                  className="block rounded-lg text-inherit no-underline focus-visible:shadow-focus"
                >
                  <Card className="flex flex-col gap-2.5 p-3.5 transition-colors hover:bg-surface-raised">
                    <div className="flex items-center gap-2">
                      <span className="min-w-0 flex-1 truncate text-sm font-medium text-text">{job.title}</span>
                      {job.status === "blocked" ? (
                        <Badge tone="warning" dot="blocked">
                          Blocked
                        </Badge>
                      ) : (
                        <Badge tone="accent" dot="running">
                          {total > 0 ? `${doneCount} of ${total}` : "Running"}
                        </Badge>
                      )}
                    </div>
                    <TaskStrip job={job} />
                    <p className="truncate text-xs text-text-muted">{activeJobSummary(job)}</p>
                  </Card>
                </a>
              );
            })}
          </div>
        )}
      </section>

      <section className="flex flex-col gap-2">
        <SectionHeader title="Pick up where you left off" />
        {chats.length === 0 ? (
          <p className="text-sm text-text-muted">{loading ? "Loading chats…" : "No recent chats."}</p>
        ) : (
          <div className="divide-y divide-line">
            {chats.map((chat) => (
              <ChatRow
                key={`${chat.tool}:${chat.id}`}
                chat={chat}
                waiting={waitingIds.has(chat.id)}
                running={runningKeys.has(chatKey(chat))}
              />
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
