// Stand-in for the orchestrator Tauri commands so `npm run dev` in a plain browser shows
// a live job, task board, agent list, and streaming log. Chosen by client.ts only when
// __TAURI_INTERNALS__ is absent.
import type { Job, JobEvent, StartJobRequest, Task } from "./api";
import { isGatePromptKind } from "./display";
import { MOCK_GATE_JOB, mockGateParam } from "./mockGate";

const pause = <T>(v: T, ms = 100) => new Promise<T>((r) => setTimeout(() => r(v), ms));

const handlers = new Set<(e: JobEvent) => void>();
const emit = (e: JobEvent) => handlers.forEach((h) => h(e));

/** Lets the review mock say what changed the way the core does: as a live job event. */
export const emitMockEvent = emit;

let jobSeq = 42;
const minutes = (n: number) => n * 60_000;

const initialJob: Job = {
  id: "job-042",
  title: "Add OAuth token refresh and retry queue",
  goal: "Add automatic OAuth token refresh with a bounded retry queue and integration tests.",
  repoPath: "C:\\Projects\\invoice-api",
  jobBranch: "hub/job-042",
  status: "running",
  rosterName: "Default team",
  orchestratorModel: "claude-opus-5-5",
  // Started from the first chat of the mock project, so that chat's Team row shows it (T-084).
  chatId: "claudeCode-0",
  totalUsage: {
    inputTokens: 142_000,
    outputTokens: 42_200,
    cacheReadTokens: 64_000,
    apiCostUsd: 0.48,
  },
  summary: null,
  error: null,
  createdAt: Date.now() - minutes(34),
  updatedAt: Date.now() - 5_000,
  agents: [
    {
      id: "orchestrator",
      role: "Assistant",
      provider: "claudeCode",
      model: "claude-opus-5-5",
      status: "running",
      currentTaskId: "t-04",
      usage: { inputTokens: 32_000, outputTokens: 8_400, apiCostUsd: 0 },
    },
    {
      id: "a1",
      role: "Backend #1",
      provider: "claudeCode",
      model: "claude-sonnet-5-5",
      status: "running",
      currentTaskId: "t-05",
      usage: { inputTokens: 48_000, outputTokens: 14_100, apiCostUsd: 0 },
    },
    {
      id: "a3",
      role: "Code reviewer",
      provider: "anthropicApi",
      model: "claude-opus-5-5",
      status: "running",
      currentTaskId: "t-06",
      usage: { inputTokens: 28_000, outputTokens: 8_200, apiCostUsd: 0.48 },
    },
    {
      id: "a2",
      role: "UI builder",
      provider: "antigravity",
      model: "gemini-4-neon",
      status: "done",
      currentTaskId: "t-04",
      usage: { inputTokens: 16_000, outputTokens: 5_300, apiCostUsd: 0 },
    },
    {
      id: "a5",
      role: "Local tester",
      provider: "strata",
      model: "qwen3-coder",
      status: "done",
      currentTaskId: "t-02",
      usage: { inputTokens: 11_000, outputTokens: 3_800, apiCostUsd: 0 },
    },
    {
      id: "a4",
      role: "Quick fixer",
      provider: "ollama",
      model: "qwen2.5-coder:14b",
      status: "idle",
      currentTaskId: null,
      usage: { inputTokens: 4_000, outputTokens: 1_400, apiCostUsd: 0 },
    },
    {
      id: "a6",
      role: "Docs helper",
      provider: "freeLlmApi",
      model: "free-coder",
      status: "idle",
      currentTaskId: null,
      usage: { inputTokens: 3_000, outputTokens: 1_000, apiCostUsd: 0 },
    },
  ],
  tasks: [
    {
      id: "t-07",
      title: "Add CLI integration test for expired token",
      description: "Verify expired tokens trigger refresh before failing the request.",
      assigneeId: "a1",
      assigneeRole: "Backend #1",
      status: "queued",
      branch: null,
      worktreePath: null,
      summary: null,
      reviewNote: null,
      mergedCommit: null,
      usage: {},
      routedBy: { source: "default", reason: "default: first idle writer" },
      createdAt: Date.now() - minutes(30),
      updatedAt: Date.now() - minutes(30),
    },
    {
      id: "t-08",
      title: "Update OpenAPI schema docs",
      description: "Document refresh endpoint responses and retry headers.",
      assigneeId: "a6",
      assigneeRole: "Docs helper",
      status: "queued",
      branch: null,
      worktreePath: null,
      summary: null,
      reviewNote: null,
      mergedCommit: null,
      usage: {},
      routedBy: {
        source: "rule",
        ruleId: "docs",
        ruleName: "Docs and README",
        reason: "matched kind docs",
        reviewer: "code-reviewer",
      },
      createdAt: Date.now() - minutes(29),
      updatedAt: Date.now() - minutes(29),
    },
    {
      id: "t-05",
      title: "Implement exponential backoff retry queue",
      description: "Bounded queue with jittered backoff and cancellation support.",
      assigneeId: "a1",
      assigneeRole: "Backend #1",
      status: "running",
      branch: "hub/job-042-t-05",
      worktreePath: "C:\\Temp\\hub\\job-042\\t-05",
      held: false,
      takeoverable: true,
      summary: null,
      reviewNote: null,
      mergedCommit: null,
      usage: { inputTokens: 24_000, outputTokens: 7_200 },
      routedBy: { source: "explicit", reason: "agentId given by the orchestrator" },
      createdAt: Date.now() - minutes(11),
      updatedAt: Date.now() - 10_000,
    },
    {
      id: "t-06",
      title: "Audit token refresh locking for race conditions",
      description: "Check concurrent callers against refresh mutex and error paths.",
      assigneeId: "a3",
      assigneeRole: "Code reviewer",
      status: "running",
      branch: "hub/job-042-t-06",
      worktreePath: "C:\\Temp\\hub\\job-042\\t-06",
      // An API agent runs inside the app: nothing to hold.
      held: false,
      takeoverable: false,
      summary: null,
      reviewNote: null,
      mergedCommit: null,
      usage: { inputTokens: 18_000, outputTokens: 5_100, apiCostUsd: 0.31 },
      routedBy: { source: "explicit", reason: "role 'Code reviewer' given by the orchestrator" },
      createdAt: Date.now() - minutes(9),
      updatedAt: Date.now() - 8_000,
    },
    {
      id: "t-04",
      title: "Render token expiry banner in client status bar",
      description: "Show warning state when token refresh fails after max retries.",
      assigneeId: "a2",
      assigneeRole: "UI builder",
      status: "review",
      branch: "hub/job-042-t-04",
      worktreePath: "C:\\Temp\\hub\\job-042\\t-04",
      held: false,
      takeoverable: true,
      summary: "Added TokenExpiryBanner component and unit tests.",
      reviewNote: null,
      mergedCommit: null,
      usage: { inputTokens: 16_000, outputTokens: 5_300 },
      routedBy: {
        source: "rule",
        ruleId: "ui",
        ruleName: "UI and styling",
        reason: "matched path src/**/*.tsx",
      },
      createdAt: Date.now() - minutes(26),
      updatedAt: Date.now() - minutes(6),
    },
    {
      id: "t-01",
      title: "Add refresh token storage adapter",
      description: "Persist refresh token metadata behind storage trait.",
      assigneeId: "a1",
      assigneeRole: "Backend #1",
      status: "done",
      branch: "hub/job-042-t-01",
      worktreePath: null,
      summary: "Implemented adapter and tests.",
      reviewNote: "Approved",
      mergedCommit: "c3e91a2",
      usage: { inputTokens: 14_000, outputTokens: 4_100 },
      routedBy: {
        source: "rule",
        ruleId: "auth",
        ruleName: "Auth and login",
        reason: "matched keyword 'token'",
        reviewer: "code-reviewer",
      },
      createdAt: Date.now() - minutes(33),
      updatedAt: Date.now() - minutes(22),
    },
    {
      id: "t-02",
      title: "Create mock OAuth test fixture server",
      description: "Local HTTP fixture simulating token expiry and 429 responses.",
      assigneeId: "a5",
      assigneeRole: "Local tester",
      status: "done",
      branch: "hub/job-042-t-02",
      worktreePath: null,
      summary: "14 fixture tests passing.",
      reviewNote: "Approved",
      mergedCommit: "7b210f9",
      usage: { inputTokens: 11_000, outputTokens: 3_800 },
      routedBy: { source: "explicit", reason: "agentId given by the orchestrator" },
      createdAt: Date.now() - minutes(32),
      updatedAt: Date.now() - minutes(18),
    },
    {
      id: "t-03",
      title: "Wire token expiry timestamp into auth state",
      description: "Track expiry epoch in AuthState and refresh threshold.",
      assigneeId: "a1",
      assigneeRole: "Backend #1",
      status: "done",
      branch: "hub/job-042-t-03",
      worktreePath: null,
      summary: "Wired expiry field cleanly.",
      reviewNote: "Approved",
      mergedCommit: "a84f2c1",
      usage: { inputTokens: 10_000, outputTokens: 2_800 },
      routedBy: { source: "default", reason: "default: first idle writer" },
      createdAt: Date.now() - minutes(21),
      updatedAt: Date.now() - minutes(12),
    },
  ],
};

