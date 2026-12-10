import type { ReactNode } from "react";
import ProjectsTree from "../chats/ProjectsTree";
import type { ChatRef, ChatSummary } from "../chats/api";
import {
  IconActivity,
  IconChartBar,
  IconHierarchy2,
  IconPlus,
  IconPuzzle,
  IconSettings,
  IconUsers,
} from "@tabler/icons-react";

// Left sidebar from DESIGN.md: new chat, nav, projects with their chats, loose chats, settings.
// Projects and chats come from other tools' history (ProjectsTree, T-009).
export type View = "chat" | "extensions";

export default function Sidebar({
  view,
  onView,
  selected,
  onSelect,
}: {
  view: View;
  onView: (v: View) => void;
  selected: ChatRef | null;
  onSelect: (c: ChatSummary | null) => void;
}) {
  return (
    <nav className="flex min-h-0 flex-col gap-0.5 border-r border-line bg-side px-2 py-2.5" aria-label="Main">
      <div className="flex items-center gap-2 px-2 pb-2.5 font-medium">
        <IconHierarchy2 size={18} aria-hidden="true" />
        Central Hub
      </div>
      <button
        onClick={() => {
          onSelect(null);
          onView("chat");
        }}
        className="mb-1.5 flex items-center gap-2 rounded-lg border border-line-strong px-2 py-1.5 text-fg-2 hover:bg-hover">
        <IconPlus size={16} aria-hidden="true" />
        New chat
      </button>
      <NavItem icon={<IconActivity size={16} aria-hidden="true" />} label="Jobs" />
      <NavItem icon={<IconUsers size={16} aria-hidden="true" />} label="Roster" />
      <NavItem
        icon={<IconPuzzle size={16} aria-hidden="true" />}
        label="Extensions"
        active={view === "extensions"}
        onClick={() => onView("extensions")}
      />
      <NavItem icon={<IconChartBar size={16} aria-hidden="true" />} label="Usage" />

      <ProjectsTree
        selected={view === "chat" ? selected : null}
        onSelect={(c) => {
          onSelect(c);
          onView("chat");
        }}
      />
      <NavItem icon={<IconSettings size={16} aria-hidden="true" />} label="Settings" />
    </nav>
  );
}

function NavItem({
  icon,
  label,
  active,
  onClick,
}: {
  icon: ReactNode;
  label: string;
  active?: boolean;
  onClick?: () => void;
}) {
  return (
    <button
      onClick={onClick}
      aria-current={active ? "page" : undefined}
      className={`flex items-center gap-2 rounded-lg px-2 py-1.5 ${active ? "bg-selected text-fg" : "text-fg-2 hover:bg-hover"}`}
    >
      {icon}
      {label}
    </button>
  );
}
