// The pull request half of the Review view (T-091, T-161): its text and GitHub account before it is made, its card
// and CI checks afterwards, and the dialogs that send a failure to the agent or merge. The answer at the top
// (ReviewAnswer) holds the buttons; nothing here pushes or merges without a click there. Used by ReviewTab.
import { useCallback, useEffect, useState, type ReactNode } from "react";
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
  textareaClass,
  useToast,
} from "../ui";
import type { CiCheck, Job } from "../jobs/api";
import type { PrDraft } from "./api";
import { CheckList, CheckLog } from "./CheckList";
import { reviewApi } from "./client";
import { checkTally, ciFailureText } from "./display";
import { unreadablePrText } from "./prUnreadable";
import { openChatWith } from "../claudeweb/seed";
import { errorText } from "./ReviewPanels";
import { openLink, useOpenExternal } from "../lib/useOpenExternal";

/** The repository's GitHub account: a name only, the token stays with `gh`. Undefined while it is read. */
export function useAccount(repoPath: string) {
  const [account, setAccount] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    let live = true;
    setAccount(undefined);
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

// The text offered for the pull request lives here, so the answer's button and the form share it, and an edit
// survives switching sections.
type Draft = Pick<PrDraft, "title" | "body">;
const drafts = new Map<string, Draft>();
const draftListeners = new Set<() => void>();
const setDraftFor = (jobId: string, draft: Draft) => {
  drafts.set(jobId, draft);
  draftListeners.forEach((l) => l());
};

/** The pull request's text, built from the task summaries the first time it is needed. */
export function useDraft(jobId: string) {
  const [draft, setDraft] = useState(() => drafts.get(jobId) ?? null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const sync = () => setDraft(drafts.get(jobId) ?? null);
    sync();
    draftListeners.add(sync);
    return () => void draftListeners.delete(sync);
  }, [jobId]);
  useEffect(() => {
    if (drafts.has(jobId)) return;
    let live = true;
    reviewApi
      .buildPrDraft(jobId)
      .then((d) => live && !drafts.has(jobId) && setDraftFor(jobId, { title: d.title, body: d.body }))
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
  }, [jobId]);
  return { draft, error, update: (next: Draft) => setDraftFor(jobId, next) };
}

/** Before the pull request is made: the account, the title and the description. */
export function PullRequestForm({
  job,
  account,
  onAccount,
}: {
  job: Job;
  account: string | null | undefined;
  onAccount: (account: string | null) => void;
}) {
  const { draft, error, update } = useDraft(job.id);
  const [mode, setMode] = useState<"preview" | "markdown">("preview");
  return (
    <section aria-label="Pull request text" className="flex max-w-215 flex-col gap-4">
      <AccountField repoPath={job.repoPath} account={account} onSaved={onAccount} />
      {error && <Callout tone="danger">{error}</Callout>}
      {!draft && !error && (
        <div className="flex items-center gap-2 text-text-muted">
          <Spinner /> Building the text from the task summaries
        </div>
      )}
      {draft && (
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
                  { value: "markdown", label: "Edit" },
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
      )}
    </section>
  );
}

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
  const changed = text.trim() !== (account ?? "");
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
    <div className="flex max-w-80 flex-col items-start gap-2">
      <Field
        label="GitHub account"
        mono
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && changed && void save()}
        error={error}
        hint="Name only. The login stays with the GitHub CLI (gh auth login)."
        placeholder="octocat"
        autoComplete="off"
      />
      {(changed || !account) && (
        <Button
          size="sm"
          variant={account ? "secondary" : "primary"}
          busy={busy}
          disabled={!changed}
          onClick={() => void save()}
        >
          Save account
        </Button>
      )}
    </div>
  );
}

/** Once the pull request exists: its number, branches, state and description. */
export function PullRequestCard({ job }: { job: Job }) {
  const openExternal = useOpenExternal();
  const pr = job.pr!;
  return (
    <section aria-label="Pull request" className="flex max-w-215 flex-col gap-3">
      <Card className="flex flex-wrap items-center gap-3 px-4 py-3">
        <Icon name="branch" size={16} className="shrink-0 text-text-tertiary" />
        <div className="min-w-0 flex-1">
          <div className="truncate text-[13px] font-medium text-text" title={pr.title}>
            <span className="font-mono">#{pr.number}</span> {pr.title}
          </div>
          <div className="truncate font-mono text-[11px] text-text-muted">
            {job.jobBranch} into {pr.base}
          </div>
        </div>
        {pr.state === "merged" ? (
          <Badge tone="success" icon="merge">
            Merged
          </Badge>
        ) : pr.state === "closed" ? (
          <Badge icon="x">Closed</Badge>
        ) : pr.unreadable ? (
          <Badge tone="warning" icon="alert">
            Unreadable
          </Badge>
        ) : (
          <Badge icon="branch">Open</Badge>
        )}
        <Button
          size="sm"
          icon="external"
          onClick={() => openExternal(() => openLink(pr.url))}
          aria-label={`Open pull request #${pr.number} on GitHub`}
        >
          GitHub
        </Button>
      </Card>
      {pr.body.trim() && (
        <Card className="p-4 text-[13px] text-text-secondary">
          <Markdown text={pr.body} />
        </Card>
      )}
    </section>
  );
}