// Finished jobs from earlier in the session, so the job list and its filters have content.
function pastJob(
  id: string,
  title: string,
  status: Job["status"],
  endedMinutesAgo: number,
  durationMinutes: number,
  taskStatuses: Job["tasks"][number]["status"][],
  apiCostUsd: number,
): Job {
  const endedAt = Date.now() - minutes(endedMinutesAgo);
  const startedAt = endedAt - minutes(durationMinutes);
  return {
    ...structuredClone(initialJob),
    id,
    title,
    goal: title,
    jobBranch: `hub/${id}`,
    status,
    totalUsage: { inputTokens: 90_000, outputTokens: 21_000, apiCostUsd },
    error: status === "failed" ? "Task t-03 failed its tests twice." : null,
    summary: status === "completed" ? `${title}: merged into hub/${id}.` : null,
    createdAt: startedAt,
    updatedAt: endedAt,
    agents: initialJob.agents.map((a) => ({
      ...a,
      status: a.id === "orchestrator" ? "done" : "idle",
      currentTaskId: null,
    })),
    tasks: taskStatuses.map((taskStatus, i) => ({
      ...structuredClone(initialJob.tasks[0]),
      id: `t-0${i + 1}`,
      title: `Step ${i + 1} of ${title.toLowerCase()}`,
      status: taskStatus,
      assigneeId: "a1",
      createdAt: startedAt + minutes(i * 4),
      updatedAt: startedAt + minutes(i * 4 + 3),
    })),
  };
}

