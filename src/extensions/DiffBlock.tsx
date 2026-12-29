// Masked config diff block shared by PreviewDialog and ReviewDialog (T-211).
// Renders add, delete and context lines in mono with the secret-masking note underneath.
import type { DiffLine } from "./api";

export function DiffBlock({ diff, showMaskNote = true }: { diff: DiffLine[]; showMaskNote?: boolean }) {
  if (diff.length === 0) return null;
  return (
    <>
      <div className="mt-3 overflow-x-auto rounded-lg border border-line bg-surface-card p-2 font-mono text-[11px]">
        {diff.map((l, i) => (
          <div
            key={i}
            className={`w-max min-w-full whitespace-pre ${
              l.kind === "add"
                ? "bg-success-tint text-success"
                : l.kind === "del"
                  ? "bg-danger-tint text-danger"
                  : "text-text-secondary"
            }`}
          >
            {l.kind === "add" ? "+ " : l.kind === "del" ? "- " : "  "}
            {l.text}
          </div>
        ))}
      </div>
      {showMaskNote && (
        <p className="mt-1 text-[11px] text-text-muted">Env and header values are hidden: ••••• means unchanged.</p>
      )}
    </>
  );
}