/** GitHub's checks of the pull request; a failed one reads its log when it is opened. */
export function CiSection({
  job,
  refreshing,
  onRefresh,
  onSend,
}: {
  job: Job;
  refreshing: boolean;
  onRefresh: () => void;
  onSend: (check: string) => void;
}) {
  const checks = job.ci?.checks ?? [];
  // GitHub hands out a run's logs only once all of it is done.
  const going = checks.some((c) => c.state === "running" || c.state === "pending");
  return (
    <section aria-label="Pull request checks" className="flex flex-col gap-2">
      <SectionHeader
        title="CI, on GitHub"
        meta={job.pr?.unreadable ? "Unreadable" : checks.length > 0 ? checkTally(checks) : undefined}
        action={
          job.pr?.state === "open" && (
            <Button size="sm" variant="ghost" icon="refresh" busy={refreshing} onClick={onRefresh}>
              Refresh
            </Button>
          )
        }
      />
      {job.pr?.unreadable ? (
        <p className="text-[12px] text-text-muted">{unreadablePrText(job.pr.unreadable)}</p>
      ) : checks.length === 0 ? (
        <p className="text-[12px] text-text-muted">
          {!job.pr
            ? "Starts by itself once the pull request is open."
            : job.pr.state === "open"
              ? "No checks have reported yet. They show here as GitHub starts them."
              : "No result was saved."}
        </p>
      ) : (
        <CheckList
          label="CI checks"
          checks={checks.map((c) => ({ ...c, duration: c.durationSecs != null ? `${c.durationSecs}s` : "" }))}
          details={(c) =>
            c.state === "fail" ? (
              <FailedCi jobId={job.id} check={c} ready={!going} onSend={() => onSend(c.name)} />
            ) : (
              <p>
                {c.state === "pass"
                  ? "Passed. Its log is on GitHub."
                  : c.state === "notRun"
                    ? "Didn't run, usually because an earlier check failed."
                    : "Its result shows here when GitHub is done."}
              </p>
            )
          }
        />
      )}
    </section>
  );
}

/** Reads the check's log once GitHub has it, which is when the other checks are done too. */
function FailedCi({
  jobId,
  check,
  ready,
  onSend,
}: {
  jobId: string;
  check: CiCheck;
  ready: boolean;
  onSend: () => void;
}) {
  const [log, setLog] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!ready) return;
    let live = true;
    setError(null);
    reviewApi
      .prCheckLog(jobId, check.name)
      .then((text) => live && setLog(text))
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
  }, [jobId, check.name, ready]);
  return (
    <>
      <CheckLog
        log={error ?? log}
        none={
          !ready
            ? "GitHub shows its log when the other checks are done."
            : log === null
              ? "Loading the log"
              : "No log was available for this check."
        }
      />
      <div className="flex">
        <Button size="sm" icon="chat" onClick={onSend}>
          Hand to an agent
        </Button>
      </div>
    </>
  );
}

/** Reads the pull request's checks again; and hands a failure to an agent, after showing the exact text. */
export function useCi(job: Job, onJobChange: (job: Job) => void) {
  const toast = useToast();
  const [refreshing, setRefreshing] = useState(false);
  const [preview, setPreview] = useState<{ check: string; text: string } | null>(null);
  const [sending, setSending] = useState(false);

  const refresh = useCallback(async () => {
    setRefreshing(true);
    try {
      onJobChange(await reviewApi.refreshPrChecks(job.id));
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setRefreshing(false);
    }
  }, [job.id, onJobChange, toast]);

  const ask = async (check: string) => {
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
      // A pull request exists only once its job is over, so none of the job's own agents is left to take it.
      if (sent.delivery.kind === "assigned")
        toast.show({ tone: "success", message: "Failure sent to the agent as a new task." });
      else openChatWith({ text: sent.message, folder: job.repoPath });
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setSending(false);
      setPreview(null);
    }
  };

  const dialog: ReactNode = (
    <Dialog
      open={preview !== null}
      onClose={() => !sending && setPreview(null)}
      closeDisabled={sending}
      title="Hand this failure to an agent?"
      description="The job has finished, so its agents are gone. This exact text goes into the message box of a new chat in the job's folder. Nothing is sent until you send it there."
      footer={
        <>
          <Button size="sm" onClick={() => setPreview(null)} disabled={sending} data-autofocus>
            Cancel
          </Button>
          <Button size="sm" variant="primary" icon="chat" busy={sending} onClick={() => void send()}>
            Open in a new chat
          </Button>
        </>
      }
    >
      <pre className="max-h-72 overflow-auto rounded-md bg-surface-sunk p-3 font-mono text-[12px] whitespace-pre-wrap text-text-secondary">
        {preview?.text}
      </pre>
    </Dialog>
  );
  return { refreshing, refresh: () => void refresh(), ask: (check: string) => void ask(check), dialog };
}

/** Merge asks first, with Cancel focused, because it can't be undone from here. */
export function MergeDialog({
  job,
  open,
  onClose,
  onJobChange,
}: {
  job: Job;
  open: boolean;
  onClose: () => void;
  onJobChange: (job: Job) => void;
}) {
  const pr = job.pr!;
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const merge = async () => {
    setBusy(true);
    try {
      onJobChange(await reviewApi.mergePr(job.id));
      toast.show({ tone: "success", message: `Pull request #${pr.number} merged into ${pr.base}.` });
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setBusy(false);
      onClose();
    }
  };
  return (
    <Dialog
      open={open}
      onClose={() => !busy && onClose()}
      closeDisabled={busy}
      size="sm"
      title={`Merge pull request #${pr.number} into ${pr.base}?`}
      description="The merge happens on GitHub and cannot be undone from the hub."
      bodyDescribes
      footer={
        <>
          <Button size="sm" onClick={onClose} disabled={busy} data-autofocus>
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
  );
}
