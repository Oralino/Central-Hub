// Status bar at the foot of the side panel (T-151): shown when a chat is open and Overview is in
// neither half. Each live button extracts only stable primitives from useLiveChat so streamed tokens
// don't re-render the bar. Pressing a button opens a popover reusing Overview's own sections.
import { memo, useCallback, useEffect, useRef, useState } from "react";
import type { ChatRef, ChatSummary, PlanTask } from "../chats/api";
import { useLiveChat, type LiveItem } from "../chats/liveRuns";
import { formatTokens, formatUsd } from "../lib/format";
import { useNow } from "../lib/useNow";
import { Button, StatusDot } from "../ui";
import { BackgroundTasksRow } from "./BackgroundTasksRow";
import { ChatContextBody, type ChatContextPanelState } from "./ChatContextCard";
import { ChatPlanSection } from "./ChatPlanSection";
import { ChatStepsSection } from "./ChatStepsSection";

type PopKind = "now" | "bg" | "plan" | "context";

const POP_LABEL: Record<PopKind, string> = {
  now: "Activity",
  bg: "In the background",
  plan: "Plan",
  context: "Context",
};

/** Formats elapsed seconds as `m:ss` (e.g. `0:42`, `2:05`). */
function formatClock(totalSeconds: number): string {
  const s = Math.max(0, Math.floor(totalSeconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** True when the live chat has at least one finished reply, scanning backwards without copying. */
function hasWorkedItem(items: LiveItem[]): boolean {
  for (let i = items.length - 1; i >= 0; i--) {
    if (items[i].kind === "worked") return true;
  }
  return false;
}

/**
 * 32px status bar at the bottom of `SidePanel`. Shows running/finished state, background task count,
 * plan progress, context usage and cost/tokens (which opens Overview). Used by App.
 */
export function PanelStatus({
  chat,
  context,
  tasks,
  onOpenOverview,
}: {
  chat: ChatSummary;
  context: ChatContextPanelState | null;
  tasks: PlanTask[] | null;
  onOpenOverview: () => void;
}) {
  const [pop, setPop] = useState<PopKind | null>(null);
  const barRef = useRef<HTMLDivElement>(null);
  const popRef = useRef<HTMLDivElement>(null);
  const btnRefs = useRef<Partial<Record<PopKind, HTMLButtonElement | null>>>({});

  // Switching chats closes any open popover.
  useEffect(() => {
    setPop(null);
  }, [chat.tool, chat.id]);

  // If context disappears while its popover is open, close it.
  useEffect(() => {
    if (pop === "context" && !context) setPop(null);
  }, [pop, context]);

  const close = useCallback(
    (refocus: boolean) => {
      if (!pop) return;
      const key = pop;
      setPop(null);
      if (refocus) btnRefs.current[key]?.focus();
    },
    [pop],
  );

  const toggle = useCallback((kind: PopKind) => {
    setPop((cur) => (cur === kind ? null : kind));
  }, []);

  const clearIf = useCallback((kind: PopKind) => {
    setPop((cur) => (cur === kind ? null : cur));
  }, []);

  useEffect(() => {
    if (!pop) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      // Let an open menu inside the Context popover handle Escape first.
      if (document.querySelector('[role="menu"]')) return;
      e.preventDefault();
      e.stopPropagation();
      close(true);
    };
    const onPointer = (e: MouseEvent) => {
      const target = e.target as Node;
      if (popRef.current?.contains(target) || barRef.current?.contains(target)) return;
      if (target instanceof Element && target.closest('[role="menu"]')) return;
      close(true);
    };
    window.addEventListener("keydown", onKey);
    document.addEventListener("mousedown", onPointer);
    return () => {
      window.removeEventListener("keydown", onKey);
      document.removeEventListener("mousedown", onPointer);
    };
  }, [pop, close]);

  const ref: ChatRef = { tool: chat.tool, id: chat.id };

  const spend = context?.spend ?? null;
  const totalCost = spend ? spend.main.costUsd + spend.subagents.costUsd : 0;
  const totalTokens = spend
    ? spend.main.inputTokens + spend.main.outputTokens + spend.subagents.inputTokens + spend.subagents.outputTokens
    : (context?.info.usedTokens ?? 0);
  const rightLabel =
    totalCost > 0 ? formatUsd(totalCost) : totalTokens > 0 ? `${formatTokens(totalTokens)} tok` : "Overview";

  return (
    <div
      ref={barRef}
      className="relative flex h-8 shrink-0 items-stretch border-t border-line-strong bg-surface-sunk text-xs"
    >
      <NowStatusButton
        chat={ref}
        open={pop === "now"}
        onToggle={() => toggle("now")}
        buttonRef={(el) => {
          btnRefs.current.now = el;
        }}
      />
      <BackgroundStatusButton
        chat={ref}
        open={pop === "bg"}
        onToggle={() => toggle("bg")}
        onEmpty={() => clearIf("bg")}
        buttonRef={(el) => {
          btnRefs.current.bg = el;
        }}
      />
      <PlanStatusButton
        chat={ref}
        saved={tasks}
        open={pop === "plan"}
        onToggle={() => toggle("plan")}
        onEmpty={() => clearIf("plan")}
        buttonRef={(el) => {
          btnRefs.current.plan = el;
        }}
      />
      {context && (
        <ContextStatusButton
          context={context}
          open={pop === "context"}
          onToggle={() => toggle("context")}
          buttonRef={(el) => {
            btnRefs.current.context = el;
          }}
        />
      )}
      <Button
        variant="ghost"
        size="sm"
        aria-label={rightLabel === "Overview" ? "Open Overview" : `Open Overview, ${rightLabel}`}
        title="Open Overview"
        onClick={() => {
          setPop(null);
          onOpenOverview();
        }}
        className="ml-auto h-full rounded-none px-2.5 font-mono text-text-secondary tabular-nums"
      >
        {rightLabel}
      </Button>
      {pop && (
        <div
          ref={popRef}
          role="dialog"
          aria-label={POP_LABEL[pop]}
          data-hub-overlay=""
          className="absolute inset-x-2 bottom-10 z-30 max-h-96 max-w-84 overflow-y-auto rounded-xl border border-line-strong bg-surface-overlay p-3.5 shadow-overlay"
        >
          {pop === "now" && <ChatStepsSection key={`${chat.tool}:${chat.id}`} chat={ref} />}
          {pop === "bg" && <BackgroundTasksRow chat={ref} />}
          {pop === "plan" && <ChatPlanSection chat={ref} saved={tasks} />}
          {pop === "context" && context && <ChatContextBody {...context} details />}
        </div>
      )}
    </div>
  );
}

/** Reads running/worked primitives from useLiveChat so streamed tokens don't re-render the button. */
function NowStatusButton({
  chat,
  open,
  onToggle,
  buttonRef,
}: {
  chat: ChatRef;
  open: boolean;
  onToggle: () => void;
  buttonRef: (el: HTMLButtonElement | null) => void;
}) {
  const live = useLiveChat(chat);
  const running = !!live.run;
  const startedAt = live.run?.startedAt ?? null;
  const hasWorked = !running && hasWorkedItem(live.items);
  return (
    <NowStatusButtonInner
      running={running}
      startedAt={startedAt}
      hasWorked={hasWorked}
      open={open}
      onToggle={onToggle}
      buttonRef={buttonRef}
    />
  );
}

const NowStatusButtonInner = memo(function NowStatusButtonInner({
  running,
  startedAt,
  hasWorked,
  open,
  onToggle,
  buttonRef,
}: {
  running: boolean;
  startedAt: number | null;
  hasWorked: boolean;
  open: boolean;
  onToggle: () => void;
  buttonRef: (el: HTMLButtonElement | null) => void;
}) {
  const now = useNow(1000, running);
  const elapsed = running && startedAt ? formatClock((now - startedAt) / 1000) : null;
  return (
    <Button
      ref={buttonRef}
      variant="ghost"
      size="sm"
      aria-expanded={open}
      aria-haspopup="dialog"
      onClick={onToggle}
      className={`h-full rounded-none px-2.5 ${open ? "bg-surface-raised text-text" : ""}`}
    >
      <StatusDot status={running ? "running" : hasWorked ? "done" : "idle"} />
      {running ? (
        <span>Working {elapsed && <span className="font-mono tabular-nums">{elapsed}</span>}</span>
      ) : (
        <span>{hasWorked ? "Finished" : "Idle"}</span>
      )}
    </Button>
  );
});

/** Reads only the background task count from useLiveChat so streamed tokens don't re-render it. */
function BackgroundStatusButton({
  chat,
  open,
  onToggle,
  onEmpty,
  buttonRef,
}: {
  chat: ChatRef;
  open: boolean;
  onToggle: () => void;
  onEmpty: () => void;
  buttonRef: (el: HTMLButtonElement | null) => void;
}) {
  const live = useLiveChat(chat);
  const count = live.backgroundTasks?.length ?? 0;
  useEffect(() => {
    if (count === 0 && open) onEmpty();
  }, [count, open, onEmpty]);
  if (count === 0) return null;
  return <BackgroundStatusButtonInner count={count} open={open} onToggle={onToggle} buttonRef={buttonRef} />;
}

const BackgroundStatusButtonInner = memo(function BackgroundStatusButtonInner({
  count,
  open,
  onToggle,
  buttonRef,
}: {
  count: number;
  open: boolean;
  onToggle: () => void;
  buttonRef: (el: HTMLButtonElement | null) => void;
}) {
  return (
    <Button
      ref={buttonRef}
      variant="ghost"
      size="sm"
      aria-expanded={open}
      aria-haspopup="dialog"
      onClick={onToggle}
      className={`h-full rounded-none px-2.5 ${open ? "bg-surface-raised text-text" : ""}`}
    >
      <StatusDot status="running" />
      <span>{count} in background</span>
    </Button>
  );
});

/** Reads only plan done/total counts from useLiveChat so streamed tokens don't re-render it. */
function PlanStatusButton({
  chat,
  saved,
  open,
  onToggle,
  onEmpty,
  buttonRef,
}: {
  chat: ChatRef;
  saved: PlanTask[] | null;
  open: boolean;
  onToggle: () => void;
  onEmpty: () => void;
  buttonRef: (el: HTMLButtonElement | null) => void;
}) {
  const live = useLiveChat(chat);
  const tasks = live.tasks ?? saved ?? [];
  const total = tasks.length;
  const done = tasks.filter((t) => t.status === "completed").length;
  useEffect(() => {
    if (total === 0 && open) onEmpty();
  }, [total, open, onEmpty]);
  if (total === 0) return null;
  return <PlanStatusButtonInner done={done} total={total} open={open} onToggle={onToggle} buttonRef={buttonRef} />;
}

const PlanStatusButtonInner = memo(function PlanStatusButtonInner({
  done,
  total,
  open,
  onToggle,
  buttonRef,
}: {
  done: number;
  total: number;
  open: boolean;
  onToggle: () => void;
  buttonRef: (el: HTMLButtonElement | null) => void;
}) {
  return (
    <Button
      ref={buttonRef}
      variant="ghost"
      size="sm"
      aria-expanded={open}
      aria-haspopup="dialog"
      onClick={onToggle}
      className={`h-full rounded-none px-2.5 ${open ? "bg-surface-raised text-text" : ""}`}
    >
      <span>
        Plan{" "}
        <span className="font-mono tabular-nums">
          {done}/{total}
        </span>
      </span>
    </Button>
  );
});

/** Context share button: warning from 75% and danger from 90%, always with the alert icon. */
function ContextStatusButton({
  context,
  open,
  onToggle,
  buttonRef,
}: {
  context: ChatContextPanelState;
  open: boolean;
  onToggle: () => void;
  buttonRef: (el: HTMLButtonElement | null) => void;
}) {
  const { info } = context;
  const known = info.windowTokens > 0;
  const pct = known ? Math.min(100, Math.round((info.usedTokens / info.windowTokens) * 100)) : null;
  const tone = pct !== null && pct >= 90 ? "text-danger" : pct !== null && pct >= 75 ? "text-warning" : "";
  return (
    <Button
      ref={buttonRef}
      variant="ghost"
      size="sm"
      icon={pct !== null && pct >= 75 ? "alert" : undefined}
      aria-expanded={open}
      aria-haspopup="dialog"
      onClick={onToggle}
      className={`h-full rounded-none px-2.5 ${open ? "bg-surface-raised" : ""} ${tone || (open ? "text-text" : "")}`}
    >
      <span>
        Context{" "}
        <span className="font-mono tabular-nums">{pct !== null ? `${pct}%` : formatTokens(info.usedTokens)}</span>
      </span>
    </Button>
  );
}
