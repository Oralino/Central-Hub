// The chat box's permission menu. Used by ChatView.
import { type PermissionMode } from "../../chats/api";
import { TOP_ROW } from "../composer/fitRow";
import { Badge, Menu, MenuButton, MenuItem, MenuNote, MenuSeparator } from "../../ui";

/** `short` is the one-word form the chat box uses when it is tight, before it shows only the icon. */
const MODES: { mode: PermissionMode; label: string; short: string; hint: string }[] = [
  {
    mode: "auto",
    label: "Auto",
    short: "Auto",
    hint: "Edits and safe commands run. Asks only before risky ones",
  },
  { mode: "acceptEdits", label: "Accept edits", short: "Edits", hint: "Edits run. Asks before commands" },
  { mode: "ask", label: "Ask every time", short: "Ask", hint: "Asks before each edit and command" },
  { mode: "plan", label: "Plan only", short: "Plan", hint: "Reads and plans, changes nothing" },
  { mode: "fullAccess", label: "Full access", short: "Full", hint: "Runs everything, nothing is checked" },
];

export function PermissionPicker({ mode, onChange }: { mode: PermissionMode; onChange: (m: PermissionMode) => void }) {
  const current = MODES.find((m) => m.mode === mode) ?? MODES[0];
  return (
    <Menu
      label="Permissions"
      placement="top-start"
      width={288}
      trigger={(trigger) => (
        <MenuButton
          trigger={trigger}
          icon="shield"
          size="sm"
          tooltip={`Permissions: ${current.label}`}
          aria-label={`Permissions: ${current.label}`}
          fit={{ iconAt: TOP_ROW.permIcon, short: { text: current.short, from: TOP_ROW.permShort } }}
        >
          {current.label}
        </MenuButton>
      )}
    >
      <MenuNote>What the agent may do without asking</MenuNote>
      {MODES.map((m) => (
        <span key={m.mode} className="contents">
          {m.mode === "fullAccess" && <MenuSeparator />}
          <MenuItem checked={m.mode === mode} description={m.hint} onSelect={() => onChange(m.mode)}>
            {m.mode === "auto" ? (
              <span className="flex items-center gap-2">
                {m.label}
                <Badge>Recommended</Badge>
              </span>
            ) : (
              m.label
            )}
          </MenuItem>
        </span>
      ))}
    </Menu>
  );
}
