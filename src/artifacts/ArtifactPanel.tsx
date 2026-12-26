// Artifact bodies (T-064) and what surrounds them: `ArtifactHost` and `ArtifactActions` for the side
// panel (T-151), and the drawer the Jobs screen opens them in, with its own tabs and toolbar. This
// file and each body are lazy chunks: App loads it only once something is opened, and a body's code
// (CodeMirror for files) loads only when a tab of that kind opens.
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
  type ReactNode,
} from "react";
import { Button, TabStrip, useToast } from "../ui";
import { api } from "./client";
import { KIND_ICON } from "./kinds";
import { useCloseArtifacts } from "./useCloseArtifacts";
import {
  exportKey,
  getExport,
  JOBS_OWNER,
  setActiveArtifact,
  setFullscreen,
  subscribeExports,
  useArtifacts,
  type Artifact,
  type ArtifactKind,
  isWebPage,
  openPageInBrowser,
} from "./store";

export interface BodyProps {
  artifact: Artifact;
  active: boolean;
}

const BODIES: Record<ArtifactKind, ComponentType<BodyProps>> = {
  code: lazy(() => import("./CodeArtifact")),
  file: lazy(() => import("./FileArtifact")),
  diff: lazy(() => import("./DiffArtifact")),
  tree: lazy(() => import("./TreeArtifact")),
  terminal: lazy(() => import("./TerminalArtifact")),
  git: lazy(() => import("./GitArtifact")),
  component: lazy(() => import("./ComponentArtifact")),
  browser: lazy(() => import("./BrowserArtifact")),
  data: lazy(() => import("./DataArtifact")),
  sqlite: lazy(() => import("./SqliteArtifact")),
  sheet: lazy(() => import("./SheetArtifact")),
  diagram: lazy(() => import("./DiagramArtifact")),
  document: lazy(() => import("./DocumentArtifact")),
  pdf: lazy(() => import("./PdfArtifact")),
  slides: lazy(() => import("./SlidesArtifact")),
  image: lazy(() => import("./ImageArtifact")),
  tokens: lazy(() => import("./TokensArtifact")),
  canvas: lazy(() => import("./CanvasArtifact")),
  task: lazy(() => import("./TaskArtifact")),
  agentlog: lazy(() => import("./AgentLogArtifact")),
  subagent: lazy(() => import("./SubagentArtifact")),
};

/**
 * What can be done with the artifact in front: copy, download, open in the Windows app. Shown in the
 * side panel's header and in the Jobs drawer's toolbar. Nothing for the browser, which has its own.
 */
export function ArtifactActions({ activeId }: { activeId: string | null }) {
  const active = useArtifacts().open.find((a) => a.id === activeId) ?? null;
  const toast = useToast();
  // Re-render only when what the buttons can do changes; read the export at click time.
  useSyncExternalStore(subscribeExports, () => exportKey(activeId));
  const exp = getExport(activeId);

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

  if (!active || active.spec.kind === "browser") return null;
  const { spec } = active;
  const canText = !!exp?.text;
  const canOpen = !!exp?.openPath || !!exp?.openFolder;
  return (
    <>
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
      {spec.kind === "code" && isWebPage(spec.path) && (
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          icon="globe"
          aria-label="Open in browser"
          title="Open in browser"
          onClick={() => openPageInBrowser(spec.root, spec.path)}
        />
      )}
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
    </>
  );
}

/**
 * The bodies of the artifacts in `ids`. Every body stays mounted, only the front one(s) shown, so
 * unsaved edits, terminals and web pages survive switching tabs or moving between halves. In `grid`
 * mode (used by the side panel), the wrapper is `display: contents` and each visible body is placed
 * on row 3 (top half) or row 7 (lower half) without moving DOM nodes. Without `grid`, it renders a
 * plain flex host for the Jobs drawer and parked browsers.
 */
