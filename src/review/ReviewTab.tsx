// Review tab of a job (T-091): the job branch diff with line comments, then Create PR, the pull
// request's CI checks and Merge, every step started by the owner. Review and QA cells wait for
// their agents (T-092). Merge is never the primary button and asks first, with Cancel focused.
import { lazy, Suspense, useCallback, useEffect, useMemo, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  Badge,
  Button,
  Callout,
  Card,
  Dialog,
  Field,
  Icon,
  Markdown,
  Segmented,
  SectionHeader,
  Spinner,
  StatusDot,
  textareaClass,
  useToast,
} from "../ui";
import { sendToAgent, type Artifact } from "../artifacts/store";
import type { CiCheck, Job } from "../jobs/api";
import type { PrDraft, Sent } from "./api";
import { reviewApi } from "./client";
import {
  checkMark,
  checkTally,
  ciFailureText,
  mergeReasons,
  stripCells,
  type StateMark,
  type StripCell,
} from "./display";

const DiffArtifact = lazy(() => import("../artifacts/DiffArtifact"));

const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

function openLink(url: string) {
  if (!/^https?:/i.test(url)) return;
  if ("__TAURI_INTERNALS__" in window) void openUrl(url).catch(() => undefined);
  else window.open(url, "_blank", "noopener,noreferrer");
}

function MarkIcon({ mark }: { mark: StateMark }) {
  if (mark.icon === "running") return <StatusDot status="running" />;
  return <Icon name={mark.icon} size={14} className={mark.tone} />;
}

export function ReviewTab({
  job,
  visible = true,
  onJobChange,
}: {
  job: Job;
  visible?: boolean;
  onJobChange: (job: Job) => void;
}) {
  const finished = job.status === "completed";
  const pr = job.pr ?? null;
  return (
    <div className="flex flex-col gap-5">
      <ReviewStrip job={job} />
      {!finished && !pr && (
        <Callout tone="info">
          The review opens when the job has finished. Its branch is then ready to read here.
        </Callout>
      )}
      <div className="grid grid-cols-[minmax(0,1fr)_326px] gap-5">
        <div className="flex min-w-0 flex-col gap-5">
          {(finished || pr) && <JobDiff job={job} visible={visible} />}
          {pr ? <ChecksSection job={job} onJobChange={onJobChange} /> : finished && <PrTextSection job={job} />}
        </div>
        <aside className="flex min-w-0 flex-col gap-5">
          {pr ? (
            <MergeCard job={job} onJobChange={onJobChange} />
          ) : (
            finished && <CreatePrCard job={job} onJobChange={onJobChange} />
          )}
        </aside>
      </div>
    </div>
  );
}

function ReviewStrip({ job }: { job: Job }) {
  const { cells, current } = stripCells(job);
  return (
    <ol
      aria-label="Review steps"
      className="grid grid-cols-5 overflow-hidden rounded-lg border border-line bg-surface-card"
    >
      {cells.map((cell) => (
        <StripCellView key={cell.key} cell={cell} current={cell.key === current} />
      ))}
    </ol>
  );
}

function StripCellView({ cell, current }: { cell: StripCell; current: boolean }) {
  return (
    <li
      aria-current={current ? "step" : undefined}
      className={`flex min-w-0 flex-col gap-1 border-b-2 px-4 py-3 ${current ? "border-text" : "border-transparent"}`}
    >
      <span className="text-label text-text-tertiary">{cell.label}</span>
      <span className="flex items-center gap-1.5 text-[13px] font-medium text-text">
        <MarkIcon mark={cell.mark} />
        {cell.mark.word}
      </span>
      <span className="truncate text-[12px] text-text-muted" title={cell.detail}>
        {cell.detail}
      </span>
      <span className="text-[11px] text-text-muted">{cell.owner}</span>
    </li>
  );
}

