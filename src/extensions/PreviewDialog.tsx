// Preview of every write to another tool's config (T-005). Opened by ExtensionsView after
// planChange; nothing is written until "Back up and save". Cancel and Esc discard the plan.
import { useState } from "react";
import type { Applied, Plan } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import Modal from "./Modal";
import { Icon, buttonClass } from "../ui";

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
        <p className="mt-0.5 text-text-secondary">{plan.subtitle}</p>

        {plan.files.length > 0 && (
          <div className="mt-3">
            <div className="text-[11px] text-text-muted">{plan.fileLabel}</div>
            {plan.files.map((f) => (
              <div key={f} className="font-mono text-[11px] break-all">
                {f}
              </div>
            ))}
          </div>
        )}

        {plan.diff.length > 0 && (
          <>
            <div className="mt-3 overflow-x-auto rounded-lg border border-line bg-surface-card p-2 font-mono text-[11px]">
              {plan.diff.map((l, i) => (
                <div
                  key={i}
                  className={`whitespace-pre ${
                    l.kind === "add" ? "bg-success/10 text-success" : l.kind === "del" ? "bg-danger/10 text-danger" : "text-text-secondary"
                  }`}
                >
                  {l.kind === "add" ? "+ " : l.kind === "del" ? "- " : "  "}
                  {l.text}
                </div>
              ))}
            </div>
            <p className="mt-1 text-[11px] text-text-muted">Env and header values are hidden: ••••• means unchanged.</p>
          </>
        )}

        {plan.command && (
          <div className="mt-3">
            <div className="text-[11px] text-text-muted">Command the hub will run</div>
            <div className="font-mono text-[11px] break-all">{plan.command}</div>
          </div>
        )}

        {plan.notes.map((n, i) => (
          <p key={i} className="mt-2 text-[12px] text-text-muted">
            {n}
          </p>
        ))}

        {plan.backups.length > 0 && (
          <div className="mt-3 flex gap-2 rounded-lg border border-line bg-surface-card p-2">
            <Icon name="archive" size={16} className="mt-0.5 shrink-0 text-text-secondary" />
            <div className="min-w-0">
              <div className="text-text-secondary">Backup first</div>
              {plan.backups.map((b) => (
                <div key={b} className="font-mono text-[11px] break-all text-text-secondary">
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
        <button className={buttonClass({ size: "sm" })} onClick={cancel} disabled={busy}>
          Cancel
        </button>
        <button className={buttonClass({ variant: "primary", size: "sm" })} onClick={save} disabled={busy}>
          {busy ? "Saving" : "Back up and save"}
        </button>
      </div>
    </Modal>
  );
}
