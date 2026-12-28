// Stand-in for the `github` Tauri commands so `npm run dev` in a plain browser shows the Review
// tab: a draft to edit, an open PR with a failing check, and a merge that works once all is green.
// Chosen by client.ts only when __TAURI_INTERNALS__ is absent. Nothing here talks to GitHub.
import type { DiffResult } from "../artifacts/api";
import type { CiCheck, Job } from "../jobs/api";
import { emitMockEvent, getJob, patchMockJob } from "../jobs/devMock";
import { QA_FAILED_PREFIX, isGateBlockKind } from "../jobs/display";
import type {
  DiffComment,
  GateStep,
  NewComment,
  PrDraft,
  QaRun,
  ReviewComment,
  ReviewRound,
  ReviewState,
  Sent,
} from "./api";
import { gateReasons, gateTask, latestQa, latestVerdict, qaFailureText, reviewOf, reviewPhase } from "./display";
import { QA_COMMANDS, passedRun, seedReviews } from "./mockStates";

const pause = <T>(v: T, ms = 120) => new Promise<T>((r) => setTimeout(() => r(v), ms));

const accounts: Record<string, string> = {};
const key = (p: string) => p.trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();

export const getGithubAccount = (repoPath: string) => pause<string | null>(accounts[key(repoPath)] ?? null, 40);

export const setGithubAccount = (repoPath: string, account: string) => {
  const name = account.trim();
  if (name && !/^[A-Za-z0-9][A-Za-z0-9-]{0,38}$/.test(name))
    return Promise.reject("A GitHub account name has letters, digits and hyphens only, up to 39 characters.");
  if (name) accounts[key(repoPath)] = name;
  else delete accounts[key(repoPath)];
  return pause({ ...accounts }, 40);
};

export const buildPrDraft = async (jobId: string): Promise<PrDraft> => {
  const job = await getJob(jobId);
  return pause({
    title: job.title,
    body: `## Summary\n\n${job.summary ?? job.goal}\n\n## Changes\n\n${job.tasks
      .filter((t) => t.status === "done")
      .map((t) => `- **${t.title}**`)
      .join("\n")}`,
    head: job.jobBranch,
    base: "main",
    account: accounts[key(job.repoPath)] ?? null,
  });
};

export const createPr = async (jobId: string, title: string, body: string): Promise<Job> => {
  const job = await getJob(jobId);
  if (!accounts[key(job.repoPath)]) return Promise.reject("Set the GitHub account for this repository first.");
  return pause(
    patchMockJob(jobId, {
      pr: {
        number: 72,
        url: "https://github.com/acme/invoice-api/pull/72",
        headSha: "c41d0e7",
        base: "main",
        title,
        body,
        state: "open",
      },
      ci: {
        overall: "running",
        updatedAt: Math.floor(Date.now() / 1000),
        sentToAgent: false,
        checks: [
          { name: "Install npm packages", state: "running" },
          { name: "Frontend format", state: "pending" },
        ],
      },
    }),
    400,
  );
};

const overallOf = (checks: CiCheck[]): "none" | "running" | "failing" | "passing" =>
  checks.length === 0
    ? "none"
    : checks.some((c) => c.state === "fail")
      ? "failing"
      : checks.every((c) => c.state === "pass")
        ? "passing"
        : "running";

// A refresh moves the mock forward one step: running checks pass, so a new PR turns green, and
// any unreadable or dismissed state clears as on a real manual refresh.
export const refreshPrChecks = async (jobId: string): Promise<Job> => {
  const job = await getJob(jobId);
  if (!job.pr) return Promise.reject("This job has no pull request.");
  const checks = (job.ci?.checks ?? []).map((c) =>
    c.state === "running" || c.state === "pending" ? { ...c, state: "pass" as const, durationSecs: 20 } : c,
  );
  const pr = { ...job.pr, unreadable: undefined, dismissed: false };
  const ci = job.ci ? { ...job.ci, checks, overall: overallOf(checks) } : job.ci;
  const updated = patchMockJob(jobId, { pr, ci });
  emitMockEvent({ kind: "pr_updated", jobId, pr: updated.pr ?? null, ci: updated.ci ?? null });
  return pause(updated);
};

