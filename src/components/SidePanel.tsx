import { useEffect, useRef, type ReactNode, type RefObject } from "react";
import { Button, EmptyState, Icon, Menu, MenuGroup, MenuItem, RAIL_WIDTH, TabStrip, type TabItem } from "../ui";
import { PanelResizer, SplitResizer } from "./PanelResizer";
import { PANEL_MAX, PANEL_MIN, PANEL_TOOLS, SPLIT_MAX, SPLIT_MIN, toolInfo, type PanelTool } from "./panelTools";
import type { PanelMode, RailDragState } from "./usePanel";

export interface SidePanelHalf {
  tool: PanelTool;
  tabs: TabItem[];
  active: string | null;
  onActivate: (id: string) => void;
  onClose: (id: string) => void;
  /** Opens one more of the tool's items; undefined when it has only one. */
  onNew?: () => void;
  /** Buttons for the open item (`ArtifactActions` or `OverviewMenu`). */
  actions?: ReactNode;
}

const newLabel = (tool: PanelTool) => (tool === "terminal" ? "New terminal" : "New page");

const hasTabs = (half: SidePanelHalf) => half.tabs.length > 1 || half.tabs.some((t) => t.closable !== false);

/** Tool-picker menu button in each half's header; choosing the other half's tool swaps them. */
function HalfTitleMenu({
  tool,
  shortcuts = false,
  onSelect,
}: {
  tool: PanelTool;
  /** Only the top half's menu names the shortcuts: they open a tool there. */
  shortcuts?: boolean;
  onSelect: (next: PanelTool) => void;
}) {
  const info = toolInfo(tool);
  return (
    <h2 className="mr-auto min-w-0">
      <Menu
        label="Choose tool"
        placement="bottom-start"
        width={220}
        trigger={(props) => (
          <Button
            {...props}
            variant="ghost"
            size="sm"
            title="Show another tool here"
            className="-ml-2 gap-1.5 px-2 text-sm font-semibold text-text"
          >
            <span className="truncate">{info.label}</span>
            <Icon name="chev-d" size={12} className="shrink-0 text-text-muted" />
          </Button>
        )}
      >
        {PANEL_TOOLS.map((t) => (
          <MenuItem
            key={t.id}
            icon={t.icon}
            shortcut={shortcuts ? t.keys : undefined}
            disabled={t.id === tool}
            onSelect={() => onSelect(t.id)}
          >
            {t.label}
          </MenuItem>
        ))}
      </Menu>
    </h2>
  );
}

/** Empty state for a half that has no folder or no open terminal/browser item yet. */
function HalfEmpty({ tool, folder, onNew }: { tool: PanelTool; folder: string | null; onNew: () => void }) {
  const info = toolInfo(tool);
  if (info.needsFolder && !folder) {
    return (
      <EmptyState icon={info.icon} title="No folder yet">
        {info.label} shows a chat's folder, once the chat has started in one.
      </EmptyState>
    );
  }
  if (tool === "terminal") {
    return (
      <EmptyState
        icon="terminal"
        title="No terminal open"
        action={
          <Button size="sm" onClick={onNew}>
            Open a terminal
          </Button>
        }
      >
        It opens in this chat's folder.
      </EmptyState>
    );
  }
  if (tool === "browser") {
    return (
      <EmptyState
        icon="globe"
        title="No page open"
        action={
          <Button size="sm" onClick={onNew}>
            Open a page
          </Button>
        }
      >
        The chat's agent can use the same pages.
      </EmptyState>
    );
  }
  return null;
}

/**
 * The side panel (T-151): one column showing one tool, or two tools stacked with a draggable
 * horizontal divider. Laid out as a single CSS grid so `children` (one `ArtifactHost` with
 * `display: contents`) places each visible artifact body on row 3 (top) or row 7 (below) without
 * ever remounting or moving DOM nodes. `full` fills the window up to the rail; below 1200px it
 * slides over the chat.
 */
