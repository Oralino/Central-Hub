// Mock review state of each dev-mock job, one per screen state of the Review tab (T-092):
// job-042 changes requested, job-044 QA running, job-046 QA failed, job-041 ready for a PR,
// job-039 PR open, job-045 blocked after 3 rounds, job-035 review and QA off. Used by
// devMock.ts only; nothing here is real data.
import type { QaCheck, QaRun, ReviewComment, ReviewRound, ReviewState } from "./api";

const now = () => Math.floor(Date.now() / 1000);
const ago = (minutes: number) => now() - minutes * 60;

const REVIEWER = { id: "code-reviewer", provider: "codex", model: "gpt-5.5-codex" } as const;
const WRITER = { provider: "claudeCode", model: "claude-sonnet-5-5" } as const;

const MW = "src/auth/middleware.rs";
const RL = "src/auth/refresh_lock.rs";
const RC = "src/billing/rate_card.rs";
const TT = "src/billing/totals.rs";
const RUNNING_LOG =
  "   Compiling central-hub v0.1.3\n   Checking central-hub (lib)\n   Checking central-hub (lib test)";

const round = (n: number, verdict: ReviewRound["verdict"], summary: string, endedMinAgo: number): ReviewRound => ({
  n,
  reviewerId: REVIEWER.id,
  provider: REVIEWER.provider,
  model: REVIEWER.model,
  verdict,
  summary,
  startedAt: ago(endedMinAgo + 3),
  endedAt: ago(endedMinAgo),
  baseCommit: "a84f2c1",
});

const comment = (
  id: string,
  n: number,
  path: string,
  line: number,
  by: "agent" | "user",
  severity: ReviewComment["severity"],
  status: ReviewComment["status"],
  text: string,
): ReviewComment => ({
  id,
  round: n,
  path,
  line,
  side: "new",
  author: by === "agent" ? { kind: "agent", ...REVIEWER } : { kind: "user" },
  severity,
  text,
  status,
  replyTo: null,
});

const base = (patch: Partial<ReviewState>): ReviewState => ({
  config: { review: true, qa: true, maxRounds: 3, reviewerRole: null, timeoutMinutes: 20 },
  rounds: [],
  comments: [],
  qaRuns: [],
  override: null,
  writerProvider: WRITER.provider,
  writerModel: WRITER.model,
  reviewBlocker: null,
  reviewing: false,
  qaRunning: false,
  error: null,
  ...patch,
});

export const QA_COMMANDS: Array<[name: string, command: string]> = [
  ["Frontend format", "npm run format:check"],
  ["Frontend lint", "npm run lint"],
  ["Typecheck and build frontend", "npm run build"],
  ["Rust format", "cargo fmt --check"],
  ["Rust lint", "cargo clippy --all-targets -- -D warnings"],
  ["Rust tests", "cargo test"],
];

const CLIPPY_LOG = [
  "error: useless use of `format!`",
  "  --> src-tauri/src/usage/export.rs:57:22",
  "   |",
  '57 |     let header = format!("ts,provider,model,tokens_in,tokens_out,cost_usd");',
  "   |                  ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ help: consider using `.to_string()`",
  "   = note: `-D clippy::useless-format` implied by `-D warnings`",
  "error: could not compile `central-hub` (lib) due to 1 previous error",
].join("\n");

const check = (i: number, state: QaCheck["state"], ms: number, log = ""): QaCheck => ({
  name: QA_COMMANDS[i][0],
  command: QA_COMMANDS[i][1],
  state,
  exitCode: state === "pass" ? 0 : state === "fail" ? 101 : null,
  durationMs: ms,
  logTail: log,
});

const passedChecks = (): QaCheck[] =>
  [9, 24, 58, 3, 74, 112].map((s, i) => check(i, "pass", s * 1000, `${QA_COMMANDS[i][1]}: ok`));

export const passedRun = (n: number, afterRound: number): QaRun => ({
  n,
  afterRound,
  startedAt: ago(8),
  endedAt: ago(5),
  checks: passedChecks(),
  passed: true,
});

const PRETTIER_LOG = [
  "> central-hub@0.1.3 format:check",
  "> prettier --check src",
  "Checking formatting...",
  "[warn] src/jobs/JobsView.tsx",
  "[warn] Code style issues found in the above file. Run Prettier with --write to fix.",
].join("\n");

/** The seeds of the "Waiting for you" jobs (jobs/mockGate.ts): one per prompt, same task `t-01`. */
function gateSeeds(): Record<string, ReviewState> {
  const approved = round(1, "approved", "Nothing must be fixed. The change is small and covered by tests.", 4);
  const run = (checks: QaCheck[], endedMinAgo: number | null, passed = false): QaRun => ({
    n: 1,
    afterRound: 1,
    startedAt: ago(3),
    endedAt: endedMinAgo === null ? null : ago(endedMinAgo),
    checks,
    passed,
  });
  return {
    // The review prompt: the task finished and nothing has looked at it yet.
    "job-050": base({}),
    // "Review approved, ready for QA".
    "job-051": base({ rounds: [approved] }),
    // QA failed on its first check; the writer can fix the formatting.
    "job-052": base({
      rounds: [approved],
      qaRuns: [
        run(
          [
            { ...check(0, "fail", 600, PRETTIER_LOG), exitCode: 1 },
            ...[1, 2, 3, 4, 5].map((i) => check(i, "notRun", 0)),
          ],
          1,
        ),
      ],
    }),
    // The reviewer asked for changes and two must-fix comments are still open.
    "job-053": base({
      rounds: [round(1, "changesRequested", "Two must-fix comments on the tab state.", 3)],
      comments: [
        comment("c1", 1, MW, 21, "agent", "must", "open", "Persist the tab only after the switch succeeds."),
        comment("c2", 1, RL, 9, "agent", "must", "open", "An unknown tab name must fall back to Overview."),
      ],
    }),
    // After "Skip review": recorded on the task, QA is asked about next.
    "job-054": base({ skips: [{ step: "review", taskId: "t-01", by: "user", at: ago(1) }] }),
    // A prompt loaded after an app restart: the agents are gone.
    "job-055": base({}),
    // QA is running: two checks passed, the third runs now.
    "job-056": base({
      rounds: [approved],
      qaRunning: true,
      qaRuns: [
        run(
          [
            check(0, "pass", 9000),
            check(1, "pass", 24000),
            check(2, "running", 12000, RUNNING_LOG),
            ...[3, 4, 5].map((i) => check(i, "pending", 0)),
          ],
          null,
        ),
      ],
    }),
  };
}

