// The icon of a state mark: the live dot for "running", else a hub icon in the mark's tone.
import { Icon, StatusDot } from "../ui";
import type { StateMark } from "./display";

export function MarkIcon({ mark }: { mark: StateMark }) {
  if (mark.icon === "running") return <StatusDot status="running" />;
  return <Icon name={mark.icon} size={14} className={mark.tone} />;
}
