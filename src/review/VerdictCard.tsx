// The right column of the Review tab (T-092): the verdict with its round meter, who wrote and who
// reviewed, and the list of rounds. A verdict is never colour alone: each has an icon and a word.
import { Badge, Button, Card, Icon, Meter, ProviderMark, SectionHeader, StatusDot, toProvider } from "../ui";
import type { Job } from "../jobs/api";
import { RoutedBadge } from "../jobs/RoutedBadge";
import type { ReviewState } from "./api";
import {
  agentName,
  clockTime,
  dismissedCount,
  isCapped,
  latestRound,
  openMust,
  reviewerNote,
  reviewOf,
  roundSummary,
  skipTagText,
  spanText,
  stepSkip,
  timeoutText,
  verdictMark,
  type StateMark,
} from "./display";
import { MarkIcon } from "./MarkIcon";

function AgentLine({ provider, model, role }: { provider: string; model: string; role: string }) {
  const p = toProvider(provider);
  return (
    <div className="flex min-w-0 items-center gap-2 text-[12px]">
      {p && <ProviderMark provider={p} />}
      <span className="font-medium text-text">{agentName(provider)}</span>
      {model && <span className="min-w-0 truncate font-mono text-[11px] text-text-muted">{model}</span>}
      <Badge className="ml-auto">{role}</Badge>
    </div>
  );
}

/** Verdict, round meter, the latest summary, and who wrote and who reviewed. */
export function VerdictCard({
  job,
  onRunReview,
  onStopReview,
  running,
  stopping,
}: {
  job: Job;
  /** Starts the next round; omitted when no round can start. */
  onRunReview?: () => void;
  /** Stops the running round; the button shows only while a reviewer is running. */
  onStopReview?: () => void;
  running?: boolean;
  stopping?: boolean;
}) {
  const r = reviewOf(job);
  const skip = stepSkip(job, "review");
  // The owner skipped the review of the task the gate waits on: a neutral tag, never a verdict.
  const mark: StateMark = skip ? { icon: "x", word: skipTagText("review"), tone: "text-text-muted" } : verdictMark(r);
  const last = latestRound(r);
  const reviewerRound = [...r.rounds].reverse().find((x) => x.reviewerId !== "user");
  const must = openMust(r).length;
  const dismissed = dismissedCount(r);
  const note = reviewerNote(r);
  const approved = last?.verdict === "approved" && !r.override;
  const rounds = r.reviewing ? r.rounds.length + 1 : r.rounds.length;
  return (
    <Card className={`flex flex-col gap-3 p-4 ${approved || !last || skip ? "" : "border-warning/40"}`}>
      <div className="flex items-center justify-between gap-2">
        <h3 className="flex items-center gap-2 text-[13px] font-medium text-text">
          <MarkIcon mark={mark} />
          {mark.word}
        </h3>
      </div>
      <Meter
        value={rounds}
        max={r.config.maxRounds}
        ariaLabel="Review rounds used"
        label="Review rounds"
        format={(v, m) => `Round ${v} of ${m}`}
        dangerAt={isCapped(r) ? 100 : 101}
        warnAt={101}
      />
      <p className="flex items-center gap-1.5 text-[12px] text-text-secondary">
        <Icon name="clock" size={12} className="shrink-0 text-text-muted" />
        Review timeout: <span className="font-mono text-text">{timeoutText(r)}</span>
      </p>
      {skip ? (
        <p className="text-[12px] text-text-secondary">
          You skipped the review of <span className="font-mono">{skip.taskId}</span> at {clockTime(skip.at)}. No
          reviewer looked at this work.
        </p>
      ) : r.override ? (
        <p className="text-[12px] text-text-secondary">
          You accepted this without an approval. Reason: <span className="text-text">{r.override.reason}</span>
        </p>
      ) : (
        last && <p className="text-[13px] text-text">{last.summary}</p>
      )}
      {(must > 0 || dismissed > 0) && (
        <div className="flex flex-wrap gap-1.5">
          {must > 0 && (
            <Badge tone="danger" icon="alert">
              {must} must fix open
            </Badge>
          )}
          {dismissed > 0 && <Badge icon="x">{dismissed} dismissed</Badge>}
        </div>
      )}
      <div className="flex flex-col gap-2">
        {reviewerRound && <AgentLine provider={reviewerRound.provider} model={reviewerRound.model} role="Reviewer" />}
        {r.writerProvider && <AgentLine provider={r.writerProvider} model={r.writerModel ?? ""} role="Writer" />}
        {note && (
          <p className="flex items-center gap-1.5 text-[12px] text-text-secondary">
            <Icon name="check" size={12} className="shrink-0 text-success" />
            {note}
          </p>
        )}
      </div>
      <p className="flex items-start gap-1.5 border-t border-line pt-3 text-[12px] text-text-muted">
        <Icon name="shield" size={12} className="mt-0.5 shrink-0" />
        {skip
          ? `Merging the job into its branch is allowed because you skipped the review.${r.config.qa ? " QA is still checked." : ""}`
          : approved || r.override
            ? "Merging the job into its branch and opening a pull request are allowed by the review."
            : `Task merges into ${job.jobBranch} are blocked until the verdict is Approved.`}
      </p>
      {onRunReview && (
        <Button size="sm" icon="play" busy={running} onClick={onRunReview}>
          {r.rounds.length === 0 ? "Start review" : `Run review round ${r.rounds.length + 1}`}
        </Button>
      )}
      {r.reviewing && onStopReview && (
        <Button size="sm" variant="danger" icon="stop" busy={stopping} onClick={onStopReview}>
          Stop review
        </Button>
      )}
    </Card>
  );
}

