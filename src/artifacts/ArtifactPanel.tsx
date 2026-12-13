// Artifacts panel (T-064): the right-hand column that shows what the agent made or changed.
// Tabs along the top, the active tab's tools on the right (copy, download, open in the
// Windows app, full screen, close). This file and each body are lazy chunks: App loads the
// panel only once something is opened, and a body's code (CodeMirror for files) loads only
// when a tab of that kind opens. Closing every tab unmounts the panel.
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useState,
  useSyncExternalStore,
  type ComponentType,
  type KeyboardEvent,
  type PointerEvent,
} from "react";
import { Button, ConfirmDialog, TabStrip, useToast, type IconName } from "../ui";
import { api } from "./client";
import {
  closeArtifact,
  exportKey,
  getExport,
  setActiveArtifact,
  setFullscreen,
  subscribeExports,
  useArtifacts,
  type Artifact,
  type ArtifactKind,
} from "./store";

export interface BodyProps {
  artifact: Artifact;
  active: boolean;
}

const BODIES: Record<ArtifactKind, ComponentType<BodyProps>> = {
  code: lazy(() => import("./CodeArtifact")),
  diff: lazy(() => import("./DiffArtifact")),
  tree: lazy(() => import("./TreeArtifact")),
  terminal: lazy(() => import("./TerminalArtifact")),
  git: lazy(() => import("./GitArtifact")),
  component: lazy(() => import("./ComponentArtifact")),
  browser: lazy(() => import("./BrowserArtifact")),
  task: lazy(() => import("./TaskArtifact")),
};

const KIND_ICON: Record<ArtifactKind, IconName> = {
  code: "code",
  diff: "diff",
  tree: "folder",
  terminal: "terminal",
  git: "branch",
  component: "eye",
  browser: "globe",
  task: "terminal",
};