/** The job branch against its base, with line comments the owner can send to the agent. */
function JobDiff({ job, visible }: { job: Job; visible: boolean }) {
  const artifact = useMemo<Artifact>(
    () => ({
      id: `jobdiff:${job.id}`,
      spec: { kind: "diff", root: job.repoPath, base: job.jobBranch, jobId: job.id, label: "Job changes" },
      title: "Job changes",
      openedBy: "owner",
      versions: [],
      rev: 0,
    }),
    [job.id, job.repoPath, job.jobBranch],
  );
  return (
    <section aria-label="Job changes" className="flex flex-col gap-2">
      <SectionHeader title="Changes" meta={job.jobBranch} />
      <Card className="flex h-[440px] min-h-0 flex-col overflow-hidden">
        <Suspense
          fallback={
            <div className="flex flex-1 items-center justify-center">
              <Spinner />
            </div>
          }
        >
          <DiffArtifact artifact={artifact} active={visible} />
        </Suspense>
      </Card>
    </section>
  );
}

/** The repository's GitHub account: a name only, the token stays with `gh`. */
function useAccount(repoPath: string) {
  const [account, setAccount] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    let live = true;
    reviewApi
      .getGithubAccount(repoPath)
      .then((a) => live && setAccount(a))
      .catch(() => live && setAccount(null));
    return () => {
      live = false;
    };
  }, [repoPath]);
  return [account, setAccount] as const;
}

// The text offered for the PR lives here so the left (text) and right (Create PR) columns share it.
const drafts = new Map<string, Pick<PrDraft, "title" | "body">>();
const draftListeners = new Set<() => void>();
const setDraftFor = (jobId: string, draft: Pick<PrDraft, "title" | "body">) => {
  drafts.set(jobId, draft);
  draftListeners.forEach((l) => l());
};

function useDraft(job: Job) {
  const [draft, setDraft] = useState(() => drafts.get(job.id) ?? null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const sync = () => setDraft(drafts.get(job.id) ?? null);
    draftListeners.add(sync);
    return () => void draftListeners.delete(sync);
  }, [job.id]);
  useEffect(() => {
    if (drafts.has(job.id)) return;
    let live = true;
    reviewApi
      .buildPrDraft(job.id)
      .then((d) => live && !drafts.has(job.id) && setDraftFor(job.id, { title: d.title, body: d.body }))
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
  }, [job.id]);
  return { draft, error, update: (next: Pick<PrDraft, "title" | "body">) => setDraftFor(job.id, next) };
}

/** State 4: the title and body to edit before the pull request is made. */
function PrTextSection({ job }: { job: Job }) {
  const { draft, error, update } = useDraft(job);
  const [mode, setMode] = useState<"preview" | "markdown">("preview");
  return (
    <section aria-label="Pull request text" className="flex flex-col gap-3">
      <SectionHeader title="Pull request" meta={`${job.jobBranch} into the base branch`} />
      {error && <Callout tone="danger">{error}</Callout>}
      {!draft && !error ? (
        <div className="flex items-center gap-2 text-[13px] text-text-muted">
          <Spinner /> Building the text from the task summaries…
        </div>
      ) : (
        draft && (
          <>
            <Field
              label="Title"
              value={draft.title}
              onChange={(e) => update({ ...draft, title: e.target.value })}
              maxLength={200}
            />
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between">
                <label htmlFor={`pr-body-${job.id}`} className="text-[12px] text-text-secondary">
                  Description
                </label>
                <Segmented
                  size="sm"
                  aria-label="Description view"
                  value={mode}
                  onChange={setMode}
                  options={[
                    { value: "preview", label: "Preview" },
                    { value: "markdown", label: "Markdown" },
                  ]}
                />
              </div>
              {mode === "markdown" ? (
                <textarea
                  id={`pr-body-${job.id}`}
                  rows={12}
                  value={draft.body}
                  onChange={(e) => update({ ...draft, body: e.target.value })}
                  className={`${textareaClass} font-mono text-[12px]`}
                />
              ) : (
                <Card className="min-h-40 p-4 text-[13px] text-text-secondary">
                  <Markdown text={draft.body || "_No description._"} />
                </Card>
              )}
            </div>
          </>
        )
      )}
    </section>
  );
}

