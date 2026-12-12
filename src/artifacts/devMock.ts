// Stand-in for the artifact commands so `npm run dev` in a plain browser shows the panel
// with a small sample repository (sample data only). Chosen by client.ts when
// __TAURI_INTERNALS__ is absent. Every folder serves the same sample files.
import { DATA_BINARY as DATA_BIN, DATA_FILES } from "./devMockData";
import { DOC_BINARY, DOC_FILES, onDocRead } from "./devMockDocs";
import { WEB_FILES as WEB_ONLY } from "./devMockWeb";
import type { CommitDetail, DiffResult, FileContent, GitLog, TerminalEvent, TreeListing } from "./api";

/** Sample files outside the sample repo's history: web (T-066) and data (T-068) artifacts. */
const WEB_FILES: Record<string, string> = { ...WEB_ONLY, ...DATA_FILES, ...DOC_FILES };
const DATA_BINARY = [...DATA_BIN, ...DOC_BINARY];

const pause = <T>(v: T, ms = 90) => new Promise<T>((r) => setTimeout(() => r(v), ms));
const now = Date.now();
const min = 60_000;

const RETRY_BEFORE = `use std::time::Duration;

use crate::queue::{Job, QueueError};

/// Retries a failed job with a fixed delay.
pub struct RetryQueue {
    jobs: Vec<Job>,
    delay: Duration,
}

impl RetryQueue {
    pub fn new(delay: Duration) -> Self {
        Self { jobs: Vec::new(), delay }
    }

    pub fn push(&mut self, job: Job) {
        self.jobs.push(job);
    }

    /// Next job to retry and how long to wait first.
    pub fn next(&mut self) -> Option<(Job, Duration)> {
        let job = self.jobs.pop()?;
        Some((job, self.delay))
    }

    pub fn fail(&mut self, job: Job, err: QueueError) {
        log::warn!("job {} failed: {err}", job.id);
        self.jobs.push(job);
    }
}
`;

const RETRY_AFTER = `use std::time::Duration;

use crate::queue::backoff::Backoff;
use crate::queue::{Job, QueueError};

/// Retries a failed job with exponential backoff, capped at \`MAX_DELAY\`.
pub struct RetryQueue {
    jobs: Vec<(Job, u32)>,
    backoff: Backoff,
}

/// Longest wait between two attempts.
pub const MAX_DELAY: Duration = Duration::from_secs(60);

impl RetryQueue {
    pub fn new(base: Duration) -> Self {
        Self { jobs: Vec::new(), backoff: Backoff::new(base, MAX_DELAY) }
    }

    pub fn push(&mut self, job: Job) {
        self.jobs.push((job, 0));
    }

    /// Next job to retry and how long to wait first.
    pub fn next(&mut self) -> Option<(Job, Duration)> {
        let (job, attempt) = self.jobs.pop()?;
        let wait = self.backoff.delay(attempt);
        Some((job, wait))
    }

    pub fn fail(&mut self, job: Job, attempt: u32, err: QueueError) {
        if attempt >= 5 {
            log::error!("job {} gave up after {attempt} attempts: {err}", job.id);
            return;
        }
        log::warn!("job {} failed (attempt {attempt}): {err}", job.id);
        self.jobs.push((job, attempt + 1));
    }
}
`;

const BACKOFF = `use std::time::Duration;

/// Exponential backoff: base, 2x base, 4x base ... never above \`max\`.
#[derive(Debug, Clone, Copy)]
pub struct Backoff {
    base: Duration,
    max: Duration,
}

impl Backoff {
    pub fn new(base: Duration, max: Duration) -> Self {
        Self { base, max }
    }

    pub fn delay(&self, attempt: u32) -> Duration {
        let factor = 2u32.saturating_pow(attempt);
        self.base.saturating_mul(factor).min(self.max)
    }
}
`;

const HANDLERS_BEFORE = `use axum::{extract::State, Json};

use crate::queue::RetryQueue;
use crate::AppState;

pub async fn enqueue(State(state): State<AppState>, Json(body): Json<NewJob>) -> Json<JobId> {
    let id = state.next_id();
    state.queue.lock().await.push(body.into_job(id));
    Json(JobId { id })
}
`;

const HANDLERS_AFTER = `use axum::{extract::State, http::StatusCode, Json};

use crate::queue::RetryQueue;
use crate::AppState;

pub async fn enqueue(
    State(state): State<AppState>,
    Json(body): Json<NewJob>,
) -> Result<Json<JobId>, StatusCode> {
    if body.payload.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let id = state.next_id();
    state.queue.lock().await.push(body.into_job(id));
    Ok(Json(JobId { id }))
}
`;