export default function ArtifactPanel({
  width,
  onWidth,
  overlay = false,
  hidden = false,
}: {
  width: number;
  onWidth: (w: number) => void;
  /** A drawer over the screen's right side (Jobs) instead of a grid column (Chat). */
  overlay?: boolean;
  /** Kept mounted but out of sight on screens without the panel, so unsaved edits and
   * running terminal commands survive switching screens. */
  hidden?: boolean;
}) {
  const { open, activeId, fullscreen } = useArtifacts();
  const toast = useToast();
  const active = open.find((a) => a.id === activeId) ?? null;
  // Re-render only when what the header buttons can do changes; read the export at click time.
  useSyncExternalStore(subscribeExports, () => exportKey(activeId));
  const exp = getExport(activeId);
  // Closing a terminal whose command is still running asks first (T-076).
  const [confirmClose, setConfirmClose] = useState<string[] | null>(null);
  const closeTabs = useCallback(async (ids: string[]) => {
    const terminals = ids.filter((id) => id.startsWith("terminal:"));
    if (terminals.length) {
      // Loaded only now, so the terminal's code stays out of the panel's own chunk.
      const { terminalBusy } = await import("../terminal/sessions");
      const busy = await Promise.all(terminals.map((id) => terminalBusy(id)));
      if (busy.some(Boolean)) return setConfirmClose(ids);
    }
    ids.forEach(closeArtifact);
  }, []);

  useEffect(() => {
    if (!fullscreen || hidden) return;
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented) setFullscreen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [fullscreen, hidden]);

  const copy = useCallback(async () => {
    const text = getExport(activeId)?.text?.();
    if (text === undefined) return;
    try {
      await navigator.clipboard.writeText(text);
      toast.show({ tone: "success", message: "Copied to the clipboard" });
    } catch {
      toast.show({ tone: "danger", message: "Couldn't copy: Windows didn't allow the clipboard write." });
    }
  }, [activeId, toast]);

  const download = useCallback(async () => {
    const exp = getExport(activeId);
    const text = exp?.text?.();
    if (text === undefined) return;
    try {
      const saved = await api.download(exp?.fileName ?? "artifact.txt", text);
      if (saved) toast.show({ tone: "success", message: `Saved ${exp?.fileName ?? "the file"}` });
    } catch (e) {
      toast.show({ tone: "danger", message: `Couldn't save the file: ${String(e)}` });
    }
  }, [activeId, toast]);

  const openExternal = useCallback(async () => {
    const exp = getExport(activeId);
    if (!active) return;
    try {
      await api.openExternal(active.spec.root, exp?.openPath ?? null);
    } catch (e) {
      toast.show({ tone: "danger", message: `Couldn't open it: ${String(e)}` });
    }
  }, [active, activeId, toast]);

  if (!open.length) return null;
  const canText = !!exp?.text;
  const canOpen = !!exp?.openPath || !!exp?.openFolder;

  return (
    <aside
      data-area="artifacts"
      aria-label="Artifacts"
      style={overlay && !fullscreen ? { width } : undefined}
      hidden={hidden}
      className={`min-h-0 min-w-0 flex-col border-l border-line bg-bg ${
        hidden
          ? "hidden"
          : fullscreen
            ? "fixed inset-0 z-40 flex border-l-0"
            : overlay
              ? "fixed inset-y-0 right-0 z-30 flex shadow-overlay"
              : "relative col-start-3 row-start-1 flex"
      }`}
    >
      {!fullscreen && <PanelResizer width={width} onWidth={onWidth} />}
      <div className="flex h-11 shrink-0 items-stretch border-b border-line">
        <TabStrip
          aria-label="Open artifacts"
          tabs={open.map((a) => ({
            id: a.id,
            label: a.title,
            icon: a.spec.kind === "task" && a.spec.agent ? "robot" : KIND_ICON[a.spec.kind],
            title: a.spec.kind === "task" ? a.spec.title : "path" in a.spec && a.spec.path ? a.spec.path : a.spec.root,
            meta: a.versions.length > 1 ? `v${a.versions[a.versions.length - 1].n}` : undefined,
          }))}
          activeId={activeId}
          onSelect={setActiveArtifact}
          onClose={(id) => void closeTabs([id])}
        />
        <div className="flex shrink-0 items-center gap-0.5 border-l border-line px-2">
          <Button
            variant="ghost"
            size="sm"
            iconOnly
            icon="copy"
            aria-label="Copy"
            title="Copy"
            disabled={!canText}
            onClick={copy}
          />
          <Button
            variant="ghost"
            size="sm"
            iconOnly
            icon="download"
            aria-label="Download"
            title="Download"
            disabled={!canText}
            onClick={download}
          />
          <Button
            variant="ghost"
            size="sm"
            iconOnly
            icon="external"
            aria-label="Open in the Windows app"
            title="Open in the Windows app"
            disabled={!canOpen}
            onClick={openExternal}
          />
          <Button
            variant="ghost"
            size="sm"
            iconOnly
            icon={fullscreen ? "minimize" : "maximize"}
            aria-label={fullscreen ? "Exit full screen" : "Full screen"}
            title={fullscreen ? "Exit full screen (Esc)" : "Full screen"}
            onClick={() => setFullscreen(!fullscreen)}
          />
          <Button
            variant="ghost"
            size="sm"
            iconOnly
            icon="x"
            aria-label="Close all artifacts"
            title="Close all artifacts"
            onClick={() => void closeTabs(open.map((a) => a.id))}
          />
        </div>
      </div>
      {open.map((a) => {
        const Body = BODIES[a.spec.kind];
        const on = a.id === activeId;
        return (
          <div key={a.id} role="tabpanel" aria-label={a.title} hidden={!on} className="flex min-h-0 flex-1 flex-col">
            <Suspense
              fallback={
                <div className="flex flex-1 items-center justify-center text-[12px] text-text-muted">Loading…</div>
              }
            >
              <Body artifact={a} active={on && !hidden} />
            </Suspense>
          </div>
        );
      })}
      <ConfirmDialog
        open={confirmClose !== null}
        title="Close the terminal?"
        tone="danger"
        confirmLabel="Close terminal"
        cancelLabel="Keep it open"
        onCancel={() => setConfirmClose(null)}
        onConfirm={() => {
          confirmClose?.forEach(closeArtifact);
          setConfirmClose(null);
        }}
      >
        A command is still running in it. Closing the terminal ends the shell and the command, and the output is lost.
      </ConfirmDialog>
    </aside>
  );
}

/** Drag handle on the panel's left edge, like the sidebar's (T-022). */
function PanelResizer({ width, onWidth }: { width: number; onWidth: (w: number) => void }) {
  const [dragging, setDragging] = useState(false);
  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    setDragging(true);
  };
  const move = (e: PointerEvent<HTMLDivElement>) => {
    if (dragging) onWidth(window.innerWidth - e.clientX);
  };
  const up = (e: PointerEvent<HTMLDivElement>) => {
    if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
    setDragging(false);
  };
  const key = (e: KeyboardEvent<HTMLDivElement>) => {
    const by = { ArrowLeft: 32, ArrowRight: -32 }[e.key];
    if (!by) return;
    e.preventDefault();
    onWidth(width + by);
  };
  useEffect(() => {
    if (!dragging) return;
    const { cursor, userSelect } = document.body.style;
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
    return () => {
      document.body.style.cursor = cursor;
      document.body.style.userSelect = userSelect;
    };
  }, [dragging]);
  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize artifacts panel"
      aria-valuenow={width}
      tabIndex={0}
      title="Drag to resize"
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onDoubleClick={() => onWidth(window.innerWidth * 0.5)}
      onKeyDown={key}
      className="group absolute top-0 -left-[3px] z-10 h-full w-1.5 cursor-col-resize outline-none"
    >
      <span
        className={`mx-auto block h-full w-px transition-colors duration-[120ms] group-hover:bg-accent group-focus-visible:w-0.5 group-focus-visible:bg-accent ${dragging ? "bg-accent" : "bg-transparent"}`}
      />
    </div>
  );
}
