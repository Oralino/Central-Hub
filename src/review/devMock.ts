// Stand-in for the `github` Tauri commands so `npm run dev` in a plain browser shows the Review
// tab: a draft to edit, an open PR with a failing check, and a merge that works once all is green.
// Chosen by client.ts only when __TAURI_INTERNALS__ is absent. Nothing here talks to GitHub.
import type { DiffResult } from "../artifacts/api";
import type { CiCheck, Job } from "../jobs/api";
import { getJob, patchMockJob } from "../jobs/devMock";
import type { DiffComment, PrDraft, Sent } from "./api";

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

// A refresh moves the mock forward one step: running checks pass, so a new PR turns green.
export const refreshPrChecks = async (jobId: string): Promise<Job> => {
  const job = await getJob(jobId);
  if (!job.pr || !job.ci) return Promise.reject("This job has no pull request.");
  const checks = job.ci.checks.map((c) =>
    c.state === "running" || c.state === "pending" ? { ...c, state: "pass" as const, durationSecs: 20 } : c,
  );
  return pause(patchMockJob(jobId, { ci: { ...job.ci, checks, overall: overallOf(checks) } }));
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
`;

export const jobDiff = (): Promise<DiffResult> =>
  pause({ isRepo: true, baseLabel: "main", baseCommit: "a84f2c1", diff: SAMPLE_DIFF, truncated: false });
