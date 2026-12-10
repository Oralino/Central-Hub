// Preview of every write to another tool's config (T-005). Opened by ExtensionsView after
// planChange; nothing is written until "Back up and save". Cancel and Esc discard the plan.
import { useState } from "react";
import { IconArchive } from "@tabler/icons-react";
import type { Applied, Plan } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import Modal from "./Modal";
import { BTN_PRIMARY, BTN_SECONDARY } from "./ui";

export default function PreviewDialog({
  plan,
  onCancel,
  onApplied,
}: {
  plan: Plan;
  onCancel: () => void;
  onApplied: (a: Applied) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  function cancel() {
    if (busy) return;
    api.discardPlan(plan.planId).catch(() => {});
    onCancel();
  }

  async function save() {
    setBusy(true);
    setError(null);
    try {
      onApplied(await api.applyChange(plan.planId));
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  return (
    <Modal label={plan.title} onClose={cancel}>
      <div className="min-h-0 flex-1 overflow-y-auto p-4">
        <h2 className="text-[15px] font-medium">{plan.title}</h2>
        <p className="mt-0.5 text-fg-2">{plan.subtitle}</p>

        {plan.files.length > 0 && (
          <div className="mt-3">
            <div className="text-[11px] text-fg-muted">{plan.fileLabel}</div>
            {plan.files.map((f) => (
              <div key={f} className="font-mono text-[11px] break-all">
                {f}
              </div>
            ))}
          </div>
        )}

        {plan.diff.length > 0 && (
          <>
            <div className="mt-3 overflow-x-auto rounded-lg border border-line bg-sunk p-2 font-mono text-[11px]">
              {plan.diff.map((l, i) => (
                <div
                  key={i}
                  className={`whitespace-pre ${
                    l.kind === "add" ? "bg-success/10 text-success" : l.kind === "del" ? "bg-danger/10 text-danger" : "text-fg-2"
                  }`}
                >
                  {l.kind === "add" ? "+ " : l.kind === "del" ? "- " : "  "}
                  {l.text}
                </div>
              ))}
            </div>
            <p className="mt-1 text-[11px] text-fg-muted">Env and header values are hidden: ••••• means unchanged.</p>
          </>
        )}

        {plan.command && (
          <div className="mt-3">
            <div className="text-[11px] text-fg-muted">Command the hub will run</div>
            <div className="font-mono text-[11px] break-all">{plan.command}</div>
          </div>
        )}

        {plan.notes.map((n, i) => (
          <p key={i} className="mt-2 text-[12px] text-fg-muted">
            {n}
          </p>
        ))}

        {plan.backups.length > 0 && (
          <div className="mt-3 flex gap-2 rounded-lg border border-line bg-sunk p-2">
            <IconArchive size={16} aria-hidden="true" className="mt-0.5 shrink-0 text-fg-2" />
            <div className="min-w-0">
              <div className="text-fg-2">Backup first</div>
              {plan.backups.map((b) => (
                <div key={b} className="font-mono text-[11px] break-all text-fg-2">
                  {b}
                </div>
              ))}
            </div>
          </div>
        )}

        {error && (
          <p role="alert" className="mt-3 text-danger">
            {error}
          </p>
        )}
      </div>
      <div className="flex justify-end gap-2 border-t border-line px-4 py-3">
        <button className={BTN_SECONDARY} onClick={cancel} disabled={busy}>
          Cancel
        </button>
        <button className={BTN_PRIMARY} onClick={save} disabled={busy}>
          {busy ? "Saving" : "Back up and save"}
        </button>
      </div>
    </Modal>
  );
}