/** The repository's account field, shared by the Create PR card and Settings. */
function AccountField({
  repoPath,
  account,
  onSaved,
}: {
  repoPath: string;
  account: string | null | undefined;
  onSaved: (account: string | null) => void;
}) {
  const [text, setText] = useState(account ?? "");
  const [error, setError] = useState<string | undefined>();
  const [busy, setBusy] = useState(false);
  useEffect(() => setText(account ?? ""), [account]);
  const save = async () => {
    setBusy(true);
    setError(undefined);
    try {
      await reviewApi.setGithubAccount(repoPath, text);
      onSaved(text.trim() || null);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="flex flex-col gap-2">
      <Field
        label="GitHub account"
        mono
        value={text}
        onChange={(e) => setText(e.target.value)}
        error={error}
        hint="Name only. The login stays with the GitHub CLI (gh auth login)."
        placeholder="octocat"
        autoComplete="off"
      />
      <Button size="sm" busy={busy} disabled={text.trim() === (account ?? "")} onClick={() => void save()}>
        Save account
      </Button>
    </div>
  );
}

/** State 4, right column: the account and the one click that pushes and opens the PR. */
function CreatePrCard({ job, onJobChange }: { job: Job; onJobChange: (job: Job) => void }) {
  const toast = useToast();
  const [account, setAccount] = useAccount(job.repoPath);
  const { draft } = useDraft(job);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ready = !!account && !!draft && draft.title.trim() !== "";

  const create = async () => {
    if (!draft) return;
    setBusy(true);
    setError(null);
    try {
      const updated = await reviewApi.createPr(job.id, draft.title, draft.body);
      onJobChange(updated);
      toast.show({ tone: "success", message: `Pull request #${updated.pr?.number ?? ""} opened.` });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card className="flex flex-col gap-4 p-4">
      <h3 className="text-[13px] font-medium text-text">Create pull request</h3>
      <AccountField repoPath={job.repoPath} account={account} onSaved={setAccount} />
      <ul className="flex flex-col gap-1 text-[12px] text-text-secondary">
        <li className="flex items-center gap-1.5">
          <Icon name="branch" size={12} className="text-text-muted" />
          <span className="font-mono">{job.jobBranch}</span> is pushed to origin
        </li>
        <li className="flex items-center gap-1.5">
          <Icon name="shield" size={12} className="text-text-muted" />
          Nothing is pushed until you click.
        </li>
      </ul>
      {error && <Callout tone="danger">{error}</Callout>}
      <Button variant="primary" icon="merge" busy={busy} disabled={!ready} onClick={() => void create()}>
        Create PR
      </Button>
      {!account && account !== undefined && (
        <p className="text-[12px] text-text-muted">Set the GitHub account to enable Create PR.</p>
      )}
    </Card>
  );
}

/** State 5, left column: the PR header and the checks. */
function ChecksSection({ job, onJobChange }: { job: Job; onJobChange: (job: Job) => void }) {
  const pr = job.pr!;
  const ci = job.ci ?? null;
  const toast = useToast();
  const [refreshing, setRefreshing] = useState(false);
  const [preview, setPreview] = useState<{ check: string; text: string } | null>(null);
  const [sending, setSending] = useState(false);
  const [leftover, setLeftover] = useState<Sent | null>(null);

  const copyMessage = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      toast.show({ tone: "info", message: "Copied." });
    } catch {
      toast.show({ tone: "danger", message: "Couldn't copy. Select the text and copy it yourself." });
    }
  };

  const refresh = async () => {
    setRefreshing(true);
    try {
      onJobChange(await reviewApi.refreshPrChecks(job.id));
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setRefreshing(false);
    }
  };

  // Shows the exact text first; the owner confirms before anything goes to the agent.
  const askToSend = async (check: string) => {
    let log = "";
    try {
      log = await reviewApi.prCheckLog(job.id, check);
    } catch {
      // The text is still useful without the log.
    }
    setPreview({ check, text: ciFailureText(job.jobBranch, check, log) });
  };

  const send = async () => {
    if (!preview) return;
    setSending(true);
    try {
      const sent = await reviewApi.sendCiFailureToWorker(job.id, preview.check);
      if (sent.delivery.kind === "assigned") {
        toast.show({ tone: "success", message: "Failure sent to the agent as a new task." });
        setLeftover(null);
      } else if (sendToAgent(sent.message)) {
        toast.show({ tone: "info", message: "No agent can take it, so it is in the chat's message box." });
      } else {
        setLeftover(sent);
      }
      void refresh();
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setSending(false);
      setPreview(null);
    }
  };

  return (
    <section aria-label="Pull request checks" className="flex flex-col gap-3">
      <SectionHeader
        title="Pull request"
        meta={ci ? checkTally(ci.checks) : undefined}
        action={
          <Button size="sm" variant="ghost" icon="refresh" busy={refreshing} onClick={() => void refresh()}>
            Refresh
          </Button>
        }
      />
      <Card className="flex items-center gap-3 px-4 py-3">
        <Icon name="branch" size={16} className="shrink-0 text-text-tertiary" />
        <div className="min-w-0 flex-1">
          <div className="truncate text-[13px] font-medium text-text">
            <span className="font-mono text-text-secondary">#{pr.number}</span> {pr.title}
          </div>
          <div className="font-mono text-[11px] text-text-muted">
            {job.jobBranch} into {pr.base}
          </div>
        </div>
        <PrBadge state={pr.state} />
        <Button
          size="sm"
          icon="external"
          onClick={() => openLink(pr.url)}
          aria-label={`Open pull request #${pr.number} on GitHub`}
        >
          GitHub
        </Button>
      </Card>

      {leftover && (
        <Callout tone="info" icon="send">
          <p>
            {leftover.delivery.kind === "notDelivered" ? leftover.delivery.reason : ""} Paste this to the agent
            yourself:
          </p>
          <pre className="mt-2 max-h-48 overflow-auto rounded-md bg-surface-sunk p-2 font-mono text-[11px] whitespace-pre-wrap text-text-secondary">
            {leftover.message}
          </pre>
          <Button size="sm" className="mt-2" icon="copy" onClick={() => void copyMessage(leftover.message)}>
            Copy message
          </Button>
        </Callout>
      )}

      {!ci || ci.checks.length === 0 ? (
        <p className="text-[13px] text-text-muted">
          No checks have reported yet. They show here as GitHub starts them.
        </p>
      ) : (
        <ul
          className="flex flex-col divide-y divide-line overflow-hidden rounded-lg border border-line bg-surface-card"
          aria-live="polite"
        >
          {ci.checks.map((c) => (
            <CheckRow key={c.name} jobId={job.id} check={c} onSend={() => void askToSend(c.name)} />
          ))}
        </ul>
      )}

      <Dialog
        open={preview !== null}
        onClose={() => setPreview(null)}
        title="Send this failure to the agent?"
        description="This is the exact message. The agent gets it as a new task on the job branch."
        footer={
          <>
            <Button size="sm" onClick={() => setPreview(null)} data-autofocus>
              Cancel
            </Button>
            <Button size="sm" variant="primary" icon="send" busy={sending} onClick={() => void send()}>
              Send to agent
            </Button>
          </>
        }
      >
        <pre className="max-h-72 overflow-auto rounded-md bg-surface-sunk p-3 font-mono text-[12px] whitespace-pre-wrap text-text-secondary">
          {preview?.text}
        </pre>
      </Dialog>
    </section>
  );
}

