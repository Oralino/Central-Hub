// The chat box's permission menu. Used by ChatView.
import { type PermissionMode } from "../../chats/api";
import { TOP_ROW } from "../composer/fitRow";
import { Menu, MenuButton, MenuItem, MenuNote, MenuSeparator } from "../../ui";

/** `short` is the one-word form the chat box uses when it is tight, before it shows only the icon. */
const MODES: { mode: PermissionMode; label: string; short: string; hint: string }[] = [
  { mode: "ask", label: "Ask every time", short: "Ask", hint: "Asks you before each edit and risky command" },
  { mode: "acceptEdits", label: "Accept edits", short: "Edits", hint: "File edits yes, risky commands ask you" },
  { mode: "plan", label: "Plan only", short: "Plan", hint: "Reads and plans, changes nothing" },
  { mode: "fullAccess", label: "Full access", short: "Full", hint: "Edits and runs any command without asking" },
];

export function PermissionPicker({ mode, onChange }: { mode: PermissionMode; onChange: (m: PermissionMode) => void }) {
  const current = MODES.find((m) => m.mode === mode) ?? MODES[1];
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
            {m.label}
          </MenuItem>
        </span>
      ))}
    </Menu>
  );
}
