// The open chat's live context (T-072, owner mockup 2026-12-12): what the agent is doing now
// and its plan, the folder's uncommitted changes, this chat's tokens, cost and time, the
// project, and the build job started from the chat. Rows sit below the Context row
// (ChatContextCard) in the right-hand panel; each is a Disclosure that remembers if it's open.
import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../chats/client";
import { useLiveChat, type LiveItem } from "../chats/liveRuns";
import { chatKey, type ChatStats, type ChatSummary, type PlanTask } from "../chats/api";
import type { Job } from "../jobs/api";
import { agentStatusDot, isJobActive, jobSpan } from "../jobs/display";
import type { DiffFile } from "../artifacts/diff";
import { openArtifact } from "../artifacts/store";
import { formatElapsed, formatMb, formatTokens, formatUsd } from "../lib/format";
import { formatDuration, toTimestampMs } from "../lib/time";
import { useNow } from "../lib/useNow";
import { chatRam, useRamNow } from "../ram/useRam";
import {
  Badge,
  Button,
  Disclosure,
  EmptyState,
  Icon,
  ListRow,
  Meter,
  ProviderMark,
  StatusDot,
  toProvider,
  type Tone,
} from "../ui";
import { currentActivity, stepLine } from "./ActivityTrail";

/** Files listed before "and N more". */
const MAX_FILES = 8;
/** Recent steps shown under the current one. */
const RECENT_STEPS = 3;
/** Project instruction files the agents read, checked in the chat's folder. */
const INSTRUCTION_FILES = ["CLAUDE.md", "AGENTS.md", "GEMINI.md"];

export function ChatLivePanel({
  chat,
  jobs,
  tasks,
  onOpenJob,
}: {
  chat: ChatSummary;
  jobs: Job[];
  /** The chat's task list as the chat shows it (live, or the transcript's while unfinished). */
  tasks: PlanTask[] | null;
  onOpenJob: (jobId: string) => void;
}) {
  const live = useLiveChat(chat);
  const running = live.run !== null;
  const folder = chat.folder;
  const editsSeen = live.items.filter((it) => it.kind === "tool").length;
  return (
    <>
      <ActivityRow items={live.items} running={running} startedAt={live.run?.startedAt ?? null} tasks={tasks} />
      {folder && (
        <FilesRow folder={folder} items={live.items} running={running} tick={live.doneCount} steps={editsSeen} />
      )}
      <ChatTotalsRow
        chat={chat}
        running={running}
        runId={live.run?.id ?? ""}
        items={live.items}
        tick={live.doneCount}
      />
      {folder && <ProjectRow folder={folder} tick={live.doneCount} />}
      <TeamRow chatId={chat.id} jobs={jobs} onOpenJob={onOpenJob} />
    </>
  );
}

// ---- Working / Idle -------------------------------------------------------------------