export function ArtifactHost({
  ids,
  activeId,
  belowActiveId = null,
  visible = true,
  toolbar,
  full = false,
  grid = false,
}: {
  ids: string[];
  activeId: string | null;
  /** Artifact id in front in the side panel's lower half (only in `grid` mode). */
  belowActiveId?: string | null;
  visible?: boolean;
  toolbar?: ReactNode;
  /** Covers the whole window (the drawer's full screen; the side panel grows by itself). */
  full?: boolean;
  /** Places each visible body directly into the parent CSS grid via `display: contents`. */
  grid?: boolean;
}) {
  const mine = useArtifacts().open.filter((a) => ids.includes(a.id));
  if (!mine.length) return null;
  if (grid) {
    return (
      <div className="contents">
        {mine.map((a) => {
          const Body = BODIES[a.spec.kind];
          const isTop = visible && a.id === activeId;
          const isBelow = visible && !isTop && belowActiveId !== null && a.id === belowActiveId;
          const on = isTop || isBelow;
          const slot = isTop ? "col-start-1 row-start-3" : isBelow ? "col-start-1 row-start-7" : "";
          return (
            <div
              key={a.id}
              role="tabpanel"
              aria-label={a.title}
              hidden={!on}
              className={`hub-side-text min-h-0 min-w-0 flex-col bg-bg ${on ? `flex ${slot}` : "hidden"}`}
            >
              <Suspense
                fallback={
                  <div className="flex flex-1 items-center justify-center text-xs text-text-muted">Loading…</div>
                }
              >
                <Body artifact={a} active={on} />
              </Suspense>
            </div>
          );
        })}
      </div>
    );
  }
  return (
    <div
      hidden={!visible}
      className={`min-h-0 min-w-0 flex-1 flex-col bg-bg ${visible ? (full ? "fixed inset-0 z-40 flex" : "flex") : "hidden"}`}
    >
      {toolbar}
      {mine.map((a) => {
        const Body = BODIES[a.spec.kind];
        const on = a.id === activeId;
        return (
          <div key={a.id} role="tabpanel" aria-label={a.title} hidden={!on} className="flex min-h-0 flex-1 flex-col">
            <Suspense
              fallback={<div className="flex flex-1 items-center justify-center text-xs text-text-muted">Loading…</div>}
            >
              <Body artifact={a} active={on && visible} />
            </Suspense>
          </div>
        );
      })}
    </div>
  );
}

/** The drawer over the Jobs screen's right side, where there is no side panel (T-064). */
export default function ArtifactPanel({ width, onWidth }: { width: number; onWidth: (w: number) => void }) {
  const artifacts = useArtifacts();
  const { fullscreen } = artifacts;
  // Only what was opened from Jobs: the chats' artifacts stay in their chats (T-125).
  const open = artifacts.open.filter((a) => a.owner === JOBS_OWNER);
  const activeId = open.some((a) => a.id === artifacts.activeId)
    ? artifacts.activeId
    : (open[open.length - 1]?.id ?? null);
  const { closeTabs, dialog } = useCloseArtifacts();
  const full = fullscreen && open.length > 0;
  useEffect(() => {
    if (!full) return;
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented) setFullscreen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [full]);
  if (!open.length) return null;
  const active = open.find((a) => a.id === activeId);
  // The browser has its own toolbar.
  const toolbar = active && active.spec.kind !== "browser" && (
    <div className="flex h-11 shrink-0 items-center justify-end gap-0.5 border-b border-line px-2">
      <span className="mr-auto truncate pl-2 text-[12px] text-text-muted" title={active.spec.root}>
        {active.spec.root}
      </span>
      <ArtifactActions activeId={activeId} />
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
        aria-label="Close"
        title="Close"
        onClick={() => closeTabs(open.map((a) => a.id))}
      />
    </div>
  );
  return (
    <aside
      data-area="artifacts"
      aria-label="Artifacts"
      style={fullscreen ? undefined : { width }}
      className="fixed inset-y-0 right-0 z-30 flex min-h-0 min-w-0 flex-col border-l border-line bg-bg shadow-overlay"
    >
      <PanelResizer width={width} onWidth={onWidth} />
      <div className="flex h-11 shrink-0 items-stretch border-b border-line">
        <TabStrip
          aria-label="Open artifacts"
          tabs={open.map((a) => ({
            id: a.id,
            label: a.title,
            icon: a.spec.kind === "task" && a.spec.agent ? "robot" : KIND_ICON[a.spec.kind],
            title:
              a.spec.kind === "task" || a.spec.kind === "agentlog" || a.spec.kind === "subagent"
                ? a.spec.title
                : "path" in a.spec && a.spec.path
                  ? a.spec.path
                  : a.spec.root,
            meta: a.versions.length > 1 ? `v${a.versions[a.versions.length - 1].n}` : undefined,
          }))}
          activeId={activeId}
          onSelect={setActiveArtifact}
          onClose={(id) => closeTabs([id])}
        />
      </div>
      <ArtifactHost ids={open.map((a) => a.id)} activeId={activeId} full={full} toolbar={toolbar} />
      {dialog}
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