function PrBadge({ state }: { state: "open" | "merged" | "closed" }) {
  if (state === "merged")
    return (
      <Badge tone="success" icon="merge">
        Merged
      </Badge>
    );
  if (state === "closed")
    return (
      <Badge tone="neutral" icon="x">
        Closed
      </Badge>
    );
  return <Badge icon="branch">Open</Badge>;
}

function CheckRow({ jobId, check, onSend }: { jobId: string; check: CiCheck; onSend: () => void }) {
  const mark = checkMark(check.state);
  const [log, setLog] = useState<string | null>(null);
  const [showLog, setShowLog] = useState(false);
  const [logError, setLogError] = useState<string | null>(null);
  const failed = check.state === "fail";

  const toggleLog = useCallback(async () => {
    const next = !showLog;
    setShowLog(next);
    if (!next || log !== null) return;
    try {
      setLog((await reviewApi.prCheckLog(jobId, check.name)) || "No log was available for this check.");
    } catch (e) {
      setLogError(errorText(e));
    }
  }, [showLog, log, jobId, check.name]);

  return (
    <li className="flex flex-col">
      <div className="flex items-center gap-3 px-4 py-2.5">
        <span className="flex w-5 shrink-0 justify-center">
          <MarkIcon mark={mark} />
        </span>
        <span className="min-w-0 flex-1 truncate text-[13px] text-text">{check.name}</span>
        {check.durationSecs != null && (
          <span className="font-mono text-[11px] text-text-muted tabular-nums">{check.durationSecs}s</span>
        )}
        <span className="w-16 text-[12px] text-text-secondary">{mark.word}</span>
        {failed && (
          <>
            <Button size="sm" variant="ghost" aria-expanded={showLog} onClick={() => void toggleLog()}>
              {showLog ? "Hide log" : "Show log"}
            </Button>
            <Button size="sm" variant="primary" icon="send" onClick={onSend}>
              Send to agent
            </Button>
          </>
        )}
      </div>
      {failed && showLog && (
        <pre
          aria-live="polite"
          className="max-h-60 overflow-auto border-t border-line bg-surface-sunk px-4 py-3 font-mono text-[11px] whitespace-pre-wrap text-text-secondary"
        >
          {logError ?? log ?? "Loading the log…"}
        </pre>
      )}
    </li>
  );
}

