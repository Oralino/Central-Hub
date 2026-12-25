// Diff artifact (T-064): the lines the agent changed, file by file. Accept keeps a hunk and
// marks it reviewed; Reject takes it back out of the working tree (saved first, with Undo).
// Line comments collect at the bottom and go to the chat's composer in one message, with
// the file and line of each. A commit's patch opens here read-only.
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Badge,
  Button,
  Callout,
  ConfirmDialog,
  EmptyState,
  Icon,
  ListRow,
  Segmented,
  inputClass,
  textareaClass,
  useToast,
} from "../ui";
import { api } from "./client";
import { reviewApi } from "../review/client";
import type { ReviewComment, Severity } from "../review/api";
import { CommentThread } from "../review/CommentThread";
import { threadAt } from "../review/display";
import { useThreadController, type ThreadController } from "../review/threadStore";
import { filePatch, hunkKey, hunkPatch, parseDiff, splitRows, type DiffFile, type DiffLine, type Hunk } from "./diff";
import { BodyState, SubHeader, VersionPicker, useArtifactExport } from "./parts";
import {
  addVersion,
  baseName,
  hasCommentSink,
  notifyFilesChanged,
  openArtifact,
  sendToAgent,
  takePendingSource,
  type ArtifactSpec,
} from "./store";
import type { BodyProps } from "./ArtifactPanel";
import type { DiffResult } from "./api";

type DiffSpec = Extract<ArtifactSpec, { kind: "diff" }>;
type Mark = "accepted" | "rejected";

interface LineComment {
  id: number;
  path: string;
  line: number;
  side: "new" | "old";
  code: string;
  text: string;
}

/** Lines shown per file before "Show all"; keeps huge generated files from freezing the panel. */
const FILE_LINE_CAP = 1500;

const STATUS_LETTER: Record<DiffFile["status"], { letter: string; tone: string; label: string }> = {
  added: { letter: "A", tone: "text-success", label: "Added" },
  deleted: { letter: "D", tone: "text-danger", label: "Deleted" },
  modified: { letter: "M", tone: "text-warning", label: "Modified" },
  renamed: { letter: "R", tone: "text-warning", label: "Renamed" },
  copied: { letter: "C", tone: "text-warning", label: "Copied" },
};

/** Narrower than this, the file list starts folded: it is 224px wide and code needs the rest. */
const LIST_MIN_WIDTH = 600;

