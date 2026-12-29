// The approval dialog (T-065, mockup states a to d): one permission request from a Claude Code
// chat or build-job worker, answered by the owner. Safe choice first: focus starts on Deny (or
// Keep planning), Esc and the close button deny, a backdrop click does nothing. Allow once is the
// primary; "Allow for this chat/job" shows the exact rule it saves and is hidden, with the
// reason, when the request can only be allowed once. Y, A (S for plans) and N answer too, except
// in the first 600 ms and while the reason box has focus.
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { Job } from "../jobs/api";
import { Badge, Button, Callout, Dialog, Icon, Markdown, textareaClass, type IconName } from "../ui";
import type { ApprovalAnswer, ApprovalRequest } from "./api";
import {
  actionNoun,
  answerKeyAllowed,
  inputText,
  outsideFolder,
  relativePath,
  shortAction,
  useCountdown,
} from "./describe";

/** Keys typed this soon after opening are ignored, so a stray keystroke can't answer. */
const KEY_GUARD_MS = 600;
/** Longest preview of new file content, in lines. */
const MAX_PREVIEW_LINES = 40;

export function ApprovalDialog({
  request,
  others,
  chatTitle,
  job,
  onAnswer,
}: {
  request: ApprovalRequest;
  /** The other requests still waiting, oldest first. */
  others: ApprovalRequest[];
  chatTitle?: string;
  job?: Job;
  onAnswer: (answer: ApprovalAnswer) => Promise<void>;
}) {
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const openedAt = useRef(Date.now());
  const plan = request.kind === "plan";
  const isJob = request.source.kind === "job";
  const scope = isJob ? "job" : "chat";
  const countdown = useCountdown(request.expiresAtMs);

  async function send(answer: ApprovalAnswer) {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await onAnswer(answer);
    } catch (e) {
      setError(typeof e === "string" ? e : e instanceof Error ? e.message : "The answer didn't reach the agent.");
      setBusy(false);
    }
  }
  const deny = () => void send({ kind: "deny", reason: reason.trim() || null });
  const sendRef = useRef(send);
  sendRef.current = send;
  const denyRef = useRef(deny);
  denyRef.current = deny;

  // A new request in the same dialog starts fresh.
  useEffect(() => {
    openedAt.current = Date.now();
    setReason("");
    setBusy(false);
    setError(null);
  }, [request.id]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.ctrlKey || e.altKey || e.metaKey || e.repeat) return;
      if (Date.now() - openedAt.current < KEY_GUARD_MS) return;
      if (!answerKeyAllowed(e, null, true)) return;
      const key = e.key.toLowerCase();
      if (key === "n") denyRef.current();
      else if (key === "y") void sendRef.current(plan ? { kind: "approvePlanAcceptEdits" } : { kind: "allowOnce" });
      else if (key === "s" && plan) void sendRef.current({ kind: "allowOnce" });
      else if (key === "a" && request.canSwitchAuto) void sendRef.current({ kind: "allowSwitchAuto" });
      else if (key === "a" && !plan && request.rule) void sendRef.current({ kind: "allowAlways" });
      else return;
      e.preventDefault();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [plan, request.rule, request.canSwitchAuto]);

  const rel = relativePath(request.target, request.cwd);
  const who = isJob && request.source.kind === "job" ? request.source.role : (request.asker ?? request.agent);
  const title = plan
    ? "Approve this plan?"
    : request.kind === "file"
      ? isJob
        ? `Allow ${who} to ${request.toolName} ${rel}?`
        : `Allow ${request.toolName} to ${rel}?`
      : request.kind === "command"
        ? isJob
          ? `Allow ${who} to run ${short(request.target, 40)}?`
          : `Run this ${request.toolName} command?`
        : `Allow ${request.toolName}?`;
  const where = chatTitle ? ` in ${chatTitle}` : "";
  const description = isJob
    ? `${job ? job.title : "A build job"} needs an answer before this worker can continue.`
    : plan
      ? `${who} finished planning in Plan only mode.`
      : request.kind === "file"
        ? `${who} wants to change a file${where}.`
        : request.kind === "command"
          ? `${who} wants to run a command${where}.`
          : `${who} wants to use ${request.toolName}${where}.`;

  return (
    <Dialog
      open
      onClose={deny}
      title={title}
      description={description}
      size="lg"
      closeDisabled={busy}
      backdropClose={false}
      footer={
        <>
          <span className="mr-auto flex items-center gap-1 text-[11px] text-text-muted">
            Starts on {plan ? "Keep planning" : "Deny"}. Esc {plan ? "too" : "denies"}.
          </span>
          {plan ? (
            <>
              <Button size="sm" icon="undo" shortcut="N" onClick={deny} disabled={busy} data-autofocus>
                Keep planning
              </Button>
              <Button size="sm" icon="shield" shortcut="S" onClick={() => void send({ kind: "allowOnce" })} busy={busy}>
                Approve, ask for each edit
              </Button>
              <Button
                size="sm"
                variant="primary"
                icon="check"
                shortcut="Y"
                onClick={() => void send({ kind: "approvePlanAcceptEdits" })}
                disabled={busy}
              >
                Approve, accept edits
              </Button>
            </>
          ) : (
            <>
              <Button size="sm" icon="x" shortcut="N" onClick={deny} disabled={busy} data-autofocus>
                Deny
              </Button>
              {request.canSwitchAuto && (
                <Button
                  size="sm"
                  icon="shield"
                  shortcut="A"
                  onClick={() => void send({ kind: "allowSwitchAuto" })}
                  disabled={busy}
                >
                  Allow and switch to Auto
                </Button>
              )}
              {!request.canSwitchAuto && request.rule && (
                <Button
                  size="sm"
                  icon="shield"
                  shortcut="A"
                  onClick={() => void send({ kind: "allowAlways" })}
                  disabled={busy}
                >
                  Allow for this {scope}
                </Button>
              )}
              <Button
                size="sm"
                variant="primary"
                icon="check"
                shortcut="Y"
                onClick={() => void send({ kind: "allowOnce" })}
                busy={busy}
              >
                Allow once
              </Button>
            </>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-3">
        {(others.length > 0 || countdown) && (
          <div className="flex flex-wrap items-center gap-1.5">
            {others.length > 0 && <Badge icon="layers">{`${others.length} more waiting`}</Badge>}
            {countdown && (
              <span role="timer" aria-live="off">
                <Badge tone="warning" icon="clock" mono>
                  {plan ? `Auto-keeps planning in ${countdown}` : `Auto-denies in ${countdown}`}
                </Badge>
              </span>
            )}
          </div>
        )}

        <Meta request={request} job={job} />

        {request.kind === "command" && <CommandBody request={request} />}
        {request.kind === "file" && <FileChanges request={request} />}
        {plan && <PlanBody request={request} />}
        {request.kind === "other" && Object.keys(request.input).length > 0 && (
          <pre className="max-h-48 overflow-auto rounded-lg border border-line bg-surface-card px-3 py-2.5 font-mono text-[12px] text-text">
            {JSON.stringify(request.input, null, 2)}
          </pre>
        )}

        {!plan && <RuleBox request={request} scope={scope} />}

        {others.length > 0 && <Queue others={others} />}

        <div className="flex flex-col gap-1.5">
          <label htmlFor={`approval-reason-${request.id}`} className="text-[12px] text-text-secondary">
            {plan
              ? "If you keep planning, tell the agent what to change (optional)"
              : `If you deny, tell the ${isJob ? "worker" : "agent"} why (optional)`}
          </label>
          <textarea
            id={`approval-reason-${request.id}`}
            rows={2}
            value={reason}
            maxLength={2000}
            onChange={(e) => setReason(e.target.value)}
            placeholder={
              plan
                ? "e.g. Skip the docs for now and also cover the receipts page"
                : request.kind === "command"
                  ? "e.g. Use the existing build folder"
                  : "e.g. Only fix the date helper"
            }
            className={`${textareaClass} resize-none`}
          />
        </div>

        {plan && (
          <Callout tone="info">
            Nothing has been changed yet. After you approve, the agent starts editing: asking for each edit, or
            accepting edits for the rest of this reply.
          </Callout>
        )}
        {error && <Callout tone="danger">{error}</Callout>}
      </div>
    </Dialog>
  );
}

export function short(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}

function MetaRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-[11px] text-text-muted">{label}</dt>
      <dd className="flex min-w-0 items-center gap-1.5 text-[13px] break-all text-text">{children}</dd>
    </>
  );
}