const TEST = `use std::time::Duration;

use invoice_api::queue::backoff::Backoff;

#[test]
fn backoff_doubles_and_caps() {
    let b = Backoff::new(Duration::from_secs(1), Duration::from_secs(10));
    assert_eq!(b.delay(0), Duration::from_secs(1));
    assert_eq!(b.delay(3), Duration::from_secs(8));
    assert_eq!(b.delay(9), Duration::from_secs(10));
}
`;

const OLD_WORKER = `// Polls the queue every second. Replaced by RetryQueue.
pub fn run() {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
`;

const head: Record<string, string> = {
  "Cargo.toml": `[package]\nname = "invoice-api"\nversion = "0.3.0"\nedition = "2021"\n\n[dependencies]\naxum = "0.8"\nlog = "0.4"\ntokio = { version = "1", features = ["full"] }\n`,
  "README.md": "# invoice-api\n\nSmall HTTP service that queues invoice jobs and retries failed ones.\n",
  ".github/workflows/ci.yml":
    "name: CI\non: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - run: cargo test\n",
  "src/main.rs": "mod api;\nmod queue;\n\n#[tokio::main]\nasync fn main() {\n    api::serve().await;\n}\n",
  "src/lib.rs": "pub mod api;\npub mod queue;\n",
  "src/api/mod.rs": "pub mod handlers;\n\npub async fn serve() {}\n",
  "src/api/handlers.rs": HANDLERS_BEFORE,
  "src/queue/mod.rs": "pub mod retry;\n\npub use retry::RetryQueue;\n",
  "src/queue/retry.rs": RETRY_BEFORE,
  "src/old_worker.rs": OLD_WORKER,
};

const work: Record<string, string> = {
  ...head,
  "src/api/handlers.rs": HANDLERS_AFTER,
  "src/queue/mod.rs": "pub mod backoff;\npub mod retry;\n\npub use retry::RetryQueue;\n",
  "src/queue/retry.rs": RETRY_AFTER,
  "src/queue/backoff.rs": BACKOFF,
  "tests/retry_test.rs": TEST,
};
delete work["src/old_worker.rs"];
const mtimes: Record<string, number> = {};

function status(path: string): string | null {
  if (path in WEB_FILES || DATA_BINARY.includes(path)) return null;
  if (!(path in head)) return "??";
  if (!(path in work)) return " D";
  return head[path] === work[path] ? null : " M";
}

export const tree = (root: string): Promise<TreeListing> => {
  const paths = [
    ...new Set([...Object.keys(head), ...Object.keys(work), ...Object.keys(WEB_FILES), ...DATA_BINARY]),
  ].sort();
  return pause({
    root,
    isRepo: true,
    branch: "hub/task-t-05",
    files: paths.map((path) => ({ path, status: status(path) })),
    truncated: false,
  });
};

export const readFile = (root: string, path: string): Promise<FileContent> => {
  onDocRead(root, path, work);
  if (DATA_BINARY.includes(path))
    return pause({ path, text: null, binary: true, tooLarge: false, size: 4_400_000, modifiedMs: now - 4 * min });
  const text = work[path] ?? WEB_FILES[path];
  if (text === undefined) return Promise.reject(`${path} doesn't exist any more.`);
  return pause({
    path,
    text,
    binary: false,
    tooLarge: false,
    size: text.length,
    modifiedMs: mtimes[path] ?? now - 4 * min,
  });
};

export const writeFile = (_root: string, path: string, text: string): Promise<number> => {
  work[path] = text;
  mtimes[path] = Date.now();
  return pause(mtimes[path]);
};

