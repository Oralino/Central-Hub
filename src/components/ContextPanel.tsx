import { EmptyState, SectionHeader } from "../ui";

// Right-hand context panel (DESIGN.md "Layout"): project folder, instruction files, job team.
// Hidden below 1200px window width. Static shell until the context work lands (see ARCHITECTURE).
export default function ContextPanel() {
  return (
    <aside className="hidden min-h-0 flex-col gap-6 border-l border-line bg-bg px-4 py-5 min-[1200px]:flex" aria-label="Context">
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
    </aside>
  );
}
