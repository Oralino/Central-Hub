// Dialog (COMPONENTS.md "Dialog"): a modal for a short form or for confirming a step that
// cannot be undone. Header with the title, a scrolling body, and a footer on the sunken
// surface with the buttons on the right. Esc, the close button and a backdrop click close it
// (the backdrop only when `backdropClose` is left on).
import { useId, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Button } from "./Button";
import { useFocusTrap } from "./useFocusTrap";

const WIDTH = { sm: "w-[440px]", md: "w-[520px]", lg: "w-[640px]" } as const;

export function Dialog({
  open,
  onClose,
  title,
  description,
  size = "md",
  footer,
  onSubmit,
  closeDisabled = false,
  backdropClose = true,
  bodyDescribes = false,
  children,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  description?: ReactNode;
  size?: keyof typeof WIDTH;
  /** Buttons for the footer, safe action first. */
  footer?: ReactNode;
  /** Makes the dialog a form: Enter in a field, or a footer button with type="submit", calls it. */
  onSubmit?: () => void;
  /** While a save runs, Esc, the close button and the backdrop do nothing. */
  closeDisabled?: boolean;
  /** False when a stray click must not answer the dialog (approvals, T-065); Esc and the close button still do. */
  backdropClose?: boolean;
  /** The body is what the owner has to know before answering, so a screen reader says it with the title. */
  bodyDescribes?: boolean;
  children?: ReactNode;
}) {
  const panelRef = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const descriptionId = useId();
  const bodyId = useId();
  const close = () => {
    if (!closeDisabled) onClose();
  };
  useFocusTrap(open, panelRef, close);
  if (!open) return null;

  const content = (
    <>
      <div id={bodyId} className="min-h-0 flex-1 overflow-y-auto p-4 text-[13px] text-text-secondary">
        {children}
      </div>
      {footer && (
        <footer className="flex shrink-0 flex-wrap items-center justify-end gap-2 border-t border-line bg-surface-sunk px-4 py-3">
          {footer}
        </footer>
      )}
    </>
  );
  const bodyClass = "flex min-h-0 flex-1 flex-col";
  return createPortal(
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-bg/70 p-4"
      onMouseDown={(e) => {
        if (e.target !== e.currentTarget) return;
        if (backdropClose) close();
        // A click that must do nothing also mustn't take focus out of the dialog: Esc and Tab
        // are handled inside it.
        else e.preventDefault();
      }}
    >
      <div
        ref={panelRef}
        tabIndex={-1}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={
          [description && descriptionId, bodyDescribes && children && bodyId].filter(Boolean).join(" ") || undefined
        }
        className={`flex max-h-[85vh] max-w-full flex-col overflow-hidden rounded-xl border border-line-strong bg-surface-overlay shadow-overlay outline-none ${WIDTH[size]}`}
      >
        <header className="flex shrink-0 items-start justify-between gap-3 border-b border-line px-4 py-3">
          <div className="min-w-0">
            <h2 id={titleId} className="text-[14px] font-medium text-text">
              {title}
            </h2>
            {description && (
              <p id={descriptionId} className="mt-0.5 text-[12px] text-text-tertiary">
                {description}
              </p>
            )}
          </div>
          {/* As tall as the title's line, so the button stays level with it at the phone's larger size too. */}
          <span className="flex h-5 shrink-0 items-center">
            <Button
              variant="ghost"
              size="sm"
              iconOnly
              icon="x"
              aria-label="Close"
              disabled={closeDisabled}
              onClick={close}
            />
          </span>
        </header>
        {onSubmit ? (
          <form
            className={bodyClass}
            noValidate
            onSubmit={(e) => {
              e.preventDefault();
              onSubmit();
            }}
          >
            {content}
          </form>
        ) : (
          <div className={bodyClass}>{content}</div>
        )}
      </div>
    </div>,
    document.body,
  );
}

/**
 * Asks the owner to confirm one step. The title is the question and names the thing; the
 * buttons repeat the verb ("Remove server" / "Keep server"), the safe one first and focused
 * when the step is destructive.
 */
export function ConfirmDialog({
  open,
  title,
  tone = "default",
  confirmLabel,
  cancelLabel,
  onConfirm,
  onCancel,
  busy = false,
  children,
}: {
  open: boolean;
  title: string;
  tone?: "default" | "danger";
  confirmLabel: string;
  cancelLabel: string;
  onConfirm: () => void;
  onCancel: () => void;
  busy?: boolean;
  children?: ReactNode;
}) {
  const danger = tone === "danger";
  return (
    <Dialog
      open={open}
      onClose={onCancel}
      title={title}
      bodyDescribes
      size="sm"
      closeDisabled={busy}
      footer={
        <>
          <Button size="sm" onClick={onCancel} disabled={busy} data-autofocus={danger || undefined}>
            {cancelLabel}
          </Button>
          <Button
            size="sm"
            variant={danger ? "danger" : "primary"}
            busy={busy}
            onClick={onConfirm}
            data-autofocus={danger ? undefined : true}
          >
            {confirmLabel}
          </Button>
        </>
      }
    >
      {children}
    </Dialog>
  );
}