// Jobs waiting for the owner (T-090): one with a blocked task (a worker's approval), one blocked
// on itself (the review-round cap). The "Needs you" mock lists the same two.
function blockedJob(
  id: string,
  title: string,
  chatId: string | null,
  taskStatuses: Job["tasks"][number]["status"][],
  blocked: NonNullable<Job["blocked"]>,
  blockedTaskIndex: number | null,
): Job {
  const startedAt = Date.now() - minutes(22);
  const base = pastJob(id, title, "running", 0, 22, taskStatuses, 0.4);
  const tasks = base.tasks.map((t, i) =>
    i === blockedTaskIndex
      ? {
          ...t,
          status: "blocked" as const,
          blocked,
          held: false,
          takeoverable: true,
          worktreePath: `C:\\Temp\\hub\\${id}\\${t.id}`,
          updatedAt: blocked.since * 1000,
        }
      : t,
  );
  return {
    ...base,
    status: "blocked",
    blocked,
    chatId,
    summary: null,
    error: null,
    createdAt: startedAt,
    updatedAt: blocked.since * 1000,
    agents: initialJob.agents.map((a) => ({
      ...a,
      status: a.id === "orchestrator" || a.id === "a1" ? "running" : "idle",
      currentTaskId: null,
    })),
    tasks,
  };
}

const nowSecs = () => Math.floor(Date.now() / 1000);

// Jobs for the "Waiting for you" states (mockGate.ts): one task finished into Review, nothing running,
// so the review or QA prompt is the only thing left. Their review state is seeded in review/mockStates.ts.
function gateJob(
  id: string,
  title: string,
  status: Job["status"],
  blocked: Job["blocked"],
  waitedMinutes: number,
): Job {
  const base = pastJob(id, title, "running", 0, 20, ["review"], 0.3);
  const since = nowSecs() - waitedMinutes * 60;
  return {
    ...base,
    status,
    blocked: blocked ? { ...blocked, since } : null,
    chatId: null,
    summary: null,
    error: null,
    updatedAt: status === "blocked" ? since * 1000 : Date.now(),
    agents: base.agents.map((a) => ({
      ...a,
      status: a.id === "orchestrator" ? "running" : "idle",
      currentTaskId: null,
    })),
  };
}

