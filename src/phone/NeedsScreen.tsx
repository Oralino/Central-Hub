// Needs you tab for the phone web app (T-188). Displays real approval requests (commands, file
// edits, plans, questions via askedQuestions) with interactive answers, plus blocked jobs and tasks.
import { useState } from "react";
import { askedQuestions, type ApprovalAnswer, type ApprovalRequest, type AskedQuestion } from "../approvals/api";
import { api as approvalsApi } from "../approvals/client";
import { inputText, outsideFolder, relativePath, shortAction } from "../approvals/describe";
import { formatAge } from "../lib/time";
import type { NeedsYouItem } from "../needsyou/api";
import { kindLabel, waitingFor } from "../needsyou/display";
import { Badge, Button, Callout, Card, EmptyState, ProviderMark, toProvider } from "../ui";

type QuestionPick = { chosen: number[]; other: boolean; text: string };
const EMPTY_PICK: QuestionPick = { chosen: [], other: false, text: "" };

function answerTextFor(q: AskedQuestion, pick: QuestionPick): string {
  const labels = pick.chosen
    .slice()
    .sort((a, b) => a - b)
    .map((idx) => q.options[idx]?.label)
    .filter((label): label is string => Boolean(label));
  const own = pick.other ? pick.text.trim() : "";
  return [...labels, ...(own ? [own] : [])].join(", ");
}

function sourceLabel(request: ApprovalRequest): string {
  if (request.source.kind === "job") return `${request.source.role} (${request.source.jobId})`;
  return request.asker ?? request.agent;
}

function approvalHeadline(request: ApprovalRequest): string {
  if (request.kind === "command") return "Run a command";
  if (request.kind === "file") return `${request.toolName} a file`;
  if (request.kind === "plan") return "Approve this plan";
  if (request.kind === "question") return "Question from agent";
  return shortAction(request);
}