function Meta({ request, job }: { request: ApprovalRequest; job?: Job }) {
  const s = request.source;
  const toolIcon: IconName = request.kind === "command" ? "terminal" : request.kind === "file" ? "file" : "tool";
  return (
    <dl className="m-0 grid grid-cols-[96px_minmax(0,1fr)] items-center gap-x-3 gap-y-1.5">
      {s.kind === "job" ? (
        <>
          <MetaRow label="Job">
            <span className="font-mono">{s.jobId}</span>
            {job && <span className="truncate">{job.title}</span>}
          </MetaRow>
          <MetaRow label="Worker">{s.role}</MetaRow>
          <MetaRow label="Provider">
            Claude CLI <span className="font-mono">{s.model}</span>
          </MetaRow>
          <MetaRow label="Task">
            <span className="font-mono">{s.taskId}</span>
            {job?.tasks.find((t) => t.id === s.taskId)?.title}
          </MetaRow>
        </>
      ) : null}
      {request.kind !== "plan" && (
        <MetaRow label={request.kind === "command" ? "Shell" : "Tool"}>
          <Badge icon={toolIcon}>{request.toolName}</Badge>
        </MetaRow>
      )}
      {request.kind === "file" && (
        <MetaRow label="File">
          <span className="font-mono">{relativePath(request.target, request.cwd)}</span>
          {outsideFolder(request) && (
            <Badge tone="warning" icon="alert">
              Outside the work folder
            </Badge>
          )}
        </MetaRow>
      )}
      <MetaRow label={s.kind === "job" ? "Worktree" : request.kind === "command" ? "Runs in" : "Work folder"}>
        {s.kind === "job" && <Icon name="branch" size={13} className="shrink-0 text-text-muted" />}
        <span className="font-mono">{request.cwd}</span>
      </MetaRow>
    </dl>
  );
}