const gateJobs = (): Job[] => [
  gateJob(
    "job-050",
    "Hide projects from the sidebar",
    "blocked",
    rb("reviewPending", "Ready for review. Run the review or skip it."),
    7,
  ),
  gateJob(
    "job-051",
    "Show token counts in the job list",
    "blocked",
    rb("qaPending", "Ready for QA. Run QA or skip it."),
    2,
  ),
  gateJob(
    "job-052",
    "Fix the usage export header",
    "blocked",
    rb("qaPending", "QA failed. Run QA again, send the failure to the agent or skip it."),
    3,
  ),
  gateJob(
    "job-053",
    "Remember the last open tab",
    "blocked",
    rb("reviewPending", "Changed since the last review. Run the review again or skip it."),
    1,
  ),
  gateJob("job-054", "Group the roster by provider", "blocked", rb("qaPending", "Ready for QA. Run QA or skip it."), 1),
  gateJob(
    "job-055",
    "Sort the Needs you inbox",
    "blocked",
    rb(
      "reviewPending",
      "Ready for review. Run the review or skip it. The hub closed, so the agent stopped; cancel the job or start a new one.",
    ),
    9,
  ),
  gateJob(
    "job-056",
    "Add a theme preview",
    "blocked",
    rb("readyToFinish", "Nothing is left to check. Finish the job to merge the work."),
    0,
  ),
];

function rb(kind: "reviewPending" | "qaPending" | "readyToFinish", reason: string): NonNullable<Job["blocked"]> {
  return { kind, reason, since: 0 };
}

let jobs: Job[] = [
  structuredClone(initialJob),
  blockedJob(
    "job-044",
    "Harden the webhook receiver",
    "claudeCode-1",
    ["done", "blocked", "running"],
    { kind: "approval", reason: "Wants to run a command: git push origin hub/job-044", since: nowSecs() - 7 * 60 },
    1,
  ),
  blockedJob(
    "job-045",
    "Migrate invoice totals to cents",
    null,
    ["done", "review"],
    {
      kind: "reviewCap",
      reason: "3 review rounds used on t-01; decide whether to accept it or try another approach.",
      since: nowSecs() - 3 * 60,
    },
    null,
  ),
  // A QA worker whose commands the saved worker mode refused: blocked on a permission refusal.
  blockedJob(
    "job-048",
    "Run the QA checks on invoice totals",
    null,
    ["done", "blocked"],
    {
      kind: "permission",
      reason:
        '4 steps refused in "File edits" mode. Change the mode in Settings > Build-job workers, or allow full access for this task only. Refused: Bash npm test; Bash cargo build; Bash npm run lint',
      since: nowSecs() - 5 * 60,
    },
    1,
  ),
  // Running with its review approved and one QA check failing (Review tab, T-092).
  pastJob("job-046", "Cache the rate-card lookups", "running", 0, 15, ["done", "review"], 0.2),
  // Running with a reviewer reading round 2 now, so the Stop review button shows (T-092).
  pastJob("job-047", "Paginate the audit log", "running", 0, 9, ["done", "review"], 0.14),
  pastJob("job-041", "Webhook retry tests", "completed", 120, 18, ["done", "done", "done"], 0.32),
  pastJob(
    "job-039",
    "Refactor auth middleware",
    "completed",
    60 * 26,
    41,
    ["done", "done", "done", "done", "done"],
    11.4,
  ),
  pastJob("job-037", "Migrate billing tables", "failed", 60 * 72, 22, ["done", "done", "failed", "queued"], 8.9),
  // The owner cancelled the QA task: the job is failed, never done, and the error names the task.
  {
    ...pastJob("job-049", "Run the QA checks on invoice totals", "failed", 25, 14, ["done", "cancelled"], 0.31),
    error: "Not finished: t-02 (Step 2 of run the qa checks on invoice totals) was cancelled.",
    summary: "The first step is merged. The QA run was cancelled before it finished.",
  },
  pastJob(
    "job-035",
    "Gym app onboarding flow",
    "completed",
    60 * 120,
    35,
    ["done", "done", "done", "done", "done", "done"],
    9.75,
  ),
];