// Hides an unreadable mock PR from Home and Needs you; refused while readable, matching the core.
export const dismissUnreadablePr = async (jobId: string): Promise<Job> => {
  const job = await getJob(jobId);
  if (!job.pr) return Promise.reject("This job has no pull request.");
  if (!job.pr.unreadable) return Promise.reject("Only an unreadable pull request can be dismissed.");
  const pr = { ...job.pr, dismissed: true };
  const updated = patchMockJob(jobId, { pr });
  emitMockEvent({ kind: "pr_updated", jobId, pr: updated.pr ?? null, ci: updated.ci ?? null });
  return pause(updated);
};

export const prCheckLog = (_jobId: string, check: string) =>
  pause(
    [
      `error: this argument has type \`&String\`, which is a slow clone  (${check})`,
      "  --> src/auth/refresh_lock.rs:41:18",
      "   |",
      "41 |     let key = token.to_string().clone();",
      "   |                                 ^^^^^^^",
      "   = note: `-D clippy::redundant-clone` implied by `-D warnings`",
      "error: could not compile `central-hub` (lib) due to 1 previous error",
    ].join("\n"),
  );

export const sendCiFailureToWorker = async (jobId: string, checkName: string): Promise<Sent> => {
  const job = await getJob(jobId);
  const message =
    `The CI check "${checkName}" failed on the pull request for your branch \`${job.jobBranch}\`.\n\n` +
    `Fix it on the job branch \`${job.jobBranch}\`, run the same checks locally, and push again.`;
  return pause({
    message,
    delivery: { kind: "notDelivered", reason: "The job has finished, so no agent is running that can take a message." },
  });
};

export const sendDiffComments = (_jobId: string, comments: DiffComment[]): Promise<Sent> =>
  pause({
    message: comments.map((c) => `- ${c.path}:${c.line}: ${c.text}`).join("\n"),
    delivery: { kind: "notDelivered", reason: "The job has finished, so no agent is running that can take a message." },
  });

export const mergePr = async (jobId: string): Promise<Job> => {
  const job = await getJob(jobId);
  if (!job.pr || job.ci?.overall !== "passing") return Promise.reject("Merge is locked until every check passes.");
  return pause(patchMockJob(jobId, { pr: { ...job.pr, state: "merged" } }), 400);
};

const SAMPLE_DIFF = `diff --git a/src/auth/middleware.rs b/src/auth/middleware.rs
index 1a2b3c4..5d6e7f8 100644
--- a/src/auth/middleware.rs
+++ b/src/auth/middleware.rs
@@ -10,7 +10,9 @@ pub fn verify(req: &Request) -> Result<Claims, AuthError> {
     let header = req.header("authorization").ok_or(AuthError::Missing)?;
-    let token = header.trim_start_matches("Bearer ");
-    decode(token)
+    let token = header
+        .strip_prefix("Bearer ")
+        .ok_or(AuthError::Malformed)?;
+    decode(token).map_err(AuthError::from)
 }
diff --git a/src/auth/refresh_lock.rs b/src/auth/refresh_lock.rs
index 2b3c4d5..6e7f8a9 100644
--- a/src/auth/refresh_lock.rs
+++ b/src/auth/refresh_lock.rs
@@ -38,5 +38,7 @@ impl RefreshLock {
     pub fn acquire(&self, token: &Token) -> Guard {
-        let key = token.to_string();
-        self.locks.entry(key).or_default().lock()
+        let key = token.to_string();
+        // One refresh per token at a time.
+        let slot = self.locks.entry(key).or_default();
+        slot.lock()
     }
 }
`;

export const jobDiff = (): Promise<DiffResult> =>
  pause({ isRepo: true, baseLabel: "main", baseCommit: "a84f2c1", diff: SAMPLE_DIFF, truncated: false });

