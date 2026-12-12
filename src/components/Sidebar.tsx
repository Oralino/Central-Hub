import ProjectsTree from "../chats/ProjectsTree";
import { SidebarResizer } from "./SidebarResizer";
import type { ChatRef, ChatSummary } from "../chats/api";
import { Badge, Button, Kbd, NavItem, StatusDot, Wordmark } from "../ui";

// Left sidebar (DESIGN.md v2 "Layout", mockups/02-chat.png): logo, new chat, nav, projects with
// their chats, loose chats, settings. Projects and chats come from other tools' history
// (ProjectsTree, T-009). Its width is set by dragging the right edge (SidebarResizer, T-022).
export type View = "chat" | "jobs" | "roster" | "extensions" | "usage";

export default function Sidebar({
  view,
  onView,
  selected,
  onSelect,
  onChatRemoved,
  runningJobsCount = 0,
  width,
  onWidth,
  settingsOpen = false,
  onOpenSettings,
}: {
  view: View;
  onView: (v: View) => void;
  selected: ChatRef | null;
  onSelect: (c: ChatSummary | null) => void;
  onChatRemoved?: (c: ChatSummary) => void;
  runningJobsCount?: number;
  width: number;
  onWidth: (w: number) => void;
  /** Settings is a pop-up (T-027), not a view. */
  settingsOpen?: boolean;
  onOpenSettings: () => void;
}) {
  return (
    <nav
      data-area="sidebar"
      className="relative flex min-h-0 flex-col gap-px border-r border-line bg-surface-sunk px-2.5 pt-3.5 pb-2.5"
      aria-label="Main"
    >
      <div data-sidebar-box className="flex shrink-0 flex-col gap-px">
        <div className="flex items-center justify-between px-1.5 pb-3.5">
          <Wordmark />
          <Badge mono>beta</Badge>
        </div>
        <Button
          icon="plus"
          className="mb-3 w-full justify-start"
          onClick={() => {
            onSelect(null);
            onView("chat");
          }}
        >
          <span className="flex-1 text-left">New chat</span>
          <Kbd>ctrl n</Kbd>
        </Button>
        <NavItem
          icon="jobs"
          label="Jobs"
          current={view === "jobs"}
          onClick={() => onView("jobs")}
          title={
            runningJobsCount > 0 ? `${runningJobsCount} running job${runningJobsCount === 1 ? "" : "s"}` : undefined
          }
          badge={
            runningJobsCount > 0 ? (
              <span className="inline-flex items-center gap-1.5 font-mono text-[11px] text-accent tabular-nums">
                <StatusDot status="running" />
                {runningJobsCount} running
              </span>
            ) : undefined
          }
        />
        <NavItem icon="roster" label="Roster" current={view === "roster"} onClick={() => onView("roster")} />
        <NavItem
          icon="extensions"
          label="Extensions"
          current={view === "extensions"}
          onClick={() => onView("extensions")}
        />
        <NavItem icon="usage" label="Usage" current={view === "usage"} onClick={() => onView("usage")} />
      </div>

      <div data-sidebar-box className="flex min-h-0 flex-1 flex-col">
        <ProjectsTree
          selected={view === "chat" ? selected : null}
          onSelect={(c) => {
            onSelect(c);
            onView("chat");
          }}
          onChatRemoved={onChatRemoved}
        />
      </div>
      <div data-sidebar-box className="shrink-0 border-t border-line pt-2">
        <NavItem
          icon="settings"
          label="Settings"
          current={settingsOpen}
          onClick={onOpenSettings}
          badge={<Kbd>ctrl ,</Kbd>}
        />
      </div>
      <SidebarResizer width={width} onWidth={onWidth} />
    </nav>
  );
}