export function CommandBody({ request }: { request: ApprovalRequest }) {
  const said = inputText(request, "description");
  return (
    <>
      <div className="-mb-1.5 text-[11px] text-text-muted">Exact command</div>
      <pre className="m-0 overflow-x-auto rounded-lg border border-line bg-surface-card px-3 py-2.5 font-mono text-[12px] leading-[18px] whitespace-pre text-text">
        {request.target}
      </pre>
      <div className="-mb-1.5 text-[11px] text-text-muted">
        What the agent says it does <span>(from the agent, not checked by the hub)</span>
      </div>
      <p className="m-0 text-[13px] text-text-secondary">{said?.trim() || "No description from the agent."}</p>
    </>
  );
}

type DiffLine = { kind: "ctx" | "add" | "del"; text: string };

/** Old and new text as lines: the shared start and end as context, the middle removed then added. */
function editLines(before: string, after: string): DiffLine[] {
  const a = before.split("\n");
  const b = after.split("\n");
  let p = 0;
  while (p < a.length && p < b.length && a[p] === b[p]) p++;
  let s = 0;
  while (s < a.length - p && s < b.length - p && a[a.length - 1 - s] === b[b.length - 1 - s]) s++;
  return [
    ...a.slice(0, p).map((text) => ({ kind: "ctx" as const, text })),
    ...a.slice(p, a.length - s).map((text) => ({ kind: "del" as const, text })),
    ...b.slice(p, b.length - s).map((text) => ({ kind: "add" as const, text })),
    ...a.slice(a.length - s).map((text) => ({ kind: "ctx" as const, text })),
  ];
}

function changeLines(request: ApprovalRequest): { lines: DiffLine[]; newContent: boolean; cut: number } {
  const content = inputText(request, "content") ?? inputText(request, "new_source");
  const oldS = inputText(request, "old_string");
  const newS = inputText(request, "new_string");
  if (oldS !== null && newS !== null) return { lines: editLines(oldS, newS), newContent: false, cut: 0 };
  const edits = request.input.edits;
  if (Array.isArray(edits)) {
    const lines = edits.flatMap((e) => {
      const o = typeof e?.old_string === "string" ? e.old_string : "";
      const n = typeof e?.new_string === "string" ? e.new_string : "";
      return editLines(o, n);
    });
    return { lines, newContent: false, cut: 0 };
  }
  if (content !== null) {
    const all = content.split("\n");
    return {
      lines: all.slice(0, MAX_PREVIEW_LINES).map((text) => ({ kind: "add" as const, text })),
      newContent: true,
      cut: Math.max(0, all.length - MAX_PREVIEW_LINES),
    };
  }
  return { lines: [], newContent: false, cut: 0 };
}

