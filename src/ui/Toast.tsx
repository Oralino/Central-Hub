// Toast (COMPONENTS.md "Toast"): a short notice in the bottom-right corner after something
// finishes or fails in the background. One sentence that names the thing and at most one
// action. Success and info toasts leave after 5 seconds (10 with an action, so Undo can be
// reached); danger toasts stay until dismissed.
// Never use a toast for something the owner must decide: use a Dialog instead.
//
// Wrap the app in <ToastProvider> once, then call `const toast = useToast(); toast.show({...})`.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Button } from "./Button";
import { Icon, type IconName } from "./icons";

export type ToastOptions = {
  tone: "success" | "danger" | "info";
  message: ReactNode;
  action?: { label: string; onClick: () => void };
  /** Keep the toast until dismissed. Danger toasts always stay. */
  persistent?: boolean;
};

type ToastEntry = ToastOptions & { id: number };

const AUTO_DISMISS_MS = 5000;
const AUTO_DISMISS_WITH_ACTION_MS = 10000;
const MAX_VISIBLE = 4;

const TONE: Record<ToastOptions["tone"], { icon: IconName; className: string }> = {
  success: { icon: "check", className: "text-success" },
  danger: { icon: "alert", className: "text-danger" },
  info: { icon: "info", className: "text-text-tertiary" },
};

const ToastContext = createContext<{
  /** Shows a toast; returns its id for `dismiss`. */
  show: (options: ToastOptions) => number;
  /** Closes a toast early (e.g. an error that a later retry resolved). */
  dismiss: (id: number) => void;
} | null>(null);

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<ToastEntry[]>([]);
  const nextId = useRef(0);

  const dismiss = useCallback((id: number) => setToasts((list) => list.filter((t) => t.id !== id)), []);
  const show = useCallback((options: ToastOptions) => {
    nextId.current += 1;
    const entry = { ...options, id: nextId.current };
    setToasts((list) => [...list, entry].slice(-MAX_VISIBLE));
    return entry.id;
  }, []);
  const api = useMemo(() => ({ show, dismiss }), [show, dismiss]);

  return (
    <ToastContext.Provider value={api}>
      {children}
      {createPortal(
        <div
          aria-live="polite"
          data-hub-toasts=""
          className="pointer-events-none fixed right-4 bottom-4 z-50 flex w-[360px] max-w-[calc(100vw-32px)] flex-col gap-2"
        >
          {toasts.map((t) => (
            <ToastItem key={t.id} toast={t} onDismiss={dismiss} />
          ))}
        </div>,
        document.body,
      )}
    </ToastContext.Provider>
  );
}

function ToastItem({ toast, onDismiss }: { toast: ToastEntry; onDismiss: (id: number) => void }) {
  const { id } = toast;
  const stays = toast.persistent || toast.tone === "danger";
  const lifetime = toast.action ? AUTO_DISMISS_WITH_ACTION_MS : AUTO_DISMISS_MS;
  useEffect(() => {
    if (stays) return;
    const timer = window.setTimeout(() => onDismiss(id), lifetime);
    return () => window.clearTimeout(timer);
  }, [stays, lifetime, id, onDismiss]);

  const tone = TONE[toast.tone];
  return (
    <div
      role={toast.tone === "danger" ? "alert" : "status"}
      className="pointer-events-auto flex items-center gap-2.5 rounded-lg border border-line-strong bg-surface-overlay py-2 pr-2 pl-3 text-[13px] text-text shadow-overlay"
    >
      <Icon name={tone.icon} size={14} className={`shrink-0 ${tone.className}`} />
      <div className="min-w-0 flex-1">{toast.message}</div>
      {toast.action && (
        <Button
          variant="ghost"
          size="sm"
          onClick={() => {
            toast.action?.onClick();
            onDismiss(id);
          }}
        >
          {toast.action.label}
        </Button>
      )}
      <Button variant="ghost" size="sm" iconOnly icon="x" aria-label="Dismiss" onClick={() => onDismiss(id)} />
    </div>
  );
}

/** Shows toasts; needs a ToastProvider above it. */
export function useToast() {
  const context = useContext(ToastContext);
  if (!context) throw new Error("useToast must be used inside <ToastProvider>");
  return context;
}