export function seedReviews(): Record<string, ReviewState> {
  return {
    ...gateSeeds(),
    // 1. Changes requested, round 2 of 3: the reviewer, the owner and the writer share a thread.
    "job-042": base({
      rounds: [
        round(1, "changesRequested", "One blocking issue: a clone that is not needed.", 11),
        round(
          2,
          "changesRequested",
          "Two blocking issues: the Bearer prefix check is case sensitive and an empty token is accepted.",
          2,
        ),
      ],
      comments: [
        comment("c1", 1, RL, 39, "agent", "must", "fixed", "`to_string().clone()` allocates twice. Drop the clone."),
        comment(
          "c2",
          2,
          MW,
          12,
          "agent",
          "must",
          "fixing",
          "The Bearer prefix check is case sensitive. Accept `bearer`.",
        ),
        comment("c3", 2, MW, 12, "user", "must", "fixing", "Also reject an empty token after the prefix."),
        comment("c4", 2, MW, 14, "agent", "suggestion", "dismissed", "Consider a named error for a bad token."),
      ],
    }),
    // 2. Approved, QA running.
    "job-044": base({
      rounds: [round(1, "approved", "Looks good. The retry queue is bounded and tested.", 9)],
      qaRunning: true,
      qaRuns: [
        {
          n: 1,
          afterRound: 1,
          startedAt: ago(1),
          endedAt: null,
          passed: false,
          checks: [
            check(0, "pass", 9000),
            check(1, "pass", 24000),
            check(2, "pass", 58000),
            check(3, "pass", 3000),
            check(4, "running", 41000, RUNNING_LOG),
            check(5, "pending", 0),
          ],
        },
      ],
    }),
    // 3. QA failed: one check fails and its log is shown with Send to agent.
    "job-046": base({
      rounds: [
        round(1, "changesRequested", "One must fix: the cache key ignores the currency.", 14),
        round(2, "approved", "The key now includes the currency. Approved before QA ran.", 9),
      ],
      comments: [comment("c1", 1, RC, 22, "agent", "must", "fixed", "The cache key must include the currency.")],
      qaRuns: [
        {
          n: 1,
          afterRound: 2,
          startedAt: ago(6),
          endedAt: ago(4),
          passed: false,
          checks: [
            check(0, "pass", 9000),
            check(1, "pass", 24000),
            check(2, "pass", 58000),
            check(3, "pass", 3000),
            check(4, "fail", 74000, CLIPPY_LOG),
            check(5, "notRun", 0),
          ],
        },
      ],
    }),
    // 4. Ready for a PR: approved and QA passed; the job is finished.
    "job-041": base({
      rounds: [round(1, "approved", "Tests cover the retry and the backoff. Approved.", 30)],
      qaRuns: [passedRun(1, 1)],
    }),
    // 5. PR open: the gates are green, CI decides the merge.
    "job-039": base({
      rounds: [round(1, "changesRequested", "Guard the missing header.", 90), round(2, "approved", "Approved.", 70)],
      comments: [comment("c1", 1, MW, 12, "agent", "must", "fixed", "Reject a missing header with 401, not a panic.")],
      qaRuns: [passedRun(1, 2)],
    }),
    // 6. Blocked after 3 rounds: the reviewer and the writer disagree on one line.
    "job-045": base({
      rounds: [
        round(1, "changesRequested", "Three comments on the cents migration.", 20),
        round(2, "changesRequested", "Two must fix, one suggestion dismissed.", 12),
        round(3, "changesRequested", "One must fix still open: imported presets are not validated.", 4),
      ],
      comments: [
        comment("c1", 1, TT, 31, "agent", "must", "fixed", "Round half up, not half even, to match the ledger."),
        comment(
          "c2",
          2,
          TT,
          48,
          "agent",
          "must",
          "open",
          "Only `total` is guarded against overflow. Guard every `i64`.",
        ),
        comment("c3", 2, TT, 48, "user", "must", "open", "Only `total` can overflow here. Keep the change small."),
        comment("c4", 3, TT, 48, "agent", "must", "open", "Imported rows skip the guard. The request stands."),
        comment("c5", 2, TT, 60, "agent", "suggestion", "dismissed", "Iterate with a cursor, not all rows."),
      ],
    }),
    // 7. Review and QA off for the job.
    "job-035": base({ config: { review: false, qa: false, maxRounds: 3, reviewerRole: null, timeoutMinutes: 20 } }),
    // 8. A reviewer is reading round 2 now: the Stop review button shows.
    "job-047": base({
      rounds: [round(1, "changesRequested", "One must fix: the page size is not capped.", 6)],
      comments: [comment("c1", 1, RL, 18, "agent", "must", "fixing", "Cap the page size at 100 rows.")],
      reviewing: true,
    }),
  };
}
