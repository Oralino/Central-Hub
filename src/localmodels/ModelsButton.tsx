// The local-model button in the side panel's rail and its pop-up (T-232). Shows the most
// important load state of Ollama and Strata models, and lets the owner inspect and unload them.
// Rendered by PanelRail between Browser and Phone.
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { useNow } from "../lib/useNow";
import { errorText } from "../settings/api";
import {
  Button,
  Icon,
  ProviderMark,
  RAIL_WIDTH,
  RailButton,
  StatusDot,
  toProvider,
  useToast,
  type Status,
} from "../ui";
import type { RailTone } from "../ui/Rail";
import { useFocusTrap } from "../ui/useFocusTrap";
import type { LocalModelState, LocalModelStatus } from "./api";
import { api } from "./client";
import { factsLine, leadModel, stateWord, useLine as formatUseLine } from "./format";
import { dismissFailures, refreshLocalModels, useLocalModels } from "./store";

const WIDTH = 330;
const GAP = 12;

/** Maps a lead model's state to the rail button's colour tone, or undefined for neutral states. */
function buttonTone(state: LocalModelState | null): RailTone | undefined {
  switch (state) {
    case "loading":
    case "inUse":
      return "accent";
    case "loaded":
      return "success";
    case "waiting":
      return "warning";
    case "failed":
      return "danger";
    default:
      return undefined;
  }
}

/** Maps a lead model's state to the top-right status mark on the rail button. */
function buttonMark(state: LocalModelState | null): ReactNode {
  switch (state) {
    case "loading":
    case "inUse":
      return <StatusDot status="running" />;
    case "loaded":
      return <StatusDot status="done" />;
    case "waiting":
      return <StatusDot status="blocked" />;
    case "failed":
      return <Icon name="alert" size={12} className="text-danger" />;
    case "unloading":
      return <StatusDot status="queued" />;
    default:
      return null;
  }
}

/** Maps a model's state to the StatusDot variant and text colour shown on the right of its row. */
function rowStateLook(state: LocalModelState): { dot: Status; tone: string } {
  switch (state) {
    case "loading":
    case "inUse":
      return { dot: "running", tone: "text-accent" };
    case "loaded":
      return { dot: "done", tone: "text-success" };
    case "waiting":
      return { dot: "blocked", tone: "text-warning" };
    case "failed":
      return { dot: "failed", tone: "text-danger" };
    case "unloading":
      return { dot: "queued", tone: "text-text-muted" };
  }
}

/** Rail button showing local model load state, with a pop-up listing models in memory. */
export function ModelsButton({ currentChat }: { currentChat: string | null }) {
  const data = useLocalModels();
  const [open, setOpen] = useState(false);
  const buttonRef = useRef<HTMLDivElement>(null);
  const lead = leadModel(data?.models ?? []);
  // Slower while closed: then only the tooltip has a time in it.
  const now = useNow(open ? 1000 : 5000, lead !== null);
  const close = useCallback(() => {
    setOpen(false);
    dismissFailures();
  }, []);

  if (!data || !data.available) return null;

  const word = stateWord(lead);
  const leadUse = lead ? formatUseLine(lead, now, currentChat) : "";
  const detail = lead ? (leadUse ? `${lead.model}, ${leadUse}` : lead.model) : undefined;
  const announcement = lead ? `Local models: ${word}, ${lead.model}` : `Local models: ${word}`;

  return (
    <>
      <div aria-hidden="true" className="my-1 w-9 shrink-0 border-t border-line-strong" />
      <div ref={buttonRef} className="shrink-0">
        <RailButton
          icon="cpu"
          label={word}
          name={`Local models: ${word}`}
          detail={detail}
          pressed={open}
          aria-haspopup="dialog"
          tone={buttonTone(lead?.state ?? null)}
          mark={buttonMark(lead?.state ?? null)}
          onClick={() => (open ? close() : setOpen(true))}
        />
        <span aria-live="polite" className="sr-only">
          {announcement}
        </span>
        {open && (
          <ModelsPopup button={buttonRef} models={data.models} now={now} currentChat={currentChat} onClose={close} />
        )}
      </div>
    </>
  );
}