// A small LCS line diff with three lines of context, enough for the sample files.
function unified(path: string, a: string | undefined, b: string | undefined): string {
  const A = a === undefined ? [] : a.replace(/\n$/, "").split("\n");
  const B = b === undefined ? [] : b.replace(/\n$/, "").split("\n");
  const head =
    a === undefined
      ? `diff --git a/${path} b/${path}\nnew file mode 100644\n--- /dev/null\n+++ b/${path}\n`
      : b === undefined
        ? `diff --git a/${path} b/${path}\ndeleted file mode 100644\n--- a/${path}\n+++ /dev/null\n`
        : `diff --git a/${path} b/${path}\n--- a/${path}\n+++ b/${path}\n`;
  const n = A.length;
  const m = B.length;
  const L = Array.from({ length: n + 1 }, () => new Array<number>(m + 1).fill(0));
  for (let i = n - 1; i >= 0; i--)
    for (let j = m - 1; j >= 0; j--) L[i][j] = A[i] === B[j] ? L[i + 1][j + 1] + 1 : Math.max(L[i + 1][j], L[i][j + 1]);
  const ops: { t: " " | "-" | "+"; s: string; ai: number; bi: number }[] = [];
  let i = 0;
  let j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && A[i] === B[j]) ops.push({ t: " ", s: A[i], ai: i++, bi: j++ });
    else if (j < m && (i >= n || L[i][j + 1] > L[i + 1][j])) ops.push({ t: "+", s: B[j], ai: i, bi: j++ });
    else ops.push({ t: "-", s: A[i], ai: i++, bi: j });
  }
  const changed = ops.map((o, k) => (o.t !== " " ? k : -1)).filter((k) => k >= 0);
  if (!changed.length) return "";
  const groups: [number, number][] = [];
  for (const k of changed) {
    const last = groups[groups.length - 1];
    if (last && k - last[1] <= 6) last[1] = k;
    else groups.push([k, k]);
  }
  let out = head;
  for (const [s, e] of groups) {
    const from = Math.max(0, s - 3);
    const to = Math.min(ops.length - 1, e + 3);
    const slice = ops.slice(from, to + 1);
    const aStart = slice[0].ai + 1;
    const bStart = slice[0].bi + 1;
    const aLen = slice.filter((o) => o.t !== "+").length;
    const bLen = slice.filter((o) => o.t !== "-").length;
    out += `@@ -${aLen ? aStart : 0},${aLen} +${bLen ? bStart : 0},${bLen} @@\n`;
    out += slice.map((o) => o.t + o.s).join("\n") + "\n";
  }
  return out;
}

export const diff = (_root: string, base: string | null, path: string | null): Promise<DiffResult> => {
  const paths = [...new Set([...Object.keys(head), ...Object.keys(work)])]
    .filter((p) => !path || p === path)
    .sort((x, y) => Number(x in head) - Number(y in head) || x.localeCompare(y));
  const text = paths
    .filter((p) => status(p))
    .map((p) => unified(p, head[p], work[p]))
    .join("");
  return pause({ isRepo: true, baseLabel: base ?? "HEAD", baseCommit: "8c41d2e", diff: text, truncated: false });
};

let undoSeq = 0;
const undo = new Map<string, { path: string; text: string | undefined }>();

export const revertHunk = (_root: string, patch: string): Promise<{ backupId: string }> => {
  const path = /^diff --git a\/(.+?) b\//m.exec(patch)?.[1] ?? "";
  const backupId = `${Date.now()}-${++undoSeq}`;
  undo.set(backupId, { path, text: work[path] });
  // The sample takes the whole file back to HEAD; the real command reverts only the hunk.
  if (path in head) work[path] = head[path];
  else delete work[path];
  return pause({ backupId });
};

export const reapplyHunk = (_root: string, backupId: string): Promise<void> => {
  const u = undo.get(backupId);
  if (u) {
    if (u.text === undefined) delete work[u.path];
    else work[u.path] = u.text;
  }
  return pause(undefined);
};

const C = (sha: string, parents: string[], author: string, ago: number, subject: string, refs: string[] = []) => ({
  sha: sha.padEnd(40, "0"),
  parents: parents.map((p) => p.padEnd(40, "0")),
  author,
  timeMs: now - ago * min,
  subject,
  refs,
});

const commits = [
  C("e1a9c33", ["5d02f7a"], "Claude Code · t-05", 6, "feat: retry failed jobs with exponential backoff", [
    "HEAD -> hub/task-t-05",
  ]),
  C("b7f310d", ["9a6e4c1", "77c2e90"], "Central Hub", 12, "merge t-04 into hub/job-042", ["hub/job-042"]),
  C("77c2e90", ["9a6e4c1"], "Antigravity · t-04", 18, "feat: validate empty invoice payloads"),
  C("5d02f7a", ["9a6e4c1"], "Claude Code · t-05", 25, "test: cover queue push and pop"),
  C("9a6e4c1", ["3be8f05", "41d77aa"], "Central Hub", 41, "merge t-03 into hub/job-042"),
  C("41d77aa", ["3be8f05"], "Ollama · t-03", 52, "refactor: split api handlers into their own module"),
  C("3be8f05", ["8c41d2e"], "Central Hub", 70, "chore: start job 042", []),
  C("8c41d2e", ["c90b1f2"], "Dana Ruiz", 180, "fix: log the job id on failure", ["main", "origin/main"]),
  C("c90b1f2", ["0f6a3d9"], "Dana Ruiz", 26 * 60, "feat: enqueue endpoint"),
  C("0f6a3d9", ["a4e7713"], "Sam Okafor", 50 * 60, "ci: run cargo test on push", ["tag: v0.3.0"]),
  C("a4e7713", ["6b2d0c8"], "Sam Okafor", 3 * 24 * 60, "feat: in-memory job queue"),
  C("6b2d0c8", [], "Dana Ruiz", 5 * 24 * 60, "chore: scaffold invoice-api"),
];

