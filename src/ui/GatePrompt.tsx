// GatePrompt and GateStepper (COMPONENTS.md "GatePrompt"): what the review and QA gate wants of the owner, as
// the answer at the top of a job (T-161): one sentence, the steps of the job and the actions. Amber or red
// only while the job waits for the owner; blue while a reviewer or QA really runs. Used by GateBanner.
import type { ReactNode } from "react";
import { Answer, type AnswerTone } from "./Answer";
import { Icon, type IconName } from "./icons";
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
    <ol
      aria-label="Job steps"
      className={`flex flex-wrap items-center gap-x-3 gap-y-1 text-[12px] max-sm:flex-col max-sm:items-start ${className}`}
    >
      {steps.map((step, i) => (
        <li
          key={step.label}
          aria-current={step.state === "current" || step.state === "running" ? "step" : undefined}
          className="flex items-center gap-3"
        >
          {i > 0 && <span aria-hidden="true" className="h-px w-6 bg-line-strong max-sm:hidden" />}
          <span className="flex items-center gap-1.5">
            {/* In a column the dots and icons share one width, so the names line up. */}
            <span className="flex shrink-0 justify-center max-sm:w-3.25">
              <StepMark state={step.state} />
            </span>
            <span className="font-medium text-text">{step.label}</span>
            {step.note && <span className={NOTE_INK[step.state]}>{step.note}</span>}
          </span>
        </li>
      ))}
    </ol>
  );
}

export function GatePrompt({
  tone,
  label,
  icon,
  title,
  steps,
  detail,
  actions,
  hint,
  children,
}: {
  tone: AnswerTone;
  /** Names the region for screen readers. */
  label: string;
  icon: IconName;
  title: string;
  steps?: GateStepItem[];
  /** Extra content under the steps: a meter, the rounds, a failing check. */
  detail?: ReactNode;
  /** The action row: one primary Button, then the others. */
  actions?: ReactNode;
  hint?: ReactNode;
  /** The sentence under the title. */
  children?: ReactNode;
}) {
  return (
    <section aria-label={label} className="flex flex-col gap-3">
      <Answer icon={icon} tone={tone} title={title}>
        {children}
      </Answer>
      <div className="flex flex-col gap-3 pl-8">
        {steps && <GateStepper steps={steps} />}
        {detail}
        {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
        {hint && <p className="text-[12px] text-text-muted">{hint}</p>}
      </div>
    </section>
  );
}