export function SidePanel({
  mode,
  top,
  below,
  split,
  onSplit,
  onSwitchTop,
  onSwitchBelow,
  onSwap,
  onCloseBelow,
  width,
  onWidth,
  onHide,
  full,
  onFull,
  folder,
  overview,
  status,
  drag,
  panelRef,
  children,
}: {
  /** Null keeps it mounted but out of sight. */
  mode: PanelMode | null;
  top: SidePanelHalf;
  below: SidePanelHalf | null;
  split: number;
  onSplit: (next: number | null) => void;
  onSwitchTop: (tool: PanelTool) => void;
  onSwitchBelow: (tool: PanelTool) => void;
  onSwap: () => void;
  onCloseBelow: () => void;
  width: number;
  /** Null goes back to the tool's (or split's) default width. */
  onWidth: (w: number | null) => void;
  onHide: () => void;
  full: boolean;
  onFull: (full: boolean) => void;
  /** The chat's folder; Changes, Files and Terminal need one. */
  folder: string | null;
  overview: ReactNode;
  /** Status bar at the foot of the panel when a chat is open and Overview is in neither half. */
  status?: ReactNode;
  /** Active rail drag state, when showing the "Show here" / "Show below" drop areas. */
  drag?: RailDragState | null;
  panelRef?: RefObject<HTMLDivElement | null>;
  children?: ReactNode;
}) {
  const internalRef = useRef<HTMLDivElement>(null);
  const panesRef = panelRef ?? internalRef;
  const topInfo = toolInfo(top.tool);
  const belowInfo = below ? toolInfo(below.tool) : null;
  const overlay = mode === "overlay";
  const topShowsOverview = top.tool === "overview" && !top.active;
  const belowShowsOverview = !!below && below.tool === "overview" && !below.active;
  const overviewVisible = topShowsOverview || belowShowsOverview;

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

  // Native WebView2 browser pages track their host rect via ResizeObserver and window resize;
  // swapping halves at a 50/50 split changes `top` without changing size, so nudge them after paint.
  useEffect(() => {
    if (!mode) return;
    const frame = requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
    return () => cancelAnimationFrame(frame);
  }, [mode, top.tool, below?.tool, split, full, width]);

  const place = full
    ? "fixed inset-y-0 left-0 z-40"
    : overlay
      ? "fixed inset-y-0 z-40 max-w-[calc(100%-104px)] shadow-overlay"
      : "relative col-start-3 row-start-1";

  const gridTemplateRows = below
    ? `auto auto minmax(0, ${split}fr) auto auto auto minmax(0, ${1 - split}fr)`
    : "auto auto minmax(0, 1fr)";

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
        data-area={overviewVisible ? "panel" : "side"}
        hidden={!mode}
        aria-label={belowInfo ? `Side panel: ${topInfo.label} and ${belowInfo.label}` : `Side panel: ${topInfo.label}`}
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
        <div ref={panesRef} style={{ gridTemplateRows }} className="relative grid min-h-0 flex-1 grid-cols-1">
          {/* Row 1: Top header */}
          <header className="col-start-1 row-start-1 flex h-14 min-w-0 items-center gap-0.5 border-b border-line pr-2.5 pl-4">
            <HalfTitleMenu tool={top.tool} shortcuts onSelect={onSwitchTop} />
            {top.actions}
            {!below && (
              <Menu
                label="Show a second tool below"
                placement="bottom-end"
                width={220}
                trigger={(props) => (
                  <Button
                    {...props}
                    variant="ghost"
                    size="sm"
                    iconOnly
                    icon="panel"
                    aria-label="Show a second tool below"
                    title="Show a second tool below"
                    className="rotate-90"
                  />
                )}
              >
                <MenuGroup label="Show below">
                  {PANEL_TOOLS.filter((t) => t.id !== top.tool).map((t) => (
                    <MenuItem key={t.id} icon={t.icon} onSelect={() => onSwitchBelow(t.id)}>
                      {t.label}
                    </MenuItem>
                  ))}
                </MenuGroup>
              </Menu>
            )}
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

          {/* Row 2: Top tabs */}
          {hasTabs(top) && (
            <div className="col-start-1 row-start-2 flex h-9 min-w-0 items-stretch border-b border-line">
              <TabStrip
                aria-label={`Open in ${topInfo.label}`}
                tabs={top.tabs}
                activeId={top.active ?? "overview"}
                onSelect={top.onActivate}
                onClose={top.onClose}
              />
              {top.onNew && (
                <div className="flex shrink-0 items-center px-1">
                  <Button
                    variant="ghost"
                    size="sm"
                    iconOnly
                    icon="plus"
                    aria-label={newLabel(top.tool)}
                    title={newLabel(top.tool)}
                    onClick={top.onNew}
                  />
                </div>
              )}
            </div>
          )}

          {/* Row 4–6: Divider, lower header and lower tabs */}
          {below && belowInfo && (
            <>
              <SplitResizer split={split} min={SPLIT_MIN} max={SPLIT_MAX} containerRef={panesRef} onSplit={onSplit} />
              <header className="col-start-1 row-start-5 flex h-11 min-w-0 items-center gap-0.5 border-b border-line pr-2.5 pl-4">
                <HalfTitleMenu tool={below.tool} onSelect={onSwitchBelow} />
                {below.actions}
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="chev-u"
                  aria-label="Move to the top half"
                  title="Move to the top half"
                  onClick={onSwap}
                />
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="x"
                  aria-label="Close this half"
                  title="Close this half"
                  onClick={onCloseBelow}
                />
              </header>
              {hasTabs(below) && (
                <div className="col-start-1 row-start-6 flex h-9 min-w-0 items-stretch border-b border-line">
                  <TabStrip
                    aria-label={`Open in ${belowInfo.label}`}
                    tabs={below.tabs}
                    activeId={below.active ?? "overview"}
                    onSelect={below.onActivate}
                    onClose={below.onClose}
                  />
                  {below.onNew && (
                    <div className="flex shrink-0 items-center px-1">
                      <Button
                        variant="ghost"
                        size="sm"
                        iconOnly
                        icon="plus"
                        aria-label={newLabel(below.tool)}
                        title={newLabel(below.tool)}
                        onClick={below.onNew}
                      />
                    </div>
                  )}
                </div>
              )}
            </>
          )}

          {/* Overview body: placed on row 3 or row 7 so swapping halves never remounts it */}
          {overviewVisible && mode && (
            <div
              className={`relative col-start-1 flex min-h-0 flex-col gap-2.5 overflow-y-auto p-3 ${
                topShowsOverview ? "row-start-3" : "row-start-7"
              }`}
            >
              {overview}
            </div>
          )}

          {/* One ArtifactHost (`display: contents`), placing active bodies directly on row 3 or row 7 */}
          {children}

          {/* Empty states when a half shows neither Overview nor an active artifact */}
          {!topShowsOverview && !top.active && (
            <div className="col-start-1 row-start-3 grid min-h-0 place-items-center">
              <HalfEmpty tool={top.tool} folder={folder} onNew={() => top.onActivate("new")} />
            </div>
          )}
          {below && !belowShowsOverview && !below.active && (
            <div className="col-start-1 row-start-7 grid min-h-0 place-items-center">
              <HalfEmpty tool={below.tool} folder={folder} onNew={() => below.onActivate("new")} />
            </div>
          )}

          {/* Drag-and-drop targets when dragging a tool from the rail */}
          {drag && (
            <div
              data-hub-overlay=""
              aria-hidden="true"
              className="absolute inset-0 z-20 flex flex-col gap-2 bg-bg/70 p-2"
            >
              <div
                className={`grid flex-1 place-items-center rounded-xl border border-dashed text-sm font-medium ${
                  drag.zone === "top"
                    ? "border-accent bg-accent-tint text-text"
                    : "border-line-strong text-text-secondary"
                }`}
              >
                Show here
              </div>
              <div
                className={`grid flex-1 place-items-center rounded-xl border border-dashed text-sm font-medium ${
                  drag.zone === "below"
                    ? "border-accent bg-accent-tint text-text"
                    : "border-line-strong text-text-secondary"
                }`}
              >
                Show below
              </div>
            </div>
          )}
        </div>
        {status}
      </aside>
    </>
  );
}
