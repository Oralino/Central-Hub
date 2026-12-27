// Home tab for the phone web app (T-188). Shows a greeting, waiting count with CTA to Needs you,
// active build jobs with a task progress strip, and recent chats from the PC's real chat index.
import type { ChatIndex, ChatSummary } from "../chats/api";
import type { Job } from "../jobs/api";
import { formatAge } from "../lib/time";
import { Badge, Button, Card, Icon, ProviderMark, SectionHeader, toProvider } from "../ui";

function greeting(): string {
  const hour = new Date().getHours();
  if (hour < 12) return "Good morning";
  if (hour < 18) return "Good afternoon";
  return "Good evening";
}

function folderBasename(folder: string | null): string {
  if (!folder) return "No project";
  const parts = folder.replace(/\\/g, "/").split("/").filter(Boolean);
  return parts[parts.length - 1] ?? folder;
}

/** Flattens folders and loose chats into the newest items first for the Home list. */
function recentChats(index: ChatIndex | null, limit = 5): ChatSummary[] {
  if (!index) return [];
  const all: ChatSummary[] = [...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats)), ...index.loose];
  return all.sort((a, b) => b.updatedMs - a.updatedMs).slice(0, limit);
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
  loading,
  onNavigate,
}: {
  needsCount: number;
  jobs: Job[];
  chatIndex: ChatIndex | null;
  loading: boolean;
  onNavigate: (tab: "home" | "chats" | "jobs" | "needs" | "more") => void;
}) {
  const runningJobs = jobs.filter((j) => j.status === "running" || j.status === "blocked" || j.status === "pending");
  const chats = recentChats(chatIndex, 4);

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
                  href="#/jobs"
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
            {chats.map((chat) => {
              const provider = toProvider(chat.groupTool ?? chat.tool) ?? "hub";
              return (
                <a
                  key={`${chat.tool}:${chat.id}`}
                  href="#/chats"
                  className="flex min-h-14 items-center gap-3 py-2.5 text-inherit no-underline active:bg-surface-raised"
                >
                  <ProviderMark provider={provider} size="md" />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-sm text-text">{chat.title}</div>
                    <div className="truncate text-xs text-text-muted">{folderBasename(chat.folder)}</div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1.5 text-xs text-text-muted">
                    <span className="font-mono tabular-nums">{formatAge(chat.updatedMs)}</span>
                    <Icon name="chev-r" size={14} />
                  </div>
                </a>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
}