function QuestionApprovalCard({ request, onDone }: { request: ApprovalRequest; onDone: () => void }) {
  const questions = askedQuestions(request.input);
  const [picks, setPicks] = useState<QuestionPick[]>(() => questions.map(() => EMPTY_PICK));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const pickAt = (i: number) => picks[i] ?? EMPTY_PICK;
  const setPick = (i: number, next: QuestionPick) => setPicks((all) => all.map((p, j) => (j === i ? next : p)));

  const answers = questions.map((q, i) => answerTextFor(q, pickAt(i)));
  const complete = questions.length > 0 && answers.every((a) => a.length > 0);

  const send = async (answer: ApprovalAnswer) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await approvalsApi.answerApproval(request.id, answer);
      onDone();
    } catch (err) {
      setError(typeof err === "string" ? err : err instanceof Error ? err.message : "Could not send answer.");
      setBusy(false);
    }
  };

  const provider = toProvider(request.agent) ?? "claudeCode";

  return (
    <Card className="flex flex-col gap-3 p-3.5">
      <div className="flex items-center gap-2.5">
        <ProviderMark provider={provider} size="md" />
        <div className="min-w-0 flex-1">
          <div className="truncate text-sm font-medium text-text">{approvalHeadline(request)}</div>
          <div className="truncate text-xs text-text-muted">{sourceLabel(request)}</div>
        </div>
        <span className="shrink-0 font-mono text-xs text-text-muted tabular-nums">
          {formatAge(request.createdAtMs)}
        </span>
      </div>

      {questions.map((q, qi) => {
        const pick = pickAt(qi);
        const toggleOption = (oi: number) => {
          if (!q.multiSelect) {
            setPick(qi, { chosen: [oi], other: false, text: pick.text });
            return;
          }
          const next = pick.chosen.includes(oi) ? pick.chosen.filter((x) => x !== oi) : [...pick.chosen, oi];
          setPick(qi, { ...pick, chosen: next });
        };
        const toggleOther = () => {
          setPick(qi, q.multiSelect ? { ...pick, other: !pick.other } : { chosen: [], other: true, text: pick.text });
        };

        return (
          <div
            key={`${qi}-${q.question}`}
            role={q.multiSelect ? "group" : "radiogroup"}
            className="flex flex-col gap-2"
          >
            <div>
              {q.header && <span className="block text-xs text-text-muted">{q.header}</span>}
              <p className="text-sm font-medium text-text">{q.question}</p>
            </div>
            {q.options.map((opt, oi) => {
              const selected = pick.chosen.includes(oi);
              return (
                <button
                  key={`${oi}-${opt.label}`}
                  type="button"
                  role={q.multiSelect ? "checkbox" : "radio"}
                  aria-checked={selected}
                  onClick={() => toggleOption(oi)}
                  className={`flex min-h-11 w-full items-start gap-3 rounded-lg border px-3 py-2.5 text-left transition-colors ${
                    selected
                      ? "border-line-strong bg-surface-raised"
                      : "border-line bg-surface-sunk active:bg-surface-raised"
                  }`}
                >
                  <span
                    aria-hidden="true"
                    className={`mt-0.5 flex size-4 shrink-0 items-center justify-center border ${
                      q.multiSelect ? "rounded-xs" : "rounded-full"
                    } ${selected ? "border-text bg-text" : "border-text-muted"}`}
                  >
                    {selected && <span className="size-1.5 rounded-full bg-bg" />}
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block text-sm font-medium text-text">{opt.label}</span>
                    {opt.description && <span className="block text-xs text-text-muted">{opt.description}</span>}
                  </span>
                </button>
              );
            })}
            <div
              className={`flex flex-col rounded-lg border ${
                pick.other ? "border-line-strong bg-surface-raised" : "border-line bg-surface-sunk"
              }`}
            >
              <button
                type="button"
                role={q.multiSelect ? "checkbox" : "radio"}
                aria-checked={pick.other}
                onClick={toggleOther}
                className="flex min-h-11 w-full items-center gap-3 px-3 py-2.5 text-left"
              >
                <span
                  aria-hidden="true"
                  className={`flex size-4 shrink-0 items-center justify-center border ${
                    q.multiSelect ? "rounded-xs" : "rounded-full"
                  } ${pick.other ? "border-text bg-text" : "border-text-muted"}`}
                >
                  {pick.other && <span className="size-1.5 rounded-full bg-bg" />}
                </span>
                <span className="text-sm font-medium text-text">Other</span>
              </button>
              {pick.other && (
                <div className="px-3 pb-3">
                  <input
                    value={pick.text}
                    onChange={(e) => setPick(qi, { ...pick, text: e.target.value })}
                    aria-label={`Your own answer to: ${q.question}`}
                    placeholder="Write your answer"
                    className="h-11 w-full rounded-md border border-line-strong bg-surface-sunk px-3 text-base text-text outline-none placeholder:text-text-muted focus:border-accent focus:shadow-focus"
                  />
                </div>
              )}
            </div>
          </div>
        );
      })}

      {error && <Callout tone="danger">{error}</Callout>}

      <div className="grid grid-cols-2 gap-2">
        <Button
          size="touch"
          variant="secondary"
          disabled={busy}
          onClick={() => void send({ kind: "deny", reason: null })}
          className="justify-center"
        >
          Skip
        </Button>
        <Button
          size="touch"
          variant="primary"
          disabled={!complete}
          busy={busy}
          onClick={() =>
            void send({
              kind: "question",
              answers: Object.fromEntries(questions.map((q, i) => [q.question, answers[i]])),
            })
          }
          className="justify-center"
        >
          Answer
        </Button>
      </div>
    </Card>
  );
}

