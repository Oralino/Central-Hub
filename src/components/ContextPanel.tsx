import type { ReactNode } from "react";
import type { Job } from "../jobs/api";
import { Disclosure } from "../ui";
import { ChatTeamSection } from "./ChatTeamSection";

// Right-hand context panel (DESIGN.md "Layout"), hidden below 1200px window width. With no
// chat open it holds Home's quota, live job and team (src/home/HomeSidePanel.tsx).
export default function ContextPanel({ children }: { children: ReactNode }) {
  return (
    <aside
      data-area="panel"
      className="hidden min-h-0 flex-col gap-6 overflow-y-auto border-l border-line bg-bg px-4 py-5 min-[1200px]:flex"
      aria-label="Context"
    >
      {children}
    </aside>
  );
}

/** An open chat's context: project folder and job team, as Disclosure rows (T-053). `job` is the
 * newest job started from this chat (T-084). */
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
    <>
      <Disclosure id="panel.project" title="Project" icon="folder" summary="None">
        <p className="text-[12px] text-text-tertiary">This chat isn't in a project.</p>
      </Disclosure>
      <ChatTeamSection job={job} onOpenJob={onOpenJob} onOpenAgent={onOpenAgent} />
    </>
  );
}