// Pull request loop (T-091): job-039 has an open PR whose CI fails on one check; job-041 is
// finished with no PR yet, so the Review tab shows both screens.
jobs = jobs.map((j) =>
  j.id === "job-039"
    ? {
        ...j,
        pr: {
          number: 71,
          url: "https://github.com/acme/invoice-api/pull/71",
          headSha: "9f3c2ab",
          base: "main",
          title: j.title,
          body: "## Summary\n\nRefactor auth middleware.\n",
          state: "open",
        },
        ci: {
          overall: "failing",
          updatedAt: nowSecs() - 40,
          sentToAgent: false,
          checks: [
            { name: "Install npm packages", state: "pass", durationSecs: 22 },
            { name: "Frontend format", state: "pass", durationSecs: 8 },
            { name: "Frontend lint", state: "pass", durationSecs: 31 },
            { name: "Typecheck and build frontend", state: "pass", durationSecs: 64 },
            { name: "Rust format", state: "pass", durationSecs: 5 },
            { name: "Rust lint", state: "fail", durationSecs: 118 },
            { name: "Rust tests", state: "notRun" },
          ],
        },
      }
    : j,
);

// `?mock=<state>` adds the gate jobs and puts the chosen one first, so the Jobs screen opens on it.
{
  const mock = mockGateParam();
  if (mock) {
    jobs = [...jobs, ...gateJobs()];
    const first = mock === "all" || mock === "needs-you" ? "job-050" : MOCK_GATE_JOB[mock];
    jobs = [...jobs.filter((j) => j.id === first), ...jobs.filter((j) => j.id !== first)];
  }
}

/** The review and QA prompts of the mock jobs, as the "Needs you" mock lists them. */
export function gatePromptRows() {
  return jobs.flatMap((job) => {
    const blocked = job.status === "blocked" ? job.blocked : null;
    const task = [...job.tasks].reverse().find((t) => t.status === "review");
    return blocked && isGatePromptKind(blocked.kind) && task
      ? [{ jobId: job.id, jobTitle: job.title, task: structuredClone(task), blocked: structuredClone(blocked) }]
      : [];
  });
}

/** Changes one mock job and returns it (the Review tab's mock uses this to open and merge the PR). */
export function patchMockJob(jobId: string, patch: Partial<Job>): Job {
  const found = jobs.find((j) => j.id === jobId);
  if (!found) throw `Job "${jobId}" not found.`;
  Object.assign(found, patch);
  return structuredClone(found);
}

function cloneJob(job: Job): Job {
  return structuredClone(job);
}

export const listJobs = () => pause(jobs.map(cloneJob));

export const getJob = (jobId: string): Promise<Job> => {
  const found = jobs.find((j) => j.id === jobId);
  if (!found) return Promise.reject(`Job "${jobId}" not found.`);
  return pause(cloneJob(found));
};

export const startJob = (request: StartJobRequest): Promise<Job> => {
  const num = String(++jobSeq).padStart(3, "0");
  const id = `job-${num}`;
  const now = Date.now();
  const title = request.title?.trim() || request.goal.trim().slice(0, 72) || `Build job ${num}`;
  const agents = [
    {
      id: "orchestrator",
      role: "Assistant",
      provider: request.orchestratorProvider || "claudeCode",
      model: request.orchestratorModel || "claude-opus-5-5",
      status: "running" as const,
      currentTaskId: "t-01",
      usage: {},
    },
    ...request.workers.map((w, idx) => ({
      id: w.id || `w-${idx + 1}`,
      role: w.role,
      provider: w.provider,
      model: w.model,
      status: idx === 0 ? ("running" as const) : ("idle" as const),
      currentTaskId: idx === 0 ? "t-01" : null,
      usage: {},
    })),
  ];

  const firstWorker = agents[1] ?? agents[0];
  const created: Job = {
    id,
    title,
    goal: request.goal,
    repoPath: request.repoPath,
    jobBranch: `hub/${id}`,
    status: "running",
    rosterName: request.rosterName || "Default team",
    orchestratorModel: request.orchestratorModel || "claude-opus-5-5",
    chatId: request.chatId ?? null,
    totalUsage: { inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, apiCostUsd: 0 },
    summary: null,
    error: null,
    createdAt: now,
    updatedAt: now,
    agents,
    tasks: [
      {
        id: "t-01",
        title: "Plan tasks and prepare isolated worktrees",
        description: request.goal,
        assigneeId: firstWorker.id,
        assigneeRole: firstWorker.role,
        status: "running",
        branch: `hub/${id}-t-01`,
        worktreePath: null,
        summary: null,
        reviewNote: null,
        mergedCommit: null,
        usage: {},
        createdAt: now,
        updatedAt: now,
      },
    ],
  };

  jobs = [created, ...jobs];
  setTimeout(() => {
    emit({
      kind: "job_updated",
      jobId: id,
      status: "running",
      jobBranch: created.jobBranch,
      summary: null,
      error: null,
    });
    emit({
      kind: "agent_log",
      jobId: id,
      agentId: "orchestrator",
      taskId: null,
      event: {
        kind: "tool_use",
        tool: "hub",
        detail: `Created job branch hub/${id} from HEAD. Dispatching initial tasks.`,
      },
    });
  }, 120);

  return pause(cloneJob(created), 120);
};