function ApprovalRequestCard({ request, onDone }: { request: ApprovalRequest; onDone: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (request.kind === "question") {
    return <QuestionApprovalCard request={request} onDone={onDone} />;
  }

  const send = async (answer: ApprovalAnswer) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await approvalsApi.answerApproval(request.id, answer);
      onDone();
    } catch (err) {
      setError(typeof err === "string" ? err : err instanceof Error ? err.message : "Could not send answer.");
      setBusy(false);
    }
  };

  const provider = toProvider(request.agent) ?? "claudeCode";
  const planText = request.kind === "plan" ? inputText(request, "plan") : null;
  const description = request.kind === "command" ? inputText(request, "description") : null;

  return (
    <Card className="flex flex-col gap-3 p-3.5">
      <div className="flex items-center gap-2.5">
        <ProviderMark provider={provider} size="md" />
        <div className="min-w-0 flex-1">
          <div className="truncate text-sm font-medium text-text">{approvalHeadline(request)}</div>
          <div className="truncate text-xs text-text-muted">{sourceLabel(request)}</div>
        </div>
        <span className="shrink-0 font-mono text-xs text-text-muted tabular-nums">
          {formatAge(request.createdAtMs)}
        </span>
      </div>

      {request.kind === "command" && (
        <div className="flex flex-col gap-1.5">
          <pre className="m-0 overflow-x-auto rounded-md border border-line bg-surface-sunk px-3 py-2.5 font-mono text-xs whitespace-pre text-text">
            {request.target}
          </pre>
          {description && <p className="text-xs text-text-secondary">{description}</p>}
        </div>
      )}

      {request.kind === "file" && (
        <div className="flex flex-col gap-1.5">
          <div className="overflow-x-auto rounded-md border border-line bg-surface-sunk px-3 py-2 font-mono text-xs text-text">
            {relativePath(request.target, request.cwd)}
          </div>
          {outsideFolder(request) && (
            <div>
              <Badge tone="warning" icon="alert">
                Outside the work folder
              </Badge>
            </div>
          )}
        </div>
      )}

      {request.kind === "plan" && (
        <div className="max-h-64 overflow-y-auto rounded-md border border-line bg-surface-sunk px-3 py-2.5 text-xs whitespace-pre-wrap text-text-secondary">
          {planText ?? "The agent sent no plan text."}
        </div>
      )}

      {request.kind === "other" && Object.keys(request.input).length > 0 && (
        <pre className="m-0 max-h-48 overflow-auto rounded-md border border-line bg-surface-sunk px-3 py-2.5 font-mono text-xs text-text">
          {JSON.stringify(request.input, null, 2)}
        </pre>
      )}

      {error && <Callout tone="danger">{error}</Callout>}

      {request.kind === "plan" ? (
        <div className="flex flex-col gap-2">
          <div className="grid grid-cols-2 gap-2">
            <Button
              size="touch"
              variant="secondary"
              disabled={busy}
              onClick={() => void send({ kind: "deny", reason: null })}
              className="justify-center"
            >
              Keep planning
            </Button>
            <Button
              size="touch"
              variant="primary"
              busy={busy}
              onClick={() => void send({ kind: "approvePlanAcceptEdits" })}
              className="justify-center"
            >
              Approve plan
            </Button>
          </div>
          <Button
            size="touch"
            variant="secondary"
            disabled={busy}
            onClick={() => void send({ kind: "allowOnce" })}
            className="w-full justify-center"
          >
            Approve, ask for each edit
          </Button>
        </div>
      ) : (
        <div className="flex flex-col gap-2">
          <div className="grid grid-cols-2 gap-2">
            <Button
              size="touch"
              variant="secondary"
              disabled={busy}
              onClick={() => void send({ kind: "deny", reason: null })}
              className="justify-center"
            >
              Deny
            </Button>
            <Button
              size="touch"
              variant="primary"
              busy={busy}
              onClick={() => void send({ kind: "allowOnce" })}
              className="justify-center"
            >
              Allow once
            </Button>
          </div>
          {request.canSwitchAuto ? (
            <Button
              size="touch"
              variant="secondary"
              disabled={busy}
              onClick={() => void send({ kind: "allowSwitchAuto" })}
              className="w-full justify-center"
            >
              Allow and switch to Auto
            </Button>
          ) : request.rule !== null ? (
            <Button
              size="touch"
              variant="secondary"
              disabled={busy}
              onClick={() => void send({ kind: "allowAlways" })}
              className="w-full justify-center"
            >
              Always allow
            </Button>
          ) : (
            <p className="text-xs text-text-muted">{request.ruleBlocked ?? "Can only be allowed once."}</p>
          )}
        </div>
      )}
    </Card>
  );
}

