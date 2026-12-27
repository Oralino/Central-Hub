// The More tab (T-189): the way to every screen that has no tab of its own.
import { Icon, type IconName } from "../ui";

const ROWS: { href: string; icon: IconName; title: string; detail: string }[] = [
  { href: "#/usage", icon: "usage", title: "Usage and plans", detail: "Tokens, costs and what is left" },
  { href: "#/roster", icon: "roster", title: "Roster", detail: "Your teams of agents" },
  { href: "#/extensions", icon: "extensions", title: "Extensions", detail: "MCP servers, plugins, skills and agents" },
  { href: "#/computer", icon: "cpu", title: "This computer", detail: "Memory and local models" },
  { href: "#/settings", icon: "settings", title: "Settings", detail: "How Central works on your PC" },
  { href: "#/phone", icon: "phone", title: "This phone", detail: "Notifications, fingerprint and pairing" },
];

export function MoreScreen() {
  return (
    <nav aria-label="More" className="divide-y divide-line">
      {ROWS.map((row) => (
        <a
          key={row.href}
          href={row.href}
          className="flex min-h-15 items-center gap-3 py-2.5 text-inherit no-underline active:bg-surface-raised"
        >
          <span className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-line bg-surface-raised text-text-secondary">
            <Icon name={row.icon} size={18} />
          </span>
          <span className="min-w-0 flex-1">
            <span className="block text-sm text-text">{row.title}</span>
            <span className="block truncate text-xs text-text-muted">{row.detail}</span>
          </span>
          <Icon name="chev-r" size={14} className="shrink-0 text-text-muted" />
        </a>
      ))}
    </nav>
  );
}
