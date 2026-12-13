import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button, ChromeTabs, Kbd, Menu, MenuItem, type ChromeTab } from "../ui";
import { PanelResizer } from "./PanelResizer";
import { SideSwitch } from "./PanelSwitches";
import { LAUNCHERS, type LauncherKind } from "./sideTabs";
import { SIDE_DEFAULT, SIDE_MAX, SIDE_MIN, type SideMode } from "./usePanel";

/**
 * The side panel (T-077): one column with a Chrome-style tab strip. Each tab is an open artifact of
 * the chat. The selected tab is lighter and flows into the row under it; the others sit flat on
 * the strip with thin dividers; each has an icon, a title and a close button, and a + lists what
 * can be opened. With no tab open the panel lists the same launchers, with the shortcuts. In a
 * narrow window it slides over the chat. The panel's own switch sits at the right end of the strip.
 */
export function SidePanel({
  mode,
  width,
  onWidth,
  tabs,
  active,
  onActivate,
  onClose,
  onOpen,
  canOpenFolder,
  onHide,
  children,
  closed = false,
}: {
  mode: SideMode;
  width: number;
  onWidth: (w: number) => void;
  tabs: ChromeTab[];
  active: string | null;
  onActivate: (id: string) => void;
  onClose: (id: string) => void;
  onOpen: (kind: LauncherKind) => void;
  /** Whether the chat has a folder; Changes, Files, History and Terminal need one. */
  canOpenFolder: boolean;
  onHide: () => void;
  /** The artifact bodies (`ArtifactHost`): always mounted, only the front one shown, so unsaved
   * edits survive tab switches. */
  children?: ReactNode;
  /** Kept mounted but out of sight, so pages in its tabs keep running while the panel is closed. */
  closed?: boolean;
}) {
  // The strip measures itself so the tabs can use the room there is. What is not for tabs: the
  // strip's padding, the + button and the switch, and the selected tab's 10px curved shoulders.
  const strip = useRef<HTMLDivElement>(null);
  const [stripWidth, setStripWidth] = useState(0);
  useEffect(() => {
    const el = strip.current;
    if (!el) return;
    const measure = () => setStripWidth(el.clientWidth);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  const needsFolder = (kind: LauncherKind) => kind !== "browser" && !canOpenFolder;
  const showEmpty = !active || !tabs.some((t) => t.id === active);
  const panel = (
    <aside
      data-area="side"
      hidden={closed}
      aria-label="Side panel"
      style={mode === "overlay" ? { width: `min(${width}px, 100%)` } : undefined}
      className={`relative flex min-h-0 min-w-0 flex-col border-l border-line-strong bg-bg ${mode === "overlay" ? "h-full shadow-overlay" : ""}`}
    >
      {mode === "docked" && (
        <PanelResizer
          label="Resize side panel"
          width={width}
          min={SIDE_MIN}
          max={SIDE_MAX}
          initial={SIDE_DEFAULT}
          onWidth={onWidth}
        />
      )}
      <div ref={strip} className="flex h-14 shrink-0 items-end border-b border-line bg-surface-sunk pr-3 pl-2">
        <ChromeTabs
          aria-label="Open tabs"
          tabs={tabs}
          activeId={active}
          onSelect={onActivate}
          onClose={onClose}
          room={Math.max(0, stripWidth - 110)}
        />
        {/* Beside the tabs it sits level with them; alone it is level with the switch and the
            chat header's buttons. */}
        <div className={`ml-1.5 shrink-0 ${tabs.length === 0 ? "self-center" : "mb-1"}`}>
          <Menu
            label="Open in the side panel"
            placement="bottom-start"
            width={250}
            trigger={(props) => (
              <Button {...props} variant="ghost" size="sm" iconOnly icon="plus" aria-label="Open a new tab" />
            )}
          >
            {LAUNCHERS.map((l) => (
              <MenuItem
                key={l.kind}
                icon={l.icon}
                shortcut={l.keys}
                disabled={needsFolder(l.kind)}
                onSelect={() => onOpen(l.kind)}
              >
                {l.label}
              </MenuItem>
            ))}
          </Menu>
        </div>
        <span className="flex-1" />
        <div className="ml-2 flex h-14 shrink-0 items-center">
          <SideSwitch on onClick={onHide} />
        </div>
      </div>
      <div className="flex min-h-0 flex-1 flex-col">
        {children}
        {showEmpty && (
          <div className="flex flex-1 flex-col items-center justify-center gap-1 px-4">
            {LAUNCHERS.map((l) => (
              <Button
                key={l.kind}
                variant="ghost"
                icon={l.icon}
                disabled={needsFolder(l.kind)}
                onClick={() => onOpen(l.kind)}
                className="w-full max-w-72 justify-start"
              >
                <span className="flex-1 text-left">{l.label}</span>
                {l.keys && <Kbd>{l.keys}</Kbd>}
              </Button>
            ))}
            {!canOpenFolder && (
              <p className="mt-2 max-w-72 text-center text-[12px] text-text-muted">
                Open a chat in a folder to browse its files, changes and history.
              </p>
            )}
          </div>
        )}
      </div>
    </aside>
  );
  if (mode === "docked") return panel;
  return (
    <div hidden={closed} className="fixed inset-0 z-40 flex justify-end">
      <button
        type="button"
        aria-label="Close the side panel"
        tabIndex={-1}
        onClick={onHide}
        className="absolute inset-0 bg-bg/60"
      />
      <div className="relative flex h-full max-w-full">{panel}</div>
    </div>
  );
}