// ---- Reviewer and QA gates (T-092) ----------------------------------------------------------
// One job per screen state is seeded (mockStates.ts). A review or QA run started here finishes
// a few seconds later, the next time the tab asks for the state; QA always passes on a re-run.

const RUN_MS = 3500;
const startedAt = new Map<string, number>();
const nowSecs = () => Math.floor(Date.now() / 1000);

const seeds = seedReviews();
for (const [jobId, review] of Object.entries(seeds)) {
  try {
    patchMockJob(jobId, { review });
  } catch {
    // The job is not in the mock list; nothing to seed.
  }
}
if (seeds["job-044"]?.qaRunning) startedAt.set("job-044", Date.now());

async function stateOf(jobId: string): Promise<ReviewState> {
  const job = await getJob(jobId);
  if (!job.review) return Promise.reject("This job has no review state.");
  return job.review;
}

/**
 * Sets or lifts the job's review and QA block the way the core does (`gate_block`): a task waits in Review,
 * nothing else runs, and the gate is not satisfied. Says so in the same live events the core sends.
 */
function syncGate(jobId: string) {
  const job = patchMockJob(jobId, {});
  const review = job.review;
  if (!review || (job.status !== "running" && job.status !== "blocked")) return;
  if (job.blocked && !isGateBlockKind(job.blocked.kind)) return;
  const idle =
    !review.reviewing && !review.qaRunning && !job.tasks.some((t) => t.status === "running" || t.status === "blocked");
  const phase = reviewPhase(job);
  const failed = latestQa(review);
  let next: NonNullable<typeof job.blocked> | null = null;
  if (idle && gateTask(job)?.status === "review") {
    const since = Math.floor(Date.now() / 1000);
    if (phase === "blocked")
      next = {
        kind: "reviewCap",
        reason: `Review used its ${review.config.maxRounds} rounds. Override the verdict or take over.`,
        since,
      };
    else if (phase === "review")
      next = {
        kind: "reviewPending",
        reason: review.rounds.length
          ? "Changed since the last review. Run the review again or skip it."
          : "Ready for review. Run the review or skip it.",
        since,
      };
    else if (phase === "qa")
      next = {
        kind: "qaPending",
        reason:
          failed && !failed.passed && failed.endedAt !== null
            ? `${QA_FAILED_PREFIX}. Run QA again, send the failure to the agent or skip it.`
            : "Ready for QA. Run QA or skip it.",
        since,
      };
  }
  if (next && job.blocked?.kind === next.kind) next = { ...next, since: job.blocked.since };
  const status = next ? "blocked" : "running";
  if (job.status === status && job.blocked?.kind === next?.kind) return;
  const updated = patchMockJob(jobId, { status, blocked: next, updatedAt: Date.now() });
  setTimeout(
    () =>
      emitMockEvent({
        kind: "job_updated",
        jobId,
        status: updated.status,
        jobBranch: updated.jobBranch,
        summary: updated.summary,
        error: updated.error,
        blocked: updated.blocked ?? null,
      }),
    40,
  );
}

const save = (jobId: string, review: ReviewState): ReviewState => {
  const saved = patchMockJob(jobId, { review }).review!;
  setTimeout(() => emitMockEvent({ kind: "review_updated", jobId, review: saved }), 40);
  syncGate(jobId);
  return saved;
};

/** A started run finishes a few seconds later, and the screen hears about it without asking. */
const finishLater = (jobId: string) => {
  startedAt.set(jobId, Date.now());
  setTimeout(() => void getReviewState(jobId).catch(() => undefined), RUN_MS + 80);
};

