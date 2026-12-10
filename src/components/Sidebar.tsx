import type { ReactNode } from "react";
import {
  IconActivity,
  IconChartBar,
  IconFolderPlus,
  IconHierarchy2,
  IconPlus,
  IconPuzzle,
  IconSettings,
  IconUsers,
} from "@tabler/icons-react";

// Left sidebar from DESIGN.md: new chat, nav, projects with their chats, loose chats, settings.
// Static shell for T-001; projects and chats get wired to the store in a later ticket.
export type View = "chat" | "extensions";

export default function Sidebar({ view, onView }: { view: View; onView: (v: View) => void }) {
  return (
    <nav className="flex min-h-0 flex-col gap-0.5 border-r border-line bg-side px-2 py-2.5" aria-label="Main">
      <div className="flex items-center gap-2 px-2 pb-2.5 font-medium">
        <IconHierarchy2 size={18} aria-hidden="true" />
        Central Hub
      </div>
      <button
        onClick={() => onView("chat")}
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

      <div className="flex items-center justify-between px-2 pt-3 pb-1">
        <span className="text-[11px] text-fg-muted">Projects</span>
        <button className="rounded-md p-0.5 text-fg-2 hover:bg-hover" aria-label="New project">
          <IconFolderPlus size={16} aria-hidden="true" />
        </button>
      </div>
      <p className="px-2 text-[12px] text-fg-muted">Add a project to group chats around a code folder.</p>

      <div className="px-2 pt-3 pb-1 text-[11px] text-fg-muted">Chats</div>

      <div className="flex-1" />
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