/** The writer: who is making the changes, and what it is doing about the open comments. */
export function WriterCard({ job }: { job: Job }) {
  const r = reviewOf(job);
  const task = job.tasks[job.tasks.length - 1];
  const agent = job.agents.find((a) => a.id === task?.assigneeId) ?? null;
  const provider = agent?.provider ?? r.writerProvider;
  const model = agent?.model ?? r.writerModel;
  if (!provider) return null;
  const p = toProvider(provider);
  const fixing = r.comments.filter((c) => c.status === "fixing").length;
  const live = agent?.status === "running";
  return (
    <Card className="flex flex-col gap-2 p-4">
      <div className="flex items-center gap-2">
        {p && <ProviderMark provider={p} />}
        <span className="text-[13px] font-medium text-text">{agentName(provider)}</span>
        {model && <span className="min-w-0 truncate font-mono text-[11px] text-text-muted">{model}</span>}
        <span className="ml-auto text-[11px] text-text-muted">Writer</span>
      </div>
      <StatusDot status={live ? "running" : "idle"} label={live ? "Working" : "Idle"} />
      {task && <p className="truncate text-[12px] text-text-secondary">{task.title}</p>}
      {task?.routedBy && (
        <div className="flex min-w-0 items-center gap-1.5">
          <RoutedBadge info={task.routedBy} />
          <span className="min-w-0 truncate text-[11px] text-text-muted">{task.routedBy.reason}</span>
        </div>
      )}
      {fixing > 0 && (
        <p className="flex items-center gap-1.5 text-[12px] text-text-secondary">
          <Icon name="comment" size={12} className="shrink-0 text-text-muted" />
          Fixing {fixing} open comment{fixing === 1 ? "" : "s"}
        </p>
      )}
    </Card>
  );
}

/** Every review round with its verdict, a one-line count of its comments and how long it took. */
export function RoundsList({ review }: { review: ReviewState }) {
  if (review.rounds.length === 0) return null;
  return (
    <section aria-label="Review rounds" className="flex flex-col gap-2">
      <SectionHeader title="Rounds" as="h3" />
      <ul className="flex flex-col divide-y divide-line overflow-hidden rounded-lg border border-line bg-surface-card">
        {review.rounds.map((round) => {
          const approved = round.verdict === "approved";
          const byUser = round.reviewerId === "user";
          return (
            <li key={round.n} className="flex items-start gap-3 px-4 py-2.5 text-[12px]">
              <span className="w-6 font-mono text-text">R{round.n}</span>
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="flex items-center gap-1.5 text-text">
                  <Icon
                    name={approved ? "check" : "alert"}
                    size={12}
                    className={approved ? "text-success" : "text-warning"}
                  />
                  {approved ? "Approved" : "Changes requested"}
                  {byUser && <span className="text-text-muted">by your comment</span>}
                </span>
                <span className="text-text-muted">{byUser ? round.summary : roundSummary(review, round)}</span>
              </span>
              <span className="font-mono text-[11px] text-text-muted tabular-nums">
                {byUser ? "" : spanText(round.startedAt, round.endedAt)}
              </span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