export default function DiffArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as DiffSpec;
  const toast = useToast();
  // The build job whose review this diff belongs to: its branch (T-091), or one task's worktree (T-161).
  const job = spec.jobId ?? spec.reviewJob;
  // A commit's patch and a job's diffs are read only: nothing is reverted here.
  const readOnly = !!spec.commit || !!job;
  const [result, setResult] = useState<DiffResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [mode, setMode] = useState<"unified" | "split">("unified");
  const [marks, setMarks] = useState<Record<string, Mark>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [comments, setComments] = useState<LineComment[]>([]);
  const [draft, setDraft] = useState<{ path: string; line: number; side: "new" | "old"; code: string } | null>(null);
  const [viewing, setViewing] = useState<number | null>(null);
  const [confirmRejectAll, setConfirmRejectAll] = useState(false);
  const [confirmSend, setConfirmSend] = useState(false);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  // The file list folds away in a narrow panel, where it would leave the changes no room, until the
  // owner shows or hides it (T-151). Picking a file there folds it again.
  const [listChoice, setListChoice] = useState<boolean | null>(null);
  const [narrow, setNarrow] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = rootRef.current;
    if (!el) return;
    const observer = new ResizeObserver(() => {
      // Zero while another tab is in front: keep what it was.
      if (el.clientWidth > 0) setNarrow(el.clientWidth < LIST_MIN_WIDTH);
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  const showList = listChoice ?? !narrow;
  const commentSeq = useRef(0);
  const fileRefs = useRef(new Map<string, HTMLElement>());
  // With review on, a job diff shows the reviewer's and the owner's comments as one thread and a
  // new comment joins it (T-092); otherwise comments queue here until sent to the agent.
  const thread = useThreadController(job);
  const threaded = thread?.enabled ? thread : null;

  const load = useCallback(
    async (source: "opened" | "agent" | "owner" | "refresh") => {
      setLoading(true);
      try {
        const r = spec.jobId
          ? await reviewApi.jobDiff(spec.jobId)
          : spec.commit
            ? await api.commitDiff(spec.root, spec.commit)
            : await api.diff(spec.root, spec.base ?? null, spec.path ?? null);
        setResult(r);
        setError(null);
        if (r.isRepo) addVersion(artifact.id, r.diff, source);
      } catch (e) {
        setError(String(e));
      } finally {
        setLoading(false);
      }
    },
    [spec.root, spec.base, spec.path, spec.commit, spec.jobId, artifact.id],
  );

  const firstRev = useRef(true);
  useEffect(() => {
    if (firstRev.current) {
      firstRev.current = false;
      void load("opened");
    } else void load(takePendingSource(artifact.id) as "agent" | "refresh");
  }, [artifact.rev]); // eslint-disable-line react-hooks/exhaustive-deps

  const shownText =
    viewing !== null ? (artifact.versions.find((v) => v.n === viewing)?.text ?? "") : (result?.diff ?? "");
  const files = useMemo(() => parseDiff(shownText), [shownText]);
  const live = viewing === null && !readOnly;
  const shown = files.filter((f) => !filter || f.path.toLowerCase().includes(filter.toLowerCase()));
  const added = files.reduce((n, f) => n + f.added, 0);
  const removed = files.reduce((n, f) => n + f.removed, 0);
  const hunkCount = files.reduce((n, f) => n + f.hunks.length, 0);
  const reviewed = files.reduce((n, f) => n + f.hunks.filter((h) => marks[hunkKey(f, h)]).length, 0);

  useArtifactExport(artifact.id, {
    text: () => shownText,
    fileName: spec.commit ? `${spec.commit.slice(0, 7)}.patch` : `${baseName(spec.root)}-changes.patch`,
    openFolder: true,
  });

  const reject = async (file: DiffFile, hunk: Hunk | null) => {
    const key = hunk ? hunkKey(file, hunk) : file.path;
    setBusy(key);
    try {
      const patch = hunk ? hunkPatch(file, hunk) : filePatch(file);
      const { backupId } = await api.revertHunk(spec.root, patch);
      if (hunk) setMarks((m) => ({ ...m, [key]: "rejected" }));
      toast.show({
        tone: "info",
        message: hunk ? `Reverted a change in ${baseName(file.path)}` : `Reverted ${baseName(file.path)}`,
        action: {
          label: "Undo",
          onClick: () => {
            void api
              .reapplyHunk(spec.root, backupId)
              .then(() => notifyFilesChanged(spec.root, null, "refresh"))
              .catch((e) => toast.show({ tone: "danger", message: String(e) }));
          },
        },
      });
      notifyFilesChanged(spec.root, [file.path], "owner");
    } catch (e) {
      toast.show({ tone: "danger", message: String(e) });
    } finally {
      setBusy(null);
    }
  };

  const accept = (file: DiffFile, hunk: Hunk | null) => {
    setMarks((m) => {
      const next = { ...m };
      for (const h of hunk ? [hunk] : file.hunks) next[hunkKey(file, h)] = "accepted";
      return next;
    });
  };

  const acceptAll = () => {
    const next: Record<string, Mark> = { ...marks };
    for (const f of files) for (const h of f.hunks) if (!next[hunkKey(f, h)]) next[hunkKey(f, h)] = "accepted";
    setMarks(next);
  };

  const rejectAll = async () => {
    setConfirmRejectAll(false);
    for (const f of files) {
      if (f.binary || !f.hunks.length) continue;
      const pending = f.hunks.filter((h) => !marks[hunkKey(f, h)]);
      if (pending.length === f.hunks.length) await reject(f, null);
      else for (const h of pending) await reject(f, h);
    }
  };

  const addComment = (text: string, severity: Severity = "must") => {
    if (!draft || !text.trim()) return;
    if (threaded) {
      const { path, line, side } = draft;
      setDraft(null);
      threaded
        .add({ path, line, side, severity, text: text.trim() })
        .catch((e) => toast.show({ tone: "danger", message: String(e) }));
      return;
    }
    setComments((c) => [...c, { id: ++commentSeq.current, ...draft, text: text.trim() }]);
    setDraft(null);
  };

  const commentsText = () =>
    [
      "Review comments on your changes:",
      "",
      ...comments.map(
        (c) => `- ${c.path}:${c.line}${c.side === "old" ? " (removed line)" : ""}: ${c.text}\n  > ${c.code.trim()}`,
      ),
    ].join("\n");

  // A job's diff (T-091): the comments go to the job's agent. When no agent can take them (the job
  // is over), the exact text goes to the open chat's message box or the clipboard instead.
  const sendJobComments = async (jobId: string) => {
    setConfirmSend(false);
    try {
      const sent = await reviewApi.sendDiffComments(
        jobId,
        comments.map(({ path, line, side, code, text }) => ({ path, line, side, code, text })),
      );
      if (sent.delivery.kind === "assigned") {
        toast.show({ tone: "success", message: "Comments sent to the agent as a new task" });
        setComments([]);
        return;
      }
      if (sendToAgent(sent.message)) {
        toast.show({ tone: "info", message: `${sent.delivery.reason} The comments are in the chat's message box.` });
        setComments([]);
        return;
      }
      await navigator.clipboard.writeText(sent.message);
      toast.show({ tone: "info", message: `${sent.delivery.reason} The comments were copied to the clipboard.` });
    } catch (e) {
      toast.show({ tone: "danger", message: String(e) });
    }
  };

  const sendComments = async () => {
    const body = commentsText();
    if (sendToAgent(body)) {
      toast.show({ tone: "success", message: "Comments added to the chat's message box" });
      setComments([]);
    } else {
      try {
        await navigator.clipboard.writeText(body);
        toast.show({ tone: "info", message: "No chat is open, so the comments were copied to the clipboard" });
      } catch {
        toast.show({ tone: "danger", message: "Open the chat to send these comments." });
      }
    }
  };

  const jump = (path: string) => {
    setSelected(path);
    if (narrow) setListChoice(null);
    fileRefs.current.get(path)?.scrollIntoView({ block: "start", behavior: "smooth" });
  };

  // "Show in the changes" in the Review view: its line, or the file when the line is not in the diff.
  const focus = thread?.focus ?? null;
  const loaded = files.length > 0;
  useEffect(() => {
    if (!focus || !loaded) return;
    setFilter("");
    setSelected(focus.path);
    const frame = requestAnimationFrame(() => {
      const file = fileRefs.current.get(focus.path);
      const line = file?.querySelector(`[data-line="${focus.side}:${focus.line}"]`);
      (line ?? file)?.scrollIntoView({ block: line ? "center" : "start" });
    });
    return () => cancelAnimationFrame(frame);
  }, [focus, loaded]);

  const title = spec.commit
    ? `Commit ${spec.commit.slice(0, 7)}`
    : `Changes against ${result?.baseLabel ?? spec.base ?? "HEAD"}`;

  return (
    <div ref={rootRef} className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        wrap
        right={
          <>
            <Button
              variant="ghost"
              size="sm"
              icon="layers"
              iconOnly
              aria-label={showList ? "Hide the file list" : "Show the file list"}
              aria-pressed={showList}
              title="File list"
              onClick={() => setListChoice(!showList)}
            />
            <Segmented
              size="sm"
              aria-label="Diff layout"
              value={mode}
              onChange={setMode}
              options={[
                { value: "unified", label: "Unified" },
                { value: "split", label: "Split" },
              ]}
            />
            <Button
              variant="ghost"
              size="sm"
              icon="refresh"
              iconOnly
              aria-label="Refresh"
              title="Refresh"
              onClick={() => void load("refresh")}
            />
            {live && files.length > 0 && (
              <>
                <Button
                  size="sm"
                  variant="danger"
                  onClick={() => setConfirmRejectAll(true)}
                  disabled={reviewed === hunkCount}
                >
                  Reject all
                </Button>
                <Button size="sm" icon="check" onClick={acceptAll} disabled={reviewed === hunkCount}>
                  Accept all
                </Button>
              </>
            )}
          </>
        }
      >
        <span className="truncate text-text-secondary">{title}</span>
        {files.length > 0 && (
          <span className="shrink-0 font-mono text-[11px]">
            <span className="text-success">+{added}</span> <span className="text-danger">−{removed}</span>
            <span className="text-text-muted">
              , {files.length} file{files.length === 1 ? "" : "s"}
            </span>
          </span>
        )}
        {live && hunkCount > 0 && (
          <Badge
            tone={reviewed === hunkCount ? "success" : "neutral"}
            icon={reviewed === hunkCount ? "check" : undefined}
          >
            {reviewed} of {hunkCount} reviewed
          </Badge>
        )}
        {artifact.versions.length > 1 && (
          <VersionPicker versions={artifact.versions} viewing={viewing} onView={setViewing} />
        )}
      </SubHeader>

      {error && <BodyState error={error} onRetry={() => void load("refresh")} />}
      {!error && loading && !result && <BodyState loading />}
      {result && !result.isRepo && (
        <EmptyState icon="branch" title="This folder isn't a git repository">
          Changes are tracked with git. Run git init in the terminal to start tracking this folder.
        </EmptyState>
      )}
      {result?.isRepo && files.length === 0 && !loading && (
        <EmptyState
          icon="check"
          title={spec.commit ? "This commit changes no text" : spec.jobId ? "Nothing merged yet" : "No changes"}
        >
          {spec.commit
            ? "It may only change file modes or binary files."
            : spec.jobId
              ? "A task's changes show here once it is merged into the job's branch."
              : "The working tree matches the last commit."}
        </EmptyState>
      )}
      {result?.truncated && (
        <Callout tone="warning" className="m-3 mb-0">
          The diff is over 4 MB, so the last files are left out. Open the folder to see every change.
        </Callout>
      )}

      {files.length > 0 && (
        <div className="flex min-h-0 flex-1">
          <nav
            aria-label="Changed files"
            hidden={!showList}
            className="flex w-56 shrink-0 flex-col border-r border-line bg-surface-sunk"
          >
            <div className="p-2">
              <input
                className={inputClass({ size: "sm" })}
                placeholder="Filter files"
                aria-label="Filter changed files"
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
              />
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto px-1.5 pb-2">
              {shown.map((f) => {
                const s = STATUS_LETTER[f.status];
                const done = f.hunks.length > 0 && f.hunks.every((h) => marks[hunkKey(f, h)]);
                return (
                  <ListRow
                    key={f.path}
                    selected={selected === f.path}
                    title={f.path}
                    onClick={() => jump(f.path)}
                    lead={
                      <span
                        aria-label={s.label}
                        className={`w-3 text-center font-mono text-[11px] font-semibold ${s.tone}`}
                      >
                        {s.letter}
                      </span>
                    }
                    trail={
                      <>
                        {done && <Icon name="check" size={12} className="text-success" />}
                        <span className="font-mono text-[11px]">
                          <span className="text-success">+{f.added}</span>{" "}
                          <span className="text-danger">−{f.removed}</span>
                        </span>
                      </>
                    }
                  >
                    <span className="text-text">{baseName(f.path)}</span>
                    <span className="ml-1.5 text-[11px] text-text-muted">
                      {f.path.split("/").slice(0, -1).join("/")}
                    </span>
                  </ListRow>
                );
              })}
            </div>
          </nav>

          <div className="min-h-0 min-w-0 flex-1 overflow-auto bg-surface-sunk">
            {shown.map((f) => (
              <section
                key={f.path}
                ref={(el) => {
                  if (el) fileRefs.current.set(f.path, el);
                  else fileRefs.current.delete(f.path);
                }}
                aria-label={f.path}
                className="border-b border-line"
              >
                <div className="sticky top-0 z-[1] flex h-9 items-center gap-2 border-b border-line bg-surface-card px-3 text-[12px]">
                  <span className={`font-mono text-[11px] font-semibold ${STATUS_LETTER[f.status].tone}`}>
                    {STATUS_LETTER[f.status].letter}
                  </span>
                  <span className="min-w-0 overflow-hidden">
                    <Button
                      variant="ghost"
                      size="sm"
                      className="max-w-full font-mono"
                      title={`Open ${f.path}`}
                      disabled={f.status === "deleted"}
                      onClick={() =>
                        openArtifact({ kind: "code", root: spec.root, path: f.path, line: f.hunks[0]?.newStart })
                      }
                    >
                      <span className="truncate">
                        {f.status === "renamed" ? `${f.oldPath} → ${f.newPath}` : narrow ? baseName(f.path) : f.path}
                      </span>
                    </Button>
                  </span>
                  <span className="shrink-0 font-mono text-[11px]">
                    <span className="text-success">+{f.added}</span> <span className="text-danger">−{f.removed}</span>
                  </span>
                  {threaded && <FileThreadBadge comments={threaded.comments.filter((c) => c.path === f.path)} />}
                  {live && f.hunks.length > 1 && (
                    <span className="ml-auto flex shrink-0 gap-1.5">
                      <Button size="sm" variant="ghost" busy={busy === f.path} onClick={() => void reject(f, null)}>
                        Reject file
                      </Button>
                      <Button size="sm" variant="ghost" icon="check" onClick={() => accept(f, null)}>
                        Accept file
                      </Button>
                    </span>
                  )}
                </div>
                {f.binary && <p className="px-4 py-3 text-[12px] text-text-muted">Binary file, not shown.</p>}
                {(() => {
                  let budget = expanded.has(f.path) ? Infinity : FILE_LINE_CAP;
                  const out = [];
                  for (const h of f.hunks) {
                    if (budget <= 0) break;
                    budget -= h.lines.length;
                    const key = hunkKey(f, h);
                    out.push(
                      <HunkView
                        key={key}
                        hunk={h}
                        mode={mode}
                        mark={marks[key]}
                        live={live}
                        busy={busy === key}
                        onAccept={() => accept(f, h)}
                        onReject={() => void reject(f, h)}
                        onUnmark={() =>
                          setMarks((m) => {
                            const next = { ...m };
                            delete next[key];
                            return next;
                          })
                        }
                        onComment={(line, side, code) => setDraft({ path: f.path, line, side, code })}
                        draft={draft && draft.path === f.path ? draft : null}
                        onSaveDraft={addComment}
                        onCancelDraft={() => setDraft(null)}
                        comments={comments.filter((c) => c.path === f.path)}
                        onDeleteComment={(id) => setComments((c) => c.filter((x) => x.id !== id))}
                        thread={threaded}
                        threadFile={f.path}
                      />,
                    );
                  }
                  if (budget <= 0 && !expanded.has(f.path))
                    out.push(
                      <div key="more" className="px-4 py-3">
                        <Button size="sm" onClick={() => setExpanded((s) => new Set(s).add(f.path))}>
                          Show all {f.hunks.reduce((n, h) => n + h.lines.length, 0)} lines
                        </Button>
                      </div>,
                    );
                  return out;
                })()}
              </section>
            ))}
          </div>
        </div>
      )}

      {comments.length > 0 && (
        <div className="flex h-12 shrink-0 items-center gap-3 border-t border-line bg-surface-card px-4 text-[12px]">
          <Icon name="comment" size={14} className="text-text-tertiary" />
          <span className="text-text-secondary">
            {comments.length} comment{comments.length === 1 ? "" : "s"} for the agent
          </span>
          <span className="ml-auto flex gap-2">
            <Button size="sm" variant="ghost" onClick={() => setComments([])}>
              Discard
            </Button>
            <Button
              size="sm"
              variant="primary"
              icon="send"
              onClick={() => (job ? setConfirmSend(true) : void sendComments())}
            >
              {job || hasCommentSink() ? "Send to agent" : "Copy comments"}
            </Button>
          </span>
        </div>
      )}

      <ConfirmDialog
        open={confirmSend}
        title="Send these comments to the agent?"
        confirmLabel="Send to agent"
        cancelLabel="Cancel"
        onConfirm={() => job && void sendJobComments(job)}
        onCancel={() => setConfirmSend(false)}
      >
        <pre className="max-h-64 overflow-auto rounded-md bg-surface-sunk p-3 font-mono text-[12px] whitespace-pre-wrap text-text-secondary">
          {commentsText()}
        </pre>
      </ConfirmDialog>

      <ConfirmDialog
        open={confirmRejectAll}
        title="Reject every change not yet reviewed?"
        tone="danger"
        confirmLabel="Reject changes"
        cancelLabel="Keep them"
        onConfirm={() => void rejectAll()}
        onCancel={() => setConfirmRejectAll(false)}
      >
        <p>
          The unreviewed changes in {files.filter((f) => f.hunks.some((h) => !marks[hunkKey(f, h)])).length} files are
          taken back out of the working tree. Each one is saved first, so Undo on its notice puts it back.
        </p>
      </ConfirmDialog>
    </div>
  );
}

function HunkView({
  hunk,
  mode,
  mark,
  live,
  busy,
  onAccept,
  onReject,
  onUnmark,
  onComment,
  draft,
  onSaveDraft,
  onCancelDraft,
  comments,
  onDeleteComment,
  thread,
  threadFile,
}: {
  hunk: Hunk;
  mode: "unified" | "split";
  mark?: Mark;
  live: boolean;
  busy: boolean;
  onAccept: () => void;
  onReject: () => void;
  onUnmark: () => void;
  onComment: (line: number, side: "new" | "old", code: string) => void;
  draft: { line: number; side: "new" | "old" } | null;
  onSaveDraft: (text: string, severity?: Severity) => void;
  onCancelDraft: () => void;
  comments: LineComment[];
  onDeleteComment: (id: number) => void;
  /** The job's review thread, when review is on; its comments show under their line. */
  thread: ThreadController | null;
  threadFile: string;
}) {
  const [hover, setHover] = useState<string | null>(null);
  const done = !!mark;
  const lineKey = (l: DiffLine) => (l.newNo !== null ? `n${l.newNo}` : `o${l.oldNo}`);
  const anchor = (l: DiffLine): [number, "new" | "old"] =>
    l.newNo !== null ? [l.newNo, "new"] : [l.oldNo ?? 0, "old"];
  /** "new:12", so a comment's line can be found. */
  const lineId = (l: DiffLine) => `${anchor(l)[1]}:${anchor(l)[0]}`;
  const isDraftAt = (l: DiffLine) => {
    if (!draft) return false;
    const [n, side] = anchor(l);
    return draft.line === n && draft.side === side;
  };
  const commentsAt = (l: DiffLine) => {
    const [n, side] = anchor(l);
    return comments.filter((c) => c.line === n && c.side === side);
  };
  const tint = (t: DiffLine["type"]) => (t === "add" ? "bg-success-tint" : t === "del" ? "bg-danger-tint" : "");
  const sign = (t: DiffLine["type"]) => (t === "add" ? "+" : t === "del" ? "−" : " ");

  const commentButton = (l: DiffLine) =>
    hover === lineKey(l) && l.type !== "note" ? (
      <span className="absolute top-0 left-0">
        <Button
          variant="secondary"
          size="sm"
          iconOnly
          icon="comment"
          aria-label={`Comment on line ${anchor(l)[0]}`}
          className="size-5!"
          onClick={() => onComment(anchor(l)[0], anchor(l)[1], l.text)}
        />
      </span>
    ) : null;

  const threadAtLine = (l: DiffLine): ReviewComment[] => {
    if (!thread) return [];
    const [n, side] = anchor(l);
    return threadAt(thread.comments, threadFile, n, side);
  };

  const extras = (l: DiffLine, cols: number) => (
    <>
      {threadAtLine(l).length > 0 && (
        <tr>
          <td colSpan={cols} className="border-y border-line bg-surface-sunk px-3 py-2">
            <div className="sticky left-3 max-w-2xl">
              <CommentThread comments={threadAtLine(l)} onDismiss={thread?.dismiss} />
            </div>
          </td>
        </tr>
      )}
      {commentsAt(l).map((c) => (
        <tr key={c.id}>
          <td colSpan={cols} className="border-y border-line bg-surface-card px-3 py-2">
            <div className="sticky left-3 flex max-w-md items-start gap-2 font-sans text-[12px]">
              <Icon name="comment" size={13} className="mt-0.5 text-text-tertiary" />
              <span className="flex-1 whitespace-pre-wrap text-text">{c.text}</span>
              <Button
                variant="ghost"
                size="sm"
                iconOnly
                icon="trash"
                aria-label="Delete comment"
                onClick={() => onDeleteComment(c.id)}
              />
            </div>
          </td>
        </tr>
      ))}
      {isDraftAt(l) && (
        <tr>
          <td colSpan={cols} className="border-y border-line bg-surface-card px-3 py-2">
            <div className="sticky left-3 max-w-md">
              <CommentBox
                onSave={onSaveDraft}
                onCancel={onCancelDraft}
                threaded={thread ? { reopens: thread.reopens } : null}
              />
            </div>
          </td>
        </tr>
      )}
    </>
  );

  return (
    <div className={done ? "opacity-60" : ""}>
      <div className="flex h-8 items-center gap-2 border-b border-line bg-surface-raised px-3 font-mono text-[11px] text-text-muted">
        <span className="truncate">
          {hunk.header.replace(/ @@.*$/, " @@")}
          {hunk.section && <span className="ml-2 text-text-tertiary">{hunk.section}</span>}
        </span>
        <span className="ml-auto flex shrink-0 items-center gap-1.5 font-sans">
          {mark === "accepted" && (
            <Badge tone="success" icon="check">
              Accepted
            </Badge>
          )}
          {mark === "rejected" && (
            <Badge tone="danger" icon="undo">
              Reverted
            </Badge>
          )}
          {live && mark === "accepted" && (
            <Button size="sm" variant="ghost" onClick={onUnmark}>
              Unmark
            </Button>
          )}
          {live && !done && (
            <>
              <Button
                size="sm"
                variant="ghost"
                busy={busy}
                onClick={onReject}
                aria-label={`Reject change at line ${hunk.newStart}`}
              >
                Reject
              </Button>
              <Button size="sm" icon="check" onClick={onAccept} aria-label={`Accept change at line ${hunk.newStart}`}>
                Accept
              </Button>
            </>
          )}
        </span>
      </div>
      <table
        className="w-full border-collapse font-mono text-[12px] leading-[20px]"
        onMouseLeave={() => setHover(null)}
      >
        <tbody>
          {mode === "unified"
            ? hunk.lines.map((l, i) => (
                <Fragment key={i}>
                  <tr data-line={lineId(l)} className={tint(l.type)} onMouseEnter={() => setHover(lineKey(l))}>
                    <td className="relative w-11 min-w-11 border-r border-line pr-2 text-right text-text-muted select-none">
                      {commentButton(l)}
                      {l.oldNo ?? ""}
                    </td>
                    <td className="w-11 min-w-11 border-r border-line pr-2 text-right text-text-muted select-none">
                      {l.newNo ?? ""}
                    </td>
                    <td
                      className={`w-5 min-w-5 text-center select-none ${l.type === "add" ? "text-success" : l.type === "del" ? "text-danger" : "text-text-muted"}`}
                    >
                      {sign(l.type)}
                    </td>
                    <td
                      className={`pr-4 whitespace-pre ${l.type === "note" ? "text-text-muted italic" : "text-text-secondary"}`}
                    >
                      {l.text || " "}
                    </td>
                  </tr>
                  {extras(l, 4)}
                </Fragment>
              ))
            : splitRows(hunk).map((r, i) => {
                const l = r.right ?? r.left!;
                return (
                  <Fragment key={i}>
                    <tr data-line={lineId(l)} onMouseEnter={() => setHover(lineKey(l))}>
                      <td
                        className={`relative w-11 min-w-11 border-r border-line pr-2 text-right text-text-muted select-none ${r.left ? tint(r.left.type) : ""}`}
                      >
                        {commentButton(l)}
                        {r.left?.oldNo ?? ""}
                      </td>
                      <td
                        className={`w-1/2 max-w-0 truncate border-r border-line px-2 whitespace-pre text-text-secondary ${r.left ? tint(r.left.type) : "bg-surface-raised"}`}
                      >
                        {r.left ? r.left.text || " " : ""}
                      </td>
                      <td
                        className={`w-11 min-w-11 border-r border-line pr-2 text-right text-text-muted select-none ${r.right ? tint(r.right.type) : ""}`}
                      >
                        {r.right?.newNo ?? ""}
                      </td>
                      <td
                        className={`w-1/2 max-w-0 truncate px-2 whitespace-pre text-text-secondary ${r.right ? tint(r.right.type) : "bg-surface-raised"}`}
                      >
                        {r.right ? r.right.text || " " : ""}
                      </td>
                    </tr>
                    {extras(l, 4)}
                  </Fragment>
                );
              })}
        </tbody>
      </table>
    </div>
  );
}

/** "2 comments" on a file's header, warning while any is still open. */
function FileThreadBadge({ comments }: { comments: ReviewComment[] }) {
  if (comments.length === 0) return null;
  const open = comments.filter((c) => c.status === "open" || c.status === "fixing").length;
  return (
    <Badge tone={open > 0 ? "warning" : "neutral"} icon="comment">
      {comments.length} comment{comments.length === 1 ? "" : "s"}
      {open > 0 ? ` (${open} open)` : ""}
    </Badge>
  );
}

function CommentBox({
  onSave,
  onCancel,
  threaded,
}: {
  onSave: (text: string, severity?: Severity) => void;
  onCancel: () => void;
  /** In the job's review thread: the comment has a severity and may re-open an approval. */
  threaded?: { reopens: boolean } | null;
}) {
  const [text, setText] = useState("");
  const [severity, setSeverity] = useState<Severity>("must");
  const box = useRef<HTMLTextAreaElement>(null);
  // Focus without scrolling the wide diff sideways.
  useEffect(() => box.current?.focus({ preventScroll: true }), []);
  const save = () => onSave(text, severity);
  return (
    <div className="flex flex-col gap-2 font-sans">
      <textarea
        ref={box}
        rows={2}
        className={textareaClass}
        placeholder="What should the agent change here?"
        aria-label="Comment for the agent"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) save();
          if (e.key === "Escape") {
            e.stopPropagation();
            onCancel();
          }
        }}
      />
      {threaded && (
        <>
          <Segmented
            size="sm"
            aria-label="How serious is this comment"
            value={severity}
            onChange={setSeverity}
            options={[
              { value: "must", label: "Must fix" },
              { value: "suggestion", label: "Suggestion" },
            ]}
          />
          <p className="text-[11px] text-text-muted">
            {threaded.reopens
              ? "The review is approved. Your comment opens it again: it goes to the writer as a new review round."
              : "Your comment joins the thread and goes to the writer with the reviewer's open comments."}
          </p>
        </>
      )}
      <div className="flex justify-end gap-2">
        <Button size="sm" variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
        <Button size="sm" disabled={!text.trim()} onClick={save} shortcut="Ctrl ↵">
          Add comment
        </Button>
      </div>
    </div>
  );
}