/** Portal pop-up beside the rail listing loaded local models, usage details and Unload actions. */
function ModelsPopup({
  button,
  models,
  now,
  currentChat,
  onClose,
}: {
  /** A click on it closes the pop-up by itself. */
  button: RefObject<HTMLElement | null>;
  models: LocalModelStatus[];
  now: number;
  currentChat: string | null;
  onClose: () => void;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const mounted = useRef(true);
  const [top, setTop] = useState(GAP);
  const [unloading, setUnloading] = useState<ReadonlySet<string>>(() => new Set());
  const toast = useToast();
  useFocusTrap(true, panel, onClose);

  useEffect(() => {
    mounted.current = true;
    void refreshLocalModels();
    return () => {
      mounted.current = false;
    };
  }, []);

  // Keep the pop-up level with the rail button while clamped inside the window vertically.
  useLayoutEffect(() => {
    const place = () => {
      const anchor = button.current;
      const box = panel.current;
      if (!anchor || !box) return;
      const rect = anchor.getBoundingClientRect();
      const shown = box.offsetHeight;
      const desired = rect.top - 16;
      const maxTop = Math.max(GAP, window.innerHeight - GAP - shown);
      setTop(Math.min(Math.max(GAP, desired), maxTop));
    };
    place();
    const observer = typeof ResizeObserver !== "undefined" ? new ResizeObserver(place) : null;
    if (observer && panel.current) observer.observe(panel.current);
    window.addEventListener("resize", place);
    const nav = button.current?.closest("nav");
    nav?.addEventListener("scroll", place, { passive: true });
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", place);
      nav?.removeEventListener("scroll", place);
    };
  }, [button, models]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      const at = e.target as Node;
      if (!panel.current?.contains(at) && !button.current?.contains(at)) onClose();
    };
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [button, onClose]);

  // If a focused Unload button disappears when its model unloads, move focus back to the panel.
  useEffect(() => {
    const root = panel.current;
    if (root && !root.contains(document.activeElement)) root.focus();
  }, [models]);

  const handleUnload = async (model: LocalModelStatus) => {
    const key = `${model.source}:${model.model}`;
    setUnloading((prev) => new Set(prev).add(key));
    try {
      await api.unloadLocalModel(model.source, model.model);
      await refreshLocalModels();
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      if (mounted.current) {
        setUnloading((prev) => {
          const next = new Set(prev);
          next.delete(key);
          return next;
        });
      }
    }
  };

  return createPortal(
    <div
      ref={panel}
      role="dialog"
      aria-label="Models on this computer"
      tabIndex={-1}
      style={{ width: WIDTH, right: RAIL_WIDTH + GAP, top, maxHeight: `calc(100vh - ${2 * GAP}px)` }}
      className="fixed z-50 flex flex-col gap-3 overflow-y-auto rounded-xl border border-line-strong bg-surface-overlay p-4 shadow-overlay outline-none"
    >
      <h2 className="text-title text-text">Models on this computer</h2>
      {models.length === 0 ? (
        <p className="text-xs text-text-muted">
          No model is loaded. One loads by itself when a chat or a subagent needs it.
        </p>
      ) : (
        <div className="divide-y divide-line">
          {models.map((m) => {
            const key = `${m.source}:${m.model}`;
            const provider = toProvider(m.source);
            const look = rowStateLook(m.state);
            const facts = factsLine(m);
            const use = formatUseLine(m, now, currentChat);
            return (
              <div key={key} className="flex items-start gap-2.5 py-3 first:pt-0 last:pb-0">
                {provider && <ProviderMark provider={provider} size="sm" />}
                <div className="min-w-0 flex-1">
                  <div className="flex items-center justify-between gap-2">
                    <span className="min-w-0 truncate font-mono text-[12px] text-text" title={m.model}>
                      {m.model}
                    </span>
                    <span className={`inline-flex shrink-0 items-center gap-1.5 text-[12px] ${look.tone}`}>
                      <StatusDot status={look.dot} />
                      {stateWord(m)}
                    </span>
                  </div>
                  {facts && <p className="mt-0.5 text-[11px] text-text-muted">{facts}</p>}
                  {use && <p className="text-[11px] break-words text-text-muted">{use}</p>}
                  {m.state === "loaded" &&
                    (m.canUnload ? (
                      <div className="mt-2">
                        <Button
                          variant="secondary"
                          size="sm"
                          busy={unloading.has(key)}
                          aria-label={`Unload ${m.model}`}
                          onClick={() => void handleUnload(m)}
                        >
                          Unload
                        </Button>
                      </div>
                    ) : (
                      <p className="mt-1.5 text-[11px] text-text-muted">Started in Strata, so it is unloaded there.</p>
                    ))}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>,
    document.body,
  );
}