export function FileChanges({ request }: { request: ApprovalRequest }) {
  const { lines, newContent, cut } = changeLines(request);
  if (lines.length === 0) return null;
  const added = lines.filter((l) => l.kind === "add").length + cut;
  const removed = lines.filter((l) => l.kind === "del").length;
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center gap-2 text-[13px] text-text">
        {newContent ? "New content" : "Changes"}
        <Badge tone="success" mono>{`+${added}`}</Badge>
        {removed > 0 && <Badge tone="danger" mono>{`-${removed}`}</Badge>}
      </div>
      <div className="max-h-64 overflow-auto rounded-lg border border-line bg-surface-card p-2 font-mono text-[11px] leading-[17px]">
        {lines.map((l, i) => (
          <div
            key={i}
            className={`whitespace-pre ${
              l.kind === "add"
                ? "bg-success-tint text-success"
                : l.kind === "del"
                  ? "bg-danger-tint text-danger"
                  : "text-text-secondary"
            }`}
          >
            {`${l.kind === "add" ? "+" : l.kind === "del" ? "-" : " "} ${l.text}`}
          </div>
        ))}
        {cut > 0 && <div className="pt-1 text-text-muted">{`… ${cut} more lines`}</div>}
      </div>
    </div>
  );
}

export function PlanBody({ request }: { request: ApprovalRequest }) {
  const plan = inputText(request, "plan");
  return (
    <div className="max-h-[40vh] overflow-y-auto rounded-lg border border-line bg-surface-card px-3.5 py-3 text-[13px] text-text-secondary">
      {plan ? <Markdown text={plan} /> : "The agent sent no plan text."}
    </div>
  );
}

function RuleBox({ request, scope }: { request: ApprovalRequest; scope: "chat" | "job" }) {
  const s = request.source;
  return (
    <div className="flex gap-2.5 rounded-lg border border-line bg-surface-card px-3 py-2.5">
      <Icon name="shield" size={14} className="mt-0.5 shrink-0 text-text-secondary" />
      <div className="flex min-w-0 flex-col gap-1">
        {request.rule ? (
          <>
            <span className="text-[12px] text-text-secondary">
              If you pick Allow for this {scope}, the hub saves this rule:
            </span>
            <code className="self-start rounded-sm border border-line-strong bg-surface-raised px-1.5 py-0.5 font-mono text-[11px] break-all text-text">
              {request.rule}
            </code>
            <span className="text-[11px] text-text-muted">
              Exact {request.kind === "command" ? "command" : "path"} only.{" "}
              {s.kind === "job"
                ? `For ${s.role} in this job only; other workers in the job still ask.`
                : "For this chat only."}{" "}
              Kept until Central closes.
            </span>
            {request.kind === "command" && (
              <span className="text-[11px] text-text-muted">
                Never saved as a prefix. Commands with pipes, redirects or delete verbs can only be allowed once.
              </span>
            )}
          </>
        ) : (
          <>
            <span className="text-[12px] text-text-secondary">
              This {actionNoun(request)} can only be allowed once.
            </span>
            {request.ruleBlocked && <span className="text-[11px] text-text-muted">{request.ruleBlocked}</span>}
          </>
        )}
      </div>
    </div>
  );
}

function Queue({ others }: { others: ApprovalRequest[] }) {
  return (
    <div className="flex gap-2.5 rounded-lg border border-dashed border-line-strong px-3 py-2.5 text-text-secondary">
      <Icon name="layers" size={14} className="mt-0.5 shrink-0" />
      <div className="min-w-0">
        <div className="text-[13px] font-medium text-text">{`${others.length} more waiting`}</div>
        {others.slice(0, 3).map((o) => (
          <div key={o.id} className="mt-0.5 truncate text-[12px]">
            <span className="font-mono">{o.source.kind === "job" ? o.source.role : "Chat"}</span> wants to{" "}
            <span className="font-mono">{shortAction(o)}</span>
          </div>
        ))}
        <div className="mt-1.5 text-[11px] text-text-muted">
          Answer one, the next appears. Requests are answered in the order they were asked.
        </div>
      </div>
    </div>
  );
}