/** State 5, right column: Merge, locked with a reason per row until every check is green. */
function MergeCard({ job, onJobChange }: { job: Job; onJobChange: (job: Job) => void }) {
  const pr = job.pr!;
  const toast = useToast();
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const reasons = mergeReasons(job);
  const locked = reasons.length > 0;
  const merged = pr.state === "merged";

  const merge = async () => {
    setBusy(true);
    try {
      onJobChange(await reviewApi.mergePr(job.id));
      toast.show({ tone: "success", message: `Pull request #${pr.number} merged into ${pr.base}.` });
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setBusy(false);
      setConfirm(false);
    }
  };

  return (
    <Card className="flex flex-col gap-3 p-4">
      <h3 className="flex items-center gap-2 text-[13px] font-medium text-text">
        <Icon
          name={merged ? "merge" : locked ? "shield" : "check"}
          size={14}
          className={merged || !locked ? "text-success" : "text-text-muted"}
        />
        {merged ? "Merged" : locked ? "Merge is locked" : "Ready to merge"}
      </h3>
      {merged ? (
        <p className="text-[12px] text-text-secondary">
          Pull request #{pr.number} is merged into <span className="font-mono">{pr.base}</span>.
        </p>
      ) : locked ? (
        <ul className="flex flex-col gap-1.5">
          {reasons.map((r) => (
            <li key={r} className="flex items-start gap-1.5 text-[12px] text-text-secondary">
              <Icon name="x" size={12} className="mt-0.5 shrink-0 text-text-muted" />
              {r}
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-[12px] text-text-secondary">Every check passed. Merging cannot be undone from here.</p>
      )}
      {!merged && (
        <Button icon="merge" disabled={locked || pr.state !== "open"} onClick={() => setConfirm(true)}>
          Merge pull request
        </Button>
      )}
      <Dialog
        open={confirm}
        onClose={() => !busy && setConfirm(false)}
        closeDisabled={busy}
        size="sm"
        title={`Merge pull request #${pr.number} into ${pr.base}?`}
        description="The merge happens on GitHub and cannot be undone from the hub."
        footer={
          <>
            <Button size="sm" onClick={() => setConfirm(false)} disabled={busy} data-autofocus>
              Cancel
            </Button>
            <Button size="sm" icon="merge" busy={busy} onClick={() => void merge()}>
              Merge #{pr.number}
            </Button>
          </>
        }
      >
        <p>
          <span className="font-mono">{job.jobBranch}</span> goes into <span className="font-mono">{pr.base}</span> with
          the checks as they are now.
        </p>
      </Dialog>
    </Card>
  );
}