function ActivityRow({
  items,
  running,
  startedAt,
  tasks,
}: {
  items: LiveItem[];
  running: boolean;
  startedAt: number | null;
  tasks: PlanTask[] | null;
}) {
  const now = useNow(running ? 1000 : 30_000);
  const activity = running ? currentActivity(items) : null;
  // Steps of the latest reply, newest first; the current one is shown above them.
  const steps: { icon: ReturnType<typeof stepLine>["icon"]; text: string; at?: number }[] = [];
  for (let i = items.length - 1; i >= 0 && steps.length < RECENT_STEPS + 1; i--) {
    const it = items[i];
    if (it.kind === "user") break;
    if (it.kind === "tool") steps.push({ ...stepLine(it.tool, it.detail), at: it.at });
  }
  if (running && activity) steps.shift();
  const worked = [...items].reverse().find((it) => it.kind === "worked");
  const lastWorked = worked?.kind === "worked" ? worked : null;
  const summary = running
    ? startedAt
      ? formatElapsed(Math.floor((now - startedAt) / 1000))
      : null
    : lastWorked?.at
      ? now - lastWorked.at < 60_000
        ? "just now"
        : `${formatDuration(now - lastWorked.at)} ago`
      : null;
  const done = tasks?.filter((t) => t.status === "completed").length ?? 0;

  return (
    <Disclosure
      id="panel.activity"
      title={running ? "Working" : "Idle"}
      lead={<StatusDot status={running ? "running" : "idle"} />}
      summary={summary}
      attention={running}
      defaultOpen
    >
      {running ? (
        <div className="flex min-w-0 items-center gap-2 text-[13px] text-text">
          <Icon name={activity?.icon ?? "sparkle"} size={14} className="shrink-0 text-text-tertiary" />
          <span className="min-w-0 flex-1 truncate">{activity?.text ?? "Thinking…"}</span>
        </div>
      ) : (
        <span className="text-[12px] text-text-secondary">
          {lastWorked ? `Last reply took ${formatElapsed(lastWorked.seconds)}.` : "Waiting for your next message."}
        </span>
      )}
      {steps.length > 0 && (
        <ul className="flex flex-col gap-1" aria-label="Recent steps">
          {steps.slice(0, RECENT_STEPS).map((s, i) => (
            <li key={i} className="flex min-w-0 items-center gap-2 text-[12px] text-text-muted">
              <Icon name={s.icon} size={12} className="shrink-0" />
              <span className="min-w-0 flex-1 truncate font-mono text-[11px]">{s.text}</span>
              {s.at && <span className="shrink-0 tabular-nums">{formatDuration(Math.max(0, now - s.at))}</span>}
            </li>
          ))}
        </ul>
      )}
      {tasks && tasks.length > 0 && (
        <>
          <div className="h-px bg-line" aria-hidden="true" />
          <div className="flex items-center justify-between text-[12px]">
            <span className="text-text-secondary">Plan</span>
            <span className="font-mono text-[11px] text-text-muted tabular-nums">
              {done}/{tasks.length}
            </span>
          </div>
          {/* Progress, not a limit: the bar never turns warning or danger. */}
          <Meter value={done} max={tasks.length} ariaLabel="Plan progress" warnAt={101} dangerAt={101} />
          <ul className="flex flex-col gap-1.5" aria-label="Plan">
            {tasks.map((t) => (
              <li key={t.id} className="flex items-start gap-2 text-[12px]">
                <PlanMark status={t.status} />
                <span
                  className={
                    t.status === "completed"
                      ? "text-text-muted line-through"
                      : t.status === "in_progress"
                        ? "text-text"
                        : "text-text-secondary"
                  }
                >
                  {t.subject}
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
    </Disclosure>
  );
}

function PlanMark({ status }: { status: PlanTask["status"] }) {
  return (
    <span className="flex h-[18px] w-3.5 shrink-0 items-center justify-center">
      {status === "completed" ? (
        <Icon name="check" size={12} className="text-success" />
      ) : (
        <StatusDot status={status === "in_progress" ? "running" : "idle"} />
      )}
    </span>
  );
}

// ---- Files changed --------------------------------------------------------------------

const KIND: Record<DiffFile["status"], { letter: string; tone: Tone; label: string }> = {
  added: { letter: "A", tone: "success", label: "Added" },
  modified: { letter: "M", tone: "accent", label: "Modified" },
  deleted: { letter: "D", tone: "danger", label: "Deleted" },
  renamed: { letter: "R", tone: "neutral", label: "Renamed" },
  copied: { letter: "C", tone: "neutral", label: "Copied" },
};

function FilesRow({
  folder,
  items,
  running,
  tick,
  steps,
}: {
  folder: string;
  items: LiveItem[];
  running: boolean;
  tick: number;
  steps: number;
}) {
  const [files, setFiles] = useState<DiffFile[] | null>(null);
  const [isRepo, setIsRepo] = useState(true);
  const [reload, setReload] = useState(0);
  // While a reply runs, re-read a moment after each new tool step (edits land after the step).
  useEffect(() => {
    if (!running || steps === 0) return;
    const t = setTimeout(() => setReload((n) => n + 1), 1500);
    return () => clearTimeout(t);
  }, [running, steps]);
  useEffect(() => {
    let alive = true;
    // The artifacts client and diff parser load only for chats in a folder.
    void Promise.all([import("../artifacts/client"), import("../artifacts/diff")])
      .then(([{ api: artifacts }, { parseDiff }]) =>
        artifacts.diff(folder, null, null).then((d) => {
          if (!alive) return;
          setIsRepo(d.isRepo);
          setFiles(d.isRepo ? parseDiff(d.diff) : []);
        }),
      )
      .catch(() => alive && setFiles(null));
    return () => {
      alive = false;
    };
  }, [folder, tick, running, reload]);

  // The file the agent is editing now, as a path relative to the folder.
  const editing = useMemo(() => {
    if (!running) return null;
    for (let i = items.length - 1; i >= 0; i--) {
      const it = items[i];
      if (it.kind === "user") return null;
      if (it.kind === "tool") return /edit|write|patch|replace/i.test(it.tool) ? it.detail.replace(/\\/g, "/") : null;
    }
    return null;
  }, [items, running]);

  if (!isRepo) return null;
  const list = files ?? [];
  const added = list.reduce((n, f) => n + f.added, 0);
  const removed = list.reduce((n, f) => n + f.removed, 0);
  return (
    <Disclosure
      id="panel.files"
      title="Files changed"
      icon="diff"
      summary={
        files === null ? null : list.length === 0 ? (
          "None"
        ) : (
          <span className="font-mono text-[11px] tabular-nums">
            {list.length} · <span className="text-success">+{added}</span>{" "}
            <span className="text-danger">−{removed}</span>
          </span>
        )
      }
      defaultOpen
    >
      {files === null ? (
        <span className="text-[12px] text-text-muted">Reading changes…</span>
      ) : list.length === 0 ? (
        <span className="text-[12px] text-text-muted">No uncommitted changes in this folder.</span>
      ) : (
        <ul className="-mx-2 flex flex-col">
          {list.slice(0, MAX_FILES).map((f) => {
            const kind = KIND[f.status];
            const parts = f.path.split("/");
            const name = parts.pop() ?? f.path;
            const now = editing !== null && editing.endsWith(f.path);
            return (
              <li key={f.path}>
                <ListRow
                  mono
                  title={`${kind.label}: ${f.path}`}
                  onClick={() => openArtifact({ kind: "diff", root: folder, path: f.path })}
                  lead={
                    <Badge tone={kind.tone} mono className="w-5 justify-center px-0">
                      {kind.letter}
                    </Badge>
                  }
                  trail={
                    <>
                      {now && (
                        <span title="Being edited now" className="flex items-center">
                          <StatusDot status="running" />
                          <span className="sr-only">Being edited now</span>
                        </span>
                      )}
                      <span className="text-[11px] tabular-nums">
                        {f.added > 0 && <span className="text-success">+{f.added}</span>}
                        {f.added > 0 && f.removed > 0 && " "}
                        {f.removed > 0 && <span className="text-danger">−{f.removed}</span>}
                      </span>
                    </>
                  }
                >
                  <span className={f.status === "deleted" ? "text-text-muted line-through" : "text-text"}>{name}</span>
                  {parts.length > 0 && <span className="ml-1.5 text-text-muted">{parts.join("/")}</span>}
                </ListRow>
              </li>
            );
          })}
          {list.length > MAX_FILES && (
            <li className="px-2 pt-1 text-[12px] text-text-muted">and {list.length - MAX_FILES} more</li>
          )}
        </ul>
      )}
      <div className="flex gap-1.5">
        <Button
          size="sm"
          variant="secondary"
          icon="diff"
          className="flex-1 justify-center"
          disabled={list.length === 0}
          onClick={() => openArtifact({ kind: "diff", root: folder })}
        >
          Review changes
        </Button>
        <Button
          size="sm"
          variant="ghost"
          icon="folder"
          iconOnly
          title="Open the file tree"
          onClick={() => openArtifact({ kind: "tree", root: folder })}
        >
          Files
        </Button>
      </div>
    </Disclosure>
  );
}

// ---- This chat ------------------------------------------------------------------------

const BILLING_LABEL = { plan: "plan", api: "API", quota: "quota", local: "local" } as const;

function ChatTotalsRow({
  chat,
  running,
  runId,
  items,
  tick,
}: {
  chat: ChatSummary;
  running: boolean;
  runId: string;
  items: LiveItem[];
  tick: number;
}) {
  const [stats, setStats] = useState<ChatStats | null>(null);
  const [poll, setPoll] = useState(0);
  const key = chatKey(chat);
  const keyRef = useRef(key);
  keyRef.current = key;
  // A Claude Code session file grows while the reply runs: re-read it every 10 s.
  useEffect(() => {
    if (!running) return;
    const t = setInterval(() => setPoll((n) => n + 1), 10_000);
    return () => clearInterval(t);
  }, [running]);
  useEffect(() => {
    if (chat.isNew) {
      setStats(null);
      return;
    }
    let alive = true;
    api
      .getChatStats(chat.tool, chat.id)
      .then((s) => alive && keyRef.current === key && setStats(s))
      .catch(() => alive && setStats(null));
    return () => {
      alive = false;
    };
  }, [key, chat.isNew, chat.tool, chat.id, tick, running, poll]);
  const ramNow = useRamNow();
  const ram = running ? chatRam(ramNow, runId) : undefined;
  const lastWorked = [...items].reverse().find((it) => it.kind === "worked");
  const peakMb = ram?.peakMb ?? (lastWorked?.kind === "worked" ? lastWorked.peakMb : undefined);

  if (!stats) {
    return (
      <Disclosure id="panel.chat" title="This chat" icon="usage" summary={null} defaultOpen>
        <span className="text-[12px] text-text-muted">
          {chat.isNew ? "Totals show after the first reply." : "Reading totals…"}
        </span>
      </Disclosure>
    );
  }
  const tokens = stats.inputTokens + stats.outputTokens;
  const billing = stats.models[0]?.billing ?? "local";
  const costLabel = stats.costUsd !== null ? formatUsd(stats.costUsd) : BILLING_LABEL[billing];
  const max = Math.max(1, ...stats.turns.map((t) => t.tokens));
  return (
    <Disclosure
      id="panel.chat"
      title="This chat"
      icon={stats.costUsd !== null ? "dollar" : "usage"}
      summary={
        <span className="tabular-nums">{stats.costUsd !== null ? costLabel : `${formatTokens(tokens)} tok`}</span>
      }
      defaultOpen
    >
      <div className="grid grid-cols-3 gap-2">
        <Stat
          label="Cost"
          value={stats.costUsd !== null ? formatUsd(stats.costUsd) : "—"}
          hint={stats.costUsd !== null ? "API" : `on ${BILLING_LABEL[billing]}`}
        />
        <Stat
          label="Tokens"
          value={formatTokens(tokens)}
          hint={`${stats.turnCount} turn${stats.turnCount === 1 ? "" : "s"}`}
        />
        <Stat label="Time" value={stats.busyMs > 0 ? formatDuration(stats.busyMs) : "—"} hint="agent busy" />
      </div>
      {stats.turns.length > 1 && (
        <div className="flex flex-col gap-1">
          <span className="text-[11px] text-text-muted">Tokens per turn</span>
          <div
            role="img"
            aria-label={`Tokens per turn, latest ${formatTokens(stats.turns[stats.turns.length - 1].tokens)}`}
            className="flex h-8 items-end gap-1"
          >
            {stats.turns.map((t, i) => (
              <span
                key={`${t.startedMs}-${i}`}
                title={`${formatTokens(t.tokens)} tokens`}
                className={`min-h-[2px] flex-1 rounded-[2px] ${
                  running && i === stats.turns.length - 1 ? "bg-accent" : "bg-line-strong"
                }`}
                style={{ height: `${(t.tokens / max) * 100}%` }}
              />
            ))}
          </div>
        </div>
      )}
      <div className="flex flex-col gap-1.5">
        <Row label="Input" value={`${formatTokens(stats.inputTokens)} tok`} />
        <Row label="Output" value={`${formatTokens(stats.outputTokens)} tok`} />
        {stats.cacheReadTokens > 0 && <Row label="Cache read" value={`${formatTokens(stats.cacheReadTokens)} tok`} />}
        {ram?.running && ram.mb > 0 ? (
          <Row label="Memory" value={`${formatMb(ram.mb)} · peak ${formatMb(ram.peakMb)}`} />
        ) : peakMb ? (
          <Row label="Memory" value={`peak ${formatMb(peakMb)}`} />
        ) : null}
      </div>
      {stats.models.length > 0 && (
        <>
          <div className="h-px bg-line" aria-hidden="true" />
          <ul className="flex flex-col gap-2" aria-label="Models">
            {stats.models.map((m) => {
              const provider = toProvider(m.source ?? m.tool);
              const share = m.costUsd !== null ? formatUsd(m.costUsd) : BILLING_LABEL[m.billing];
              return (
                <li key={`${m.tool}:${m.source}:${m.model}`} className="flex min-w-0 items-center gap-2">
                  {provider ? <ProviderMark provider={provider} size="sm" /> : <span className="size-5 shrink-0" />}
                  <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-text">{m.model}</span>
                  <span className="shrink-0 text-[11px] text-text-muted tabular-nums">
                    {m.turns > 0 ? `${m.turns} turn${m.turns === 1 ? "" : "s"} · ${share}` : share}
                  </span>
                </li>
              );
            })}
          </ul>
        </>
      )}
      {!stats.complete && (
        <span className="text-[11px] text-text-muted">
          Antigravity doesn't report usage, so its turns aren't counted.
        </span>
      )}
    </Disclosure>
  );
}

function Stat({ label, value, hint }: { label: string; value: string; hint: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5 rounded-md border border-line bg-bg px-2 py-1.5">
      <span className="text-[10px] tracking-wide text-text-muted uppercase">{label}</span>
      <span className="truncate text-[16px] font-light text-text tabular-nums">{value}</span>
      <span className="truncate text-[10px] text-text-muted">{hint}</span>
    </div>
  );
}

/** The end of a long path, which is the part that tells folders apart. */
function tail(text: string, max: number): string {
  return text.length > max ? `…${text.slice(text.length - max + 1)}` : text;
}

function Row({ label, value, title, mono = false }: { label: string; value: string; title?: string; mono?: boolean }) {
  return (
    <div className="flex items-baseline justify-between gap-3 text-[12px]">
      <span className="shrink-0 text-text-secondary">{label}</span>
      <span
        title={title ?? value}
        className={`min-w-0 truncate text-right text-text-muted tabular-nums ${mono ? "font-mono text-[11px]" : ""}`}
      >
        {value}
      </span>
    </div>
  );
}

// ---- Project --------------------------------------------------------------------------

function ProjectRow({ folder, tick }: { folder: string; tick: number }) {
  const [git, setGit] = useState<{ isRepo: boolean; branch: string | null; dirty: number } | null>(null);
  const [instructions, setInstructions] = useState<string[] | null>(null);
  useEffect(() => {
    let alive = true;
    void import("../artifacts/client").then(({ api: artifacts }) => {
      artifacts
        .gitLog(folder, 1)
        .then((l) => alive && setGit({ isRepo: l.isRepo, branch: l.branch, dirty: l.dirty }))
        .catch(() => alive && setGit(null));
      void Promise.all(
        INSTRUCTION_FILES.map((name) =>
          artifacts
            .readFile(folder, name)
            .then(() => name)
            .catch(() => null),
        ),
      ).then((found) => alive && setInstructions(found.filter((n): n is string => n !== null)));
    });
    return () => {
      alive = false;
    };
  }, [folder, tick]);
  const name = folder.split(/[\\/]/).filter(Boolean).pop() ?? folder;
  return (
    <Disclosure
      id="panel.project"
      title="Project"
      icon="folder"
      summary={<span className="font-mono text-[11px]">{git?.branch ?? name}</span>}
    >
      <Row label="Folder" value={tail(folder, 34)} title={folder} mono />
      {git?.isRepo ? (
        <>
          <Row label="Branch" value={git.branch ?? "detached"} mono />
          <Row
            label="Uncommitted"
            value={git.dirty === 0 ? "None" : `${git.dirty} file${git.dirty === 1 ? "" : "s"}`}
          />
        </>
      ) : (
        git && <Row label="Git" value="Not a repository" />
      )}
      {instructions && (
        <Row
          label="Instructions"
          value={instructions.length ? instructions.join(", ") : "None"}
          mono={instructions.length > 0}
        />
      )}
    </Disclosure>
  );
}

// ---- Team -----------------------------------------------------------------------------

function TeamRow({ chatId, jobs, onOpenJob }: { chatId: string; jobs: Job[]; onOpenJob: (jobId: string) => void }) {
  const now = useNow(1000);
  const job = useMemo(
    () =>
      jobs
        .filter((j) => j.chatId === chatId)
        .sort((a, b) => toTimestampMs(b.createdAt) - toTimestampMs(a.createdAt))[0] ?? null,
    [jobs, chatId],
  );
  if (!job) {
    return (
      <Disclosure id="panel.team" title="Team" icon="roster" summary="No job">
        <EmptyState icon="roster" title="No job from this chat">
          Ask the assistant to build something and its team shows up here.
        </EmptyState>
      </Disclosure>
    );
  }
  const active = isJobActive(job);
  const runningAgents = job.agents.filter((a) => a.status === "running").length;
  const { startMs, endMs } = jobSpan(job, now);
  return (
    <Disclosure
      id="panel.team"
      title="Team"
      icon="roster"
      summary={active ? `${runningAgents} running` : job.status === "completed" ? "Done" : job.status}
      attention={active}
    >
      <div className="flex min-w-0 items-center gap-2 text-[13px] text-text">
        <StatusDot
          status={
            active ? "running" : job.status === "completed" ? "done" : job.status === "failed" ? "failed" : "idle"
          }
        />
        <span className="min-w-0 flex-1 truncate">{job.title}</span>
        <span className="shrink-0 font-mono text-[11px] text-text-muted tabular-nums">
          {formatDuration(endMs - startMs)}
        </span>
      </div>
      <ul className="flex flex-col gap-2" aria-label="Agents">
        {job.agents.map((a) => {
          const provider = toProvider(a.provider);
          const dot = agentStatusDot(a.status);
          return (
            <li key={a.id} className="flex min-w-0 items-center gap-2">
              {provider ? <ProviderMark provider={provider} size="sm" /> : <span className="size-5 shrink-0" />}
              <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-text">{a.model}</span>
              <span className="max-w-[40%] shrink-0 truncate text-[11px] text-text-muted">{a.role}</span>
              <span title={dot.label} className="flex items-center">
                <StatusDot status={dot.status} />
                <span className="sr-only">{dot.label}</span>
              </span>
            </li>
          );
        })}
      </ul>
      <Button size="sm" variant="secondary" icon="jobs" className="justify-center" onClick={() => onOpenJob(job.id)}>
        Open job
      </Button>
    </Disclosure>
  );
}
