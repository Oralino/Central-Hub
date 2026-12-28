import ProjectsTree from "../chats/ProjectsTree";
import { SidebarResizer } from "./SidebarResizer";
import type { ChatRef, ChatSummary } from "../chats/api";
import { Badge, Button, Kbd, NavItem, SectionHeader, StatusDot, Wordmark } from "../ui";

// Left sidebar (DESIGN.md v2 "Layout", mockups/02-chat.png): logo, new chat, nav, Claude's own pages,
// projects with their chats, loose chats, settings. Projects and chats come from other tools' history
// (ProjectsTree, T-009). Its width is set by dragging the right edge (SidebarResizer, T-022).
export type View =
  "chat" | "jobs" | "needsyou" | "roster" | "extensions" | "providers" | "usage" | "explore" | "claude-artifacts";

export default function Sidebar({
  view,
  onView,
  selected,
  onSelect,
  onChatRemoved,
  runningJobsCount = 0,
  waitingJobsCount = 0,
  needsYouCount = 0,
  failedProvidersCount = 0,
  blockedChatIds,
  width,
  onWidth,
  settingsOpen = false,
  onOpenSettings,
  readyUpdateVersion = null,
  installingUpdate = false,
  onRestartToUpdate,
  onDismissUpdate,
}: {
  view: View;
  onView: (v: View) => void;
  selected: ChatRef | null;
  onSelect: (c: ChatSummary | null) => void;
  onChatRemoved?: (c: ChatSummary) => void;
  runningJobsCount?: number;
  /** Jobs that wait on a review or QA prompt; the amber count shows beside the running count, hidden at 0. */
  waitingJobsCount?: number;
  /** Things waiting for the owner (T-090); the count is hidden at 0. */
  needsYouCount?: number;
  /** Connected API providers whose state is `failed` (T-193); hidden at 0. */
  failedProvidersCount?: number;
  /** Ids of chats that wait for the owner; their rows show Blocked. */
  blockedChatIds?: ReadonlySet<string>;
  width: number;
  onWidth: (w: number) => void;
  /** Settings is a pop-up (T-027), not a view. */
  settingsOpen?: boolean;
  onOpenSettings: () => void;
  /** Non-null when a verified update is downloaded and ready to install (T-054). */
  readyUpdateVersion?: string | null;
  installingUpdate?: boolean;
  onRestartToUpdate?: () => void;
  onDismissUpdate?: () => void;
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
          icon="alert"
          label="Needs you"
          current={view === "needsyou"}
          onClick={() => onView("needsyou")}
          title={needsYouCount > 0 ? `${needsYouCount} waiting for you` : undefined}
          badge={
            needsYouCount > 0 ? (
              <Badge tone="warning" mono>
                {needsYouCount}
              </Badge>
            ) : undefined
          }
        />
        <NavItem
          icon="jobs"
          label="Jobs"
          current={view === "jobs"}
          onClick={() => onView("jobs")}
          title={
            [
              runningJobsCount > 0 ? `${runningJobsCount} running job${runningJobsCount === 1 ? "" : "s"}` : null,
              waitingJobsCount > 0 ? `${waitingJobsCount} waiting for you` : null,
            ]
              .filter(Boolean)
              .join(", ") || undefined
          }
          badge={
            runningJobsCount > 0 || waitingJobsCount > 0 ? (
              <span className="inline-flex items-center gap-2">
                {runningJobsCount > 0 && (
                  <span className="inline-flex items-center gap-1.5 font-mono text-[11px] text-accent tabular-nums">
                    <StatusDot status="running" />
                    {runningJobsCount} running
                  </span>
                )}
                {waitingJobsCount > 0 && (
                  <Badge tone="warning" dot="blocked" mono>
                    {waitingJobsCount}
                    <span className="sr-only"> waiting for you</span>
                  </Badge>
                )}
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
        <NavItem
          icon="plug"
          label="API providers"
          current={view === "providers"}
          onClick={() => onView("providers")}
          title={
            failedProvidersCount > 0
              ? `${failedProvidersCount} API ${failedProvidersCount === 1 ? "provider has" : "providers have"} a problem`
              : undefined
          }
          badge={
            failedProvidersCount > 0 ? (
              <Badge tone="warning" mono>
                {failedProvidersCount}
              </Badge>
            ) : undefined
          }
        />
        <NavItem icon="usage" label="Usage" current={view === "usage"} onClick={() => onView("usage")} />
      </div>

      {/* Claude's own claude.ai pages (T-088), apart from Central's (T-178). */}
      <div data-sidebar-box className="flex shrink-0 flex-col gap-px">
        <SectionHeader title="From Claude" className="px-1.5 pt-3 pb-1.5" />
        <NavItem icon="globe" label="Explore" current={view === "explore"} onClick={() => onView("explore")} />
        <NavItem
          icon="layers"
          label="Claude artifacts"
          current={view === "claude-artifacts"}
          onClick={() => onView("claude-artifacts")}
        />
      </div>

      <div data-sidebar-box className="flex min-h-0 flex-1 flex-col">
        <ProjectsTree
          selected={view === "chat" ? selected : null}
          blockedChatIds={blockedChatIds}
          onSelect={(c) => {
            onSelect(c);
            onView("chat");
          }}
          onChatRemoved={onChatRemoved}
        />
      </div>
      <div data-sidebar-box className="shrink-0 border-t border-line pt-2">
        {readyUpdateVersion && onRestartToUpdate && (
          <div className="mb-2 rounded-lg border border-line bg-surface-card p-2.5">
            <div className="flex items-center justify-between gap-1.5">
              <div className="flex min-w-0 items-center gap-1.5">
                <StatusDot status="done" />
                <span className="truncate text-[12px] font-medium text-text">Update ready</span>
                <span className="shrink-0 font-mono text-[11px] text-text-muted tabular-nums">
                  v{readyUpdateVersion}
                </span>
              </div>
              {onDismissUpdate && (
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="x"
                  aria-label="Dismiss update notice"
                  disabled={installingUpdate}
                  onClick={onDismissUpdate}
                />
              )}
            </div>
            <Button
              variant="primary"
              size="sm"
              busy={installingUpdate}
              className="mt-2 w-full"
              onClick={onRestartToUpdate}
            >
              Restart to update
            </Button>
          </div>
        )}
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
