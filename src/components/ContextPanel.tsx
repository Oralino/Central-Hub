import { useEffect, type ReactNode } from "react";
import type { Job } from "../jobs/api";
import { LedgerRow } from "../ui";
import { ChatTeamSection } from "./ChatTeamSection";
import { PanelResizer } from "./PanelResizer";
import { ACTIVITY_DEFAULT, ACTIVITY_MAX, ACTIVITY_MIN, type ActivityMode } from "./usePanel";

/**
 * The Activity panel (DESIGN.md "Layout", T-077). Docked, it is the right-hand column with a plain
 * title and a drag handle on its left edge. With the side panel open it steps aside and, when the
 * owner asks for it, floats as a small card over the top right of the chat (`float`, placed beside
 * the side panel). In a narrow window it slides over the chat (`overlay`). With no chat open it
 * holds Home's quota, live job and team (src/home/HomeSidePanel.tsx).
 */
export default function ContextPanel({
  title,
  mode,
  width,
  onWidth,
  floatRight = 0,
  onHide,
  children,
}: {
  title: string;
  mode: ActivityMode;
  width: number;
  onWidth: (w: number) => void;
  /** For `float`: how far from the window's right edge the card sits (the side panel's width). */
  floatRight?: number;
  onHide: () => void;
  children: ReactNode;
}) {
  useEffect(() => {
    if (mode === "docked") return;
    const close = (e: KeyboardEvent) => {
      if (e.key === "Escape") onHide();
    };
    window.addEventListener("keydown", close);
    return () => window.removeEventListener("keydown", close);
  }, [mode, onHide]);

  const body = <div className="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto px-4 py-5">{children}</div>;

  if (mode === "float") {
    return (
      <div className="fixed inset-0 z-30" data-area="panel-float">
        <button
          type="button"
          aria-label="Close Activity"
          tabIndex={-1}
          onClick={onHide}
          className="absolute inset-0 cursor-default"
        />
        <aside
          aria-label="Activity"
          style={{ right: floatRight + 12 }}
          className="absolute top-[60px] flex max-h-[calc(100%-76px)] w-[330px] max-w-[calc(100%-24px)] flex-col rounded-xl border border-line-strong bg-surface-sunk shadow-overlay"
        >
          {body}
        </aside>
      </div>
    );
  }

  const panel = (
    <aside
      data-area="panel"
      aria-label="Activity"
      className={`relative flex min-h-0 flex-col border-l border-line-strong bg-bg ${mode === "overlay" ? "h-full w-full shadow-overlay" : ""}`}
    >
      {mode === "docked" && (
        <PanelResizer
          label="Resize Activity"
          width={width}
          min={ACTIVITY_MIN}
          max={ACTIVITY_MAX}
          initial={ACTIVITY_DEFAULT}
          onWidth={onWidth}
        />
      )}
      <div
        className={`flex h-14 shrink-0 items-center border-b border-line pl-6 ${mode === "docked" ? "pr-24" : "pr-4"}`}
      >
        <h2 className="text-[13px] font-medium text-text">{title}</h2>
      </div>
      {body}
    </aside>
  );
  if (mode === "docked") return panel;
  return (
    <div className="fixed inset-0 z-40 flex justify-end">
      <button
        type="button"
        aria-label="Close Activity"
        tabIndex={-1}
        onClick={onHide}
        className="absolute inset-0 bg-bg/60"
      />
      <div className="relative flex h-full max-w-full" style={{ width }}>
        {panel}
      </div>
    </div>
  );
}

/** An open chat's context: project folder and the team of the chat's job, as lines of the panel's
 * list (T-080, T-084). `job` is the newest job started from this chat. */
export function ChatContext({
  job,
  onOpenJob,
  onOpenAgent,
}: {
  job: Job | undefined;
  onOpenJob: (jobId: string) => void;
  onOpenAgent: (job: Job, agent: Job["agents"][number]) => void;
}) {
  return (
    <div className="flex flex-col">
      <LedgerRow icon="folder" label="Project" value="None" />
      <ChatTeamSection job={job} onOpenJob={onOpenJob} onOpenAgent={onOpenAgent} />
    </div>
  );
}