/** Splits needsYouList items into blocked rows and any approval rows not covered by listApprovals. */
export function partitionNeedsItems(
  approvals: ApprovalRequest[],
  items: NeedsYouItem[],
): { blocked: NeedsYouItem[]; unmatchedApprovals: NeedsYouItem[] } {
  const approvalIds = new Set(approvals.map((a) => a.id));
  const blocked: NeedsYouItem[] = [];
  const unmatchedApprovals: NeedsYouItem[] = [];
  for (const item of items) {
    if (item.kind === "blocked") {
      blocked.push(item);
    } else if (!approvalIds.has(item.id) && !approvalIds.has(item.id.replace(/^approval:/, ""))) {
      unmatchedApprovals.push(item);
    }
  }
  return { blocked, unmatchedApprovals };
}

/** Phone Needs you screen showing live approvals, questions, plans and blocked jobs/tasks. */
export function NeedsScreen({
  approvals,
  needsItems,
  loading,
  error,
  onRefresh,
}: {
  approvals: ApprovalRequest[];
  needsItems: NeedsYouItem[];
  loading: boolean;
  error: string | null;
  onRefresh: () => void;
}) {
  const { blocked, unmatchedApprovals } = partitionNeedsItems(approvals, needsItems);
  const total = approvals.length + blocked.length + unmatchedApprovals.length;

  return (
    <div className="flex flex-col gap-3" aria-live="polite">
      {error && <Callout tone="danger">{error}</Callout>}

      {total === 0 ? (
        loading ? (
          <p className="py-6 text-center text-sm text-text-muted">Loading…</p>
        ) : (
          <EmptyState icon="check" title="Nothing needs you">
            Requests from agents and blocked jobs show up here.
          </EmptyState>
        )
      ) : (
        <>
          {approvals.map((req) => (
            <ApprovalRequestCard key={req.id} request={req} onDone={onRefresh} />
          ))}

          {unmatchedApprovals.map((item) => (
            <Card key={item.id} className="flex flex-col gap-2 p-3.5">
              <div className="flex items-center justify-between gap-2">
                <Badge tone="warning" icon="shield">
                  {kindLabel(item.kind)}
                </Badge>
                <span className="font-mono text-xs text-text-muted tabular-nums">{waitingFor(item.since)}</span>
              </div>
              <div className="text-sm font-medium text-text">{item.title}</div>
              {item.reason && <p className="text-xs text-text-secondary">{item.reason}</p>}
            </Card>
          ))}

          {blocked.map((item) => (
            <Card key={item.id} className="flex flex-col gap-2 p-3.5">
              <div className="flex items-center justify-between gap-2">
                <Badge tone="warning" dot="blocked">
                  {kindLabel(item.kind, item.blockKind)}
                </Badge>
                <span className="font-mono text-xs text-text-muted tabular-nums">{waitingFor(item.since)}</span>
              </div>
              <div className="text-sm font-medium text-text">{item.title}</div>
              {item.taskTitle && (
                <div className="text-xs text-text-secondary">
                  {item.taskId && <span className="mr-1.5 font-mono text-text-muted">{item.taskId}</span>}
                  {item.taskTitle}
                </div>
              )}
              {item.reason && <p className="text-xs text-text-tertiary">{item.reason}</p>}
            </Card>
          ))}
        </>
      )}
    </div>
  );
}
