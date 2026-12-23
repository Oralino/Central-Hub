import { useEffect, type ReactNode } from "react";
import { Button, EmptyState, RAIL_WIDTH, TabStrip, type TabItem } from "../ui";
import { PanelResizer } from "./PanelResizer";
import { PANEL_MAX, PANEL_MIN, toolInfo, type PanelTool } from "./panelTools";
import type { PanelMode } from "./usePanel";

/**
 * The side panel (T-151): one column that shows the tool picked on the rail. A header with the tool's
 * name and what can be done with the open item, a tab strip when the tool has more than one thing open,
 * then the body. Overview's body is `overview`; every other tool shows artifacts, whose bodies
 * (`children`, an `ArtifactHost`) stay mounted while hidden, so unsaved edits and web pages survive.
 * `full` fills the window up to the rail. In a narrow window it slides over the chat.
 */
export function SidePanel({
  mode,
  tool,
  width,
  onWidth,
  onHide,
  full,
  onFull,
  tabs,
  active,
  onActivate,
  onClose,
  onNew,
  folder,
  actions,
  overview,
  children,
}: {
  /** Null keeps it mounted but out of sight. */
  mode: PanelMode | null;
  tool: PanelTool;
  width: number;
  /** Null goes back to the tool's own width. */
  onWidth: (w: number | null) => void;
  onHide: () => void;
  full: boolean;
  onFull: (full: boolean) => void;
  tabs: TabItem[];
  active: string | null;
  onActivate: (id: string) => void;
  onClose: (id: string) => void;
  /** Opens one more of the tool's items; undefined when it has only one. */
  onNew?: () => void;
  /** The chat's folder; Changes, Files and Terminal need one. */
  folder: string | null;
  /** Buttons for the open item (`ArtifactActions`). */
  actions?: ReactNode;
  overview: ReactNode;
  children?: ReactNode;
}) {
  const info = toolInfo(tool);
  const overlay = mode === "overlay";
  const showsOverview = tool === "overview" && !active;
  useEffect(() => {
    if (!full && !overlay) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      // In a terminal Escape belongs to the program running there.
      if (e.target instanceof Element && e.target.closest(".xterm")) return;
      if (full) onFull(false);
      else onHide();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [full, overlay, onFull, onHide]);

  const place = full
    ? "fixed inset-y-0 left-0 z-40"
    : overlay
      ? "fixed inset-y-0 z-40 max-w-[calc(100%-104px)] shadow-overlay"
      : "relative col-start-3 row-start-1";
  return (
    <>
      {overlay && !full && (
        <button
          type="button"
          aria-label="Close the side panel"
          tabIndex={-1}
          onClick={onHide}
          style={{ right: RAIL_WIDTH }}
          className="fixed inset-y-0 left-0 z-30 bg-bg/60"
        />
      )}
      <aside
        // Overview is the area a custom theme's background can show through.
        data-area={showsOverview ? "panel" : "side"}
        hidden={!mode}
        aria-label={`Side panel: ${info.label}`}
        style={full ? { right: RAIL_WIDTH } : overlay ? { right: RAIL_WIDTH, width } : undefined}
        className={`${mode ? "flex" : "hidden"} min-h-0 min-w-0 flex-col border-l border-line-strong bg-bg ${place}`}
      >
        {!full && (
          <PanelResizer
            label="Resize the side panel"
            width={width}
            min={PANEL_MIN}
            max={PANEL_MAX}
            offset={RAIL_WIDTH}
            onWidth={onWidth}
            onShut={onHide}
          />
        )}
        <header className="flex h-14 shrink-0 items-center gap-0.5 border-b border-line pr-2.5 pl-4">
          <h2 className="mr-auto truncate text-[14px] font-medium text-text">{info.label}</h2>
          {actions}
          <Button
            variant="ghost"
            size="sm"
            iconOnly
            icon={full ? "minimize" : "maximize"}
            aria-label={full ? "Back to the side" : "Fill the window"}
            title={full ? "Back to the side (Esc)" : "Fill the window"}
            onClick={() => onFull(!full)}
          />
        </header>
        {(tabs.length > 1 || tabs.some((t) => t.closable !== false)) && (
          <div className="flex h-9 shrink-0 items-stretch border-b border-line">
            <TabStrip
              aria-label={`Open in ${info.label}`}
              tabs={tabs}
              activeId={active ?? "overview"}
              onSelect={onActivate}
              onClose={onClose}
            />
            {onNew && (
              <div className="flex shrink-0 items-center px-1">
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="plus"
                  aria-label="New page"
                  title="New page"
                  onClick={onNew}
                />
              </div>
            )}
          </div>
        )}
        {showsOverview && mode && (
          <div className="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto px-4 py-5">{overview}</div>
        )}
        <div className={`hub-side-text min-h-0 flex-1 flex-col ${showsOverview ? "hidden" : "flex"}`}>
          {children}
          {!active && !showsOverview && (
            <div className="grid flex-1 place-items-center">
              {info.needsFolder && !folder ? (
                <EmptyState icon={info.icon} title="No folder yet">
                  {info.label} shows a chat's folder, once the chat has started in one.
                </EmptyState>
              ) : tool === "terminal" ? (
                <EmptyState
                  icon="terminal"
                  title="No terminal open"
                  action={
                    <Button size="sm" onClick={() => onActivate("new")}>
                      Open a terminal
                    </Button>
                  }
                >
                  It opens in this chat's folder.
                </EmptyState>
              ) : tool === "browser" ? (
                <EmptyState
                  icon="globe"
                  title="No page open"
                  action={
                    <Button size="sm" onClick={() => onActivate("new")}>
                      Open a page
                    </Button>
                  }
                >
                  The chat's agent can use the same pages.
                </EmptyState>
              ) : null}
            </div>
          )}
        </div>
      </aside>
    </>
  );
}