export const cancelJob = (jobId: string): Promise<Job> => {
  const job = jobs.find((j) => j.id === jobId);
  if (!job) return Promise.reject(`Job "${jobId}" not found.`);
  job.status = "cancelled";
  job.updatedAt = Date.now();
  job.agents = job.agents.map((a) => (a.status === "running" ? { ...a, status: "cancelled" } : a));
  const snap = cloneJob(job);
  setTimeout(() => {
    emit({
      kind: "job_updated",
      jobId,
      status: "cancelled",
      jobBranch: snap.jobBranch,
      summary: snap.summary,
      error: snap.error,
    });
    emit({
      kind: "agent_log",
      jobId,
      agentId: "orchestrator",
      taskId: null,
      event: {
        kind: "tool_use",
        tool: "hub",
        detail: "Job cancelled. Terminated active worker processes and cleaned worktrees.",
      },
    });
  }, 60);
  return pause(snap, 80);
};

export const cancelAgent = (jobId: string, agentId: string): Promise<Job> => {
  const job = jobs.find((j) => j.id === jobId);
  if (!job) return Promise.reject(`Job "${jobId}" not found.`);
  let updatedAgent = job.agents.find((a) => a.id === agentId);
  if (!updatedAgent) return Promise.reject(`Agent "${agentId}" not found.`);
  updatedAgent = { ...updatedAgent, status: "cancelled" };
  job.agents = job.agents.map((a) => (a.id === agentId ? updatedAgent! : a));
  job.updatedAt = Date.now();
  const snap = cloneJob(job);
  setTimeout(() => {
    emit({ kind: "agent_updated", jobId, agent: { ...updatedAgent! } });
    emit({
      kind: "agent_log",
      jobId,
      agentId,
      taskId: null,
      event: { kind: "tool_use", tool: "hub", detail: "Stopped by owner. Worker process tree terminated." },
    });
  }, 50);
  return pause(snap, 80);
};

/** Holds or releases a mock worker, and says so the way the core does: a `task_updated` event. */
function setHeld(jobId: string, taskId: string, held: boolean): Promise<Task> {
  const job = jobs.find((j) => j.id === jobId);
  const task = job?.tasks.find((t) => t.id === taskId);
  if (!job || !task) return Promise.reject(`Task "${taskId}" not found.`);
  if (held) {
    if (task.takeoverable === false) {
      return Promise.reject("This agent runs inside the app, so there is no separate process to hold.");
    }
    if (task.status !== "running" && task.status !== "blocked") {
      return Promise.reject("That worker is not running, so there is nothing to hold.");
    }
    if (!task.worktreePath) return Promise.reject("That task has no folder yet.");
  }
  task.held = held;
  task.updatedAt = Date.now();
  const snap = structuredClone(task);
  setTimeout(() => emit({ kind: "task_updated", jobId, task: snap }), 40);
  return pause(structuredClone(task), 80);
}

/** The blocked tasks of the mock jobs, as the "Needs you" mock lists them. */
export function blockedTaskRows() {
  return jobs.flatMap((job) =>
    job.status === "blocked"
      ? job.tasks
          .filter((t) => t.status === "blocked" && t.blocked)
          .map((t) => ({ jobId: job.id, jobTitle: job.title, task: structuredClone(t) }))
      : [],
  );
}