/** Finishes a running review or QA run once its time is up. */
function advance(jobId: string, review: ReviewState): ReviewState {
  const t = startedAt.get(jobId);
  if (t === undefined || Date.now() - t < RUN_MS) return review;
  startedAt.delete(jobId);
  if (review.reviewing) {
    const n = review.rounds.length + 1;
    const round: ReviewRound = {
      n,
      reviewerId: "code-reviewer",
      provider: "codex",
      model: "gpt-5.5-codex",
      verdict: "approved",
      summary: "The fixes are in and the change reads well. Approved.",
      startedAt: nowSecs() - 4,
      endedAt: nowSecs(),
      baseCommit: "c41d0e7",
    };
    return save(jobId, {
      ...review,
      reviewing: false,
      rounds: [...review.rounds, round],
      comments: review.comments.map((c) => (c.status === "fixing" ? { ...c, status: "fixed" as const } : c)),
    });
  }
  if (review.qaRunning) {
    const run: QaRun = { ...passedRun(latestQa(review)?.n ?? 1, review.rounds.length), startedAt: nowSecs() - 4 };
    return save(jobId, {
      ...review,
      qaRunning: false,
      qaRuns: [...review.qaRuns.slice(0, -1), { ...run, endedAt: nowSecs() }],
    });
  }
  return review;
}

export const getReviewState = async (jobId: string): Promise<ReviewState> =>
  pause(advance(jobId, await stateOf(jobId)), 40);

export const setReviewConfig = async (jobId: string, review: boolean, qa: boolean): Promise<ReviewState> => {
  const job = await getJob(jobId);
  const state = await stateOf(jobId);
  if (job.status === "completed" || job.status === "failed" || job.status === "cancelled")
    return Promise.reject("The job has finished; review and QA can no longer be changed.");
  if (state.reviewing || state.qaRunning) return Promise.reject("Wait for the running review or QA to finish first.");
  return pause(save(jobId, { ...state, config: { ...state.config, review, qa } }));
};

export const startReview = async (jobId: string): Promise<ReviewState> => {
  const state = await stateOf(jobId);
  if (!state.config.review) return Promise.reject("Review is off for this job.");
  if (state.reviewing) return Promise.reject("A review is already running.");
  if (state.rounds.length >= state.config.maxRounds)
    return Promise.reject(`The review used its ${state.config.maxRounds} rounds. Override the verdict or take over.`);
  finishLater(jobId);
  return pause(save(jobId, { ...state, reviewing: true, error: null }));
};

export const stopReview = async (jobId: string): Promise<ReviewState> => {
  const state = await stateOf(jobId);
  if (!state.reviewing) return Promise.reject("No review is running.");
  startedAt.delete(jobId);
  return pause(save(jobId, { ...state, reviewing: false, error: "Review stopped." }));
};

export const addReviewComment = async (jobId: string, comment: NewComment): Promise<ReviewComment> => {
  const state = await stateOf(jobId);
  if (!comment.text.trim()) return Promise.reject("A comment needs some text.");
  const added: ReviewComment = {
    id: `c${state.comments.length + 1}`,
    round: state.rounds.length,
    path: comment.path,
    line: comment.line,
    side: comment.side,
    author: { kind: "user" },
    severity: comment.severity,
    text: comment.text.trim(),
    status: "open",
    replyTo: comment.replyTo ?? null,
  };
  // A comment on an approved review opens it again as a new round (it counts against the cap).
  const reopens = !state.override && latestVerdict(state) === "approved";
  const rounds: ReviewRound[] = reopens
    ? [
        ...state.rounds,
        {
          n: state.rounds.length + 1,
          reviewerId: "user",
          provider: "user",
          model: "",
          verdict: "changesRequested",
          summary: "The owner commented on an approved review, which opens it again.",
          startedAt: nowSecs(),
          endedAt: nowSecs(),
          baseCommit: "",
        },
      ]
    : state.rounds;
  save(jobId, { ...state, rounds, comments: [...state.comments, added] });
  return pause(added);
};

export const dismissReviewComment = async (jobId: string, commentId: string): Promise<ReviewState> => {
  const state = await stateOf(jobId);
  if (!state.comments.some((c) => c.id === commentId))
    return Promise.reject(`The comment '${commentId}' does not exist.`);
  return pause(
    save(jobId, {
      ...state,
      comments: state.comments.map((c) => (c.id === commentId ? { ...c, status: "dismissed" as const } : c)),
    }),
    60,
  );
};

