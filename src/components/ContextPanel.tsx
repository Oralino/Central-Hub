import type { ReactNode } from "react";
import { EmptyState, SectionHeader } from "../ui";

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

/** An open chat's context: project folder, instruction files and job team. A static shell until
 * the context work lands (see ARCHITECTURE). */
export function ChatContext() {
  return (
    <>
      <section className="flex flex-col gap-2.5">
        <SectionHeader title="Project" />
        <p className="text-text-tertiary">This chat isn't in a project.</p>
      </section>
      <section className="flex flex-col gap-2.5">
        <SectionHeader title="Team on this job" />
        <EmptyState icon="roster" title="No job running">
          Ask the assistant to build something and its team shows up here.
        </EmptyState>
      </section>
    </>
  );
}
