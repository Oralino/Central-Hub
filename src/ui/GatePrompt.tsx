// GatePrompt and GateStepper (COMPONENTS.md "GatePrompt"): the banner on a job that says what the
// review and QA gate wants of the owner, with the steps of the job and the actions. It has the Callout
// look: amber while the job waits for the owner, neutral while a reviewer or QA really runs. Blue is
// never used for the box; only the running dot of a step is blue.
import type { ReactNode } from "react";
import { Icon } from "./icons";
import { StatusDot } from "./StatusDot";

export type GateStepState = "done" | "current" | "running" | "problem" | "failed" | "skipped" | "later";

export interface GateStepItem {
  label: string;
  state: GateStepState;
  /** The word that goes with the icon: "waiting for you", "approved, round 1". */
  note?: string;
}

const NOTE_INK: Record<GateStepState, string> = {
  done: "text-text-secondary",
  current: "text-warning",
  running: "text-text-secondary",
  problem: "text-warning",
  failed: "text-danger",
  skipped: "text-text-muted",
  later: "text-text-muted",
};

function StepMark({ state }: { state: GateStepState }) {
  switch (state) {
    case "done":
      return <Icon name="check" size={13} className="shrink-0 text-success" />;
    case "current":
      return <Icon name="pause" size={13} className="shrink-0 text-warning" />;
    case "running":
      return <StatusDot status="running" />;
    case "problem":
      return <Icon name="alert" size={13} className="shrink-0 text-warning" />;
    case "failed":
      return <Icon name="alert" size={13} className="shrink-0 text-danger" />;
    case "skipped":
      return <Icon name="x" size={13} className="shrink-0 text-text-muted" />;
    case "later":
      return <StatusDot status="idle" />;
  }
}

/** The steps of a job in a row, each with an icon and a word, so no state is colour alone. */
export function GateStepper({ steps, className = "" }: { steps: GateStepItem[]; className?: string }) {
  return (
    <ol aria-label="Job steps" className={`flex flex-wrap items-center gap-x-3 gap-y-1 text-[12px] ${className}`}>
      {steps.map((step, i) => (
        <li
          key={step.label}
          aria-current={step.state === "current" || step.state === "running" ? "step" : undefined}
          className="flex items-center gap-3"
        >
          {i > 0 && <span aria-hidden="true" className="h-px w-6 bg-line-strong" />}
          <span className="flex items-center gap-1.5">
            <StepMark state={step.state} />
            <span className="font-medium text-text">{step.label}</span>
            {step.note && <span className={NOTE_INK[step.state]}>{step.note}</span>}
          </span>
        </li>
      ))}
    </ol>
  );
}

const BOX = {
  waiting: "border-warning/40 bg-warning-tint",
  running: "border-line bg-surface-card",
} as const;

export function GatePrompt({
  tone,
  label,
  icon,
  title,
  tag,
  aside,
  steps,
  detail,
  actions,
  hint,
  className = "",
  children,
}: {
  /** "waiting": the owner must act (amber). "running": something is working (neutral box). */
  tone: keyof typeof BOX;
  /** Names the region for screen readers. */
  label: string;
  icon?: ReactNode;
  title: ReactNode;
  /** A Badge next to the title: "Ready for review". */
  tag?: ReactNode;
  /** The right end of the header: how long it has waited. */
  aside?: ReactNode;
  steps?: GateStepItem[];
  /** Extra content under the steps: a meter, the rounds, a failing check. */
  detail?: ReactNode;
  /** The action row: one primary Button, then the others. */
  actions?: ReactNode;
  hint?: ReactNode;
  className?: string;
  /** The sentence under the title. */
  children?: ReactNode;
}) {
  return (
    <section
      aria-label={label}
      aria-live="polite"
      className={`flex shrink-0 flex-col gap-3 rounded-lg border p-4 ${BOX[tone]} ${className}`}
    >
      <header className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          {icon}
          <h3 className="text-[14px] font-medium text-text">{title}</h3>
          {tag}
        </div>
        {aside && <div className="shrink-0">{aside}</div>}
      </header>
      {children && <div className="text-[13px] text-text-secondary">{children}</div>}
      {steps && <GateStepper steps={steps} />}
      {detail}
      {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
      {hint && <p className="text-[12px] text-text-muted">{hint}</p>}
    </section>
  );
}