export const gitLog = (): Promise<GitLog> =>
  pause({ isRepo: true, head: commits[0].sha, branch: "hub/task-t-05", commits, dirty: 6 });

export const commit = (_root: string, sha: string): Promise<CommitDetail> => {
  const c = commits.find((x) => x.sha === sha) ?? commits[0];
  return pause({
    sha: c.sha,
    author: c.author,
    timeMs: c.timeMs,
    message: `${c.subject}\n\nWorks on job 042: invoice jobs that fail are retried with a growing wait\ninstead of a fixed one, and give up after five attempts.`,
    files: [
      { path: "src/queue/retry.rs", status: "M", added: 24, removed: 9 },
      { path: "src/queue/backoff.rs", status: "A", added: 19, removed: 0 },
      { path: "src/queue/mod.rs", status: "M", added: 1, removed: 0 },
    ],
  });
};

export const commitDiff = (_root: string, sha: string): Promise<DiffResult> =>
  pause({
    isRepo: true,
    baseLabel: sha.slice(0, 7),
    baseCommit: sha,
    diff:
      unified("src/queue/retry.rs", RETRY_BEFORE, RETRY_AFTER) + unified("src/queue/backoff.rs", undefined, BACKOFF),
    truncated: false,
  });

export const download = () => pause(true);
export const openExternal = () => pause(undefined);

const termListeners = new Set<(e: TerminalEvent) => void>();
const timers = new Map<string, ReturnType<typeof setTimeout>[]>();
let runSeq = 0;

const CARGO_TEST = [
  "   Compiling invoice-api v0.3.0 (C:\\Projects\\invoice-api)",
  "    Finished `test` profile [unoptimized + debuginfo] target(s) in 4.12s",
  "     Running unittests src/lib.rs (target\\debug\\deps\\invoice_api-3f1c)",
  "",
  "running 6 tests",
  "test queue::retry::tests::push_then_next ... ok",
  "test queue::retry::tests::gives_up_after_five ... ok",
  "test queue::backoff::tests::doubles ... ok",
  "test queue::backoff::tests::caps_at_max ... ok",
  "test api::handlers::tests::rejects_empty_payload ... ok",
  "test api::handlers::tests::enqueue_returns_id ... ok",
  "",
  "test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s",
];

export const terminalRun = (_root: string, command: string): Promise<string> => {
  const runId = `mock-${++runSeq}`;
  const lines = /cargo test/.test(command)
    ? CARGO_TEST
    : /git status/.test(command)
      ? [
          "On branch hub/task-t-05",
          "Changes not staged for commit:",
          "\tmodified:   src/queue/retry.rs",
          "\tmodified:   src/api/handlers.rs",
        ]
      : [`${command.split(" ")[0]}: sample output`];
  const emit = (e: TerminalEvent) => termListeners.forEach((l) => l(e));
  const ts = lines.map((text, i) => setTimeout(() => emit({ kind: "line", runId, text }), 120 + i * 90));
  ts.push(setTimeout(() => emit({ kind: "exit", runId, code: 0 }), 200 + lines.length * 90));
  timers.set(runId, ts);
  return pause(runId, 20);
};

export const terminalStop = (runId: string): Promise<void> => {
  timers.get(runId)?.forEach(clearTimeout);
  termListeners.forEach((l) => l({ kind: "stopped", runId }));
  return pause(undefined);
};

export const onTerminal = (cb: (e: TerminalEvent) => void) => {
  termListeners.add(cb);
  return Promise.resolve(() => {
    termListeners.delete(cb);
  });
};

export { previewPorts, sandboxUrl } from "./devMockWeb";
// The browser is a native webview; the plain-browser preview has none, so these do nothing.
export const browserOpen = () => pause(undefined);
export const browserBounds = () => pause(undefined);
export const browserGo = () => pause(undefined);
export const browserClose = () => pause(undefined);
export const onBrowserState = () => Promise.resolve(() => {});
export const onBrowserOpen = () => Promise.resolve(() => {});
export const browserDevDrain = () => pause([]);
export const browserDevCmd = () => pause(undefined);
export const browserAgentPause = () => pause(undefined);
export const onBrowserAgent = () => Promise.resolve(() => {});
export const browserCapture = () => pause("");
export const onBrowserDownload = () => Promise.resolve(() => {});
export { readWorkbook, sqliteQuery, sqliteSchema } from "./devMockData";
export { pptxMedia, readBytes, readDeck } from "./devMockDocs";
