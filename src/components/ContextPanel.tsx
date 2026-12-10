// Right-hand context panel from DESIGN.md: project folder, instruction files, job team.
// Hidden below 1200px window width. Static shell for T-001.
export default function ContextPanel() {
  return (
    <aside className="hidden min-h-0 flex-col gap-3.5 border-l border-line bg-side p-3 min-[1200px]:flex" aria-label="Context">
      <section>
        <h2 className="mb-1.5 text-[11px] font-normal text-fg-muted">Project</h2>
        <p className="text-fg-2">This chat isn't in a project.</p>
      </section>
      <section>
        <h2 className="mb-1.5 text-[11px] font-normal text-fg-muted">Team</h2>
        <p className="text-fg-2">No job running.</p>
      </section>
    </aside>
  );
}