/** Open, non-dismissed pull requests marked unreadable in the mock, for the "Needs you" mock. */
export function unreadablePrRows() {
  return jobs.flatMap((job) =>
    job.pr && job.pr.state === "open" && !job.pr.dismissed && job.pr.unreadable
      ? [
          {
            jobId: job.id,
            jobTitle: job.title,
            prNumber: job.pr.number,
            reason: job.pr.unreadable,
            updatedAt: typeof job.updatedAt === "number" ? Math.floor(job.updatedAt / 1000) : nowSecs(),
          },
        ]
      : [],
  );
}

/** After a task's block changed: the job is blocked while any task is, and says so in an event. */
function settleMockJob(job: Job) {
  const still = job.tasks.find((t) => t.status === "blocked" && t.blocked);
  job.status = still ? "blocked" : "running";
  job.blocked = still?.blocked ?? null;
  job.updatedAt = Date.now();
  setTimeout(
    () =>
      emit({
        kind: "job_updated",
        jobId: job.id,
        status: job.status,
        jobBranch: job.jobBranch,
        summary: job.summary,
        error: job.error,
        blocked: job.blocked ?? null,
      }),
    60,
  );
}

function blockedMockTask(jobId: string, taskId: string): { job: Job; task: Task } {
  const job = jobs.find((j) => j.id === jobId);
  const task = job?.tasks.find((t) => t.id === taskId);
  if (!job || !task) throw `Task "${taskId}" not found.`;
  if (task.status !== "blocked" || !task.blocked) throw "This task is not blocked.";
  if (task.blocked.kind === "approval") throw "This task waits for an approval. Answer it in Needs you instead.";
  return { job, task };
}

/** Runs a blocked mock task again: a fresh task takes its place and finishes into Review a moment later. */
export const retryBlockedTask = (jobId: string, taskId: string, allowFullAccess: boolean): Promise<Task> => {
  try {
    const { job, task } = blockedMockTask(jobId, taskId);
    if (allowFullAccess && task.blocked?.kind !== "permission") {
      throw "Full access can only be allowed for a task blocked on a permission refusal.";
    }
    const now = Date.now();
    const fresh: Task = {
      ...structuredClone(task),
      id: `t-${String(job.tasks.length + 1).padStart(2, "0")}`,
      status: "running",
      blocked: null,
      summary: null,
      held: false,
      takeoverable: true,
      createdAt: now,
      updatedAt: now,
    };
    task.status = "failed";
    task.summary = `Retried as ${fresh.id}`;
    task.blocked = null;
    task.held = false;
    task.updatedAt = now;
    job.tasks.push(fresh);
    const oldSnap = structuredClone(task);
    const freshSnap = structuredClone(fresh);
    setTimeout(() => {
      emit({ kind: "task_updated", jobId, task: oldSnap });
      emit({ kind: "task_updated", jobId, task: freshSnap });
    }, 40);
    settleMockJob(job);
    setTimeout(() => {
      fresh.status = "review";
      fresh.summary = allowFullAccess ? "Ran every check with full access: all passing." : "Ran the checks.";
      fresh.takeoverable = false;
      fresh.updatedAt = Date.now();
      emit({ kind: "task_updated", jobId, task: structuredClone(fresh) });
    }, 2500);
    return pause(structuredClone(fresh), 80);
  } catch (err) {
    return Promise.reject(err);
  }
};

/** Lifts a mock task's block; a permission block goes back to Review, any other to Running. */
export const dismissBlockedTask = (jobId: string, taskId: string): Promise<Task> => {
  try {
    const { job, task } = blockedMockTask(jobId, taskId);
    task.status = task.blocked?.kind === "permission" ? "review" : "running";
    task.blocked = null;
    task.updatedAt = Date.now();
    const snap = structuredClone(task);
    setTimeout(() => emit({ kind: "task_updated", jobId, task: snap }), 40);
    settleMockJob(job);
    return pause(structuredClone(task), 80);
  } catch (err) {
    return Promise.reject(err);
  }
};

export const jobTakeOver = (jobId: string, taskId: string) => setHeld(jobId, taskId, true);
export const jobHandBack = (jobId: string, taskId: string) => setHeld(jobId, taskId, false);

export const onJobEvent = (handler: (event: JobEvent) => void): Promise<() => void> => {
  handlers.add(handler);
  return Promise.resolve(() => {
    handlers.delete(handler);
  });
};

export const pickFolder = () => pause<string | null>("C:\\Projects\\invoice-api");