export const overrideReviewVerdict = async (jobId: string, reason: string): Promise<ReviewState> => {
  const state = await stateOf(jobId);
  if (!reason.trim()) return Promise.reject("Overriding the verdict needs a reason.");
  const job = await getJob(jobId);
  if (job.status === "blocked" && job.blocked?.kind === "reviewCap")
    patchMockJob(jobId, { status: "running", blocked: null });
  return pause(save(jobId, { ...state, override: { by: "user", reason: reason.trim(), at: nowSecs() } }));
};

export const startQa = async (jobId: string): Promise<ReviewState> => {
  const state = await stateOf(jobId);
  if (!state.config.qa) return Promise.reject("QA is off for this job.");
  if (state.reviewing || state.qaRunning) return Promise.reject("A review or QA run is already going.");
  const run: QaRun = {
    n: state.qaRuns.length + 1,
    afterRound: state.rounds.length,
    startedAt: nowSecs(),
    endedAt: null,
    passed: false,
    checks: QA_COMMANDS.map(([name, command], i) => ({
      name,
      command,
      state: i === 0 ? ("running" as const) : ("pending" as const),
      exitCode: null,
      durationMs: 0,
      logTail: i === 0 ? "> central-hub@0.1.3 format:check\n> prettier --check src" : "",
    })),
  };
  finishLater(jobId);
  return pause(save(jobId, { ...state, qaRunning: true, qaRuns: [...state.qaRuns, run], error: null }));
};

/** The core's rules for a skip: the step is on, nothing runs, the task waits in Review, QA after review. */
async function skipStep(jobId: string, taskId: string, step: GateStep): Promise<ReviewState> {
  const job = await getJob(jobId);
  const state = reviewOf(job);
  const name = step === "review" ? "Review" : "QA";
  if (job.status === "completed" || job.status === "failed" || job.status === "cancelled")
    return Promise.reject(`The job has finished, so ${name} can no longer be skipped.`);
  if (!(step === "review" ? state.config.review : state.config.qa))
    return Promise.reject(`${name} is off for this job.`);
  if (state.reviewing || state.qaRunning)
    return Promise.reject("A review or QA run is going; wait for it to end or stop it.");
  const task = gateTask(job);
  if (!task || task.id !== taskId || task.status !== "review")
    return Promise.reject(`Task '${taskId}' is not waiting for ${name}, so there is nothing to skip.`);
  if (step === "qa" && phaseOpenForReview(job))
    return Promise.reject("review pending: QA can be skipped once the review is approved or skipped.");
  const skips = state.skips ?? [];
  if (skips.some((s) => s.step === step && s.taskId === taskId)) return state;
  return pause(save(jobId, { ...state, skips: [...skips, { step, taskId, by: "user", at: nowSecs() }] }));
}

const phaseOpenForReview = (job: Job) => {
  const phase = reviewPhase(job);
  return phase === "review" || phase === "blocked";
};

export const skipReview = (jobId: string, taskId: string) => skipStep(jobId, taskId, "review");
export const skipQa = (jobId: string, taskId: string) => skipStep(jobId, taskId, "qa");

export const sendQaFailureToWorker = async (jobId: string): Promise<Sent> => {
  const state = await stateOf(jobId);
  const check = latestQa(state)?.checks.find((c) => c.state === "fail");
  if (!check) return Promise.reject("The latest QA run has no failing check.");
  const job = await getJob(jobId);
  return pause({
    message: qaFailureText(job.tasks[job.tasks.length - 1]?.branch ?? null, check),
    delivery: { kind: "assigned", taskId: "t-03" },
  });
};

export const completeJobAfterReview = async (jobId: string): Promise<Job> => {
  const job = await getJob(jobId);
  const reasons = gateReasons(job);
  if (reasons.length) return Promise.reject(`review pending: ${reasons.join(" ")}`);
  return pause(
    patchMockJob(jobId, {
      status: "completed",
      summary: job.summary ?? "Reviewed and checked; finished by the owner.",
    }),
    300,
  );
};
