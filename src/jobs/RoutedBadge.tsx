// "Routed by" label of a task (T-093): who chose its agent. Always an icon and words, never colour.
import { Badge } from "../ui";
import type { RouteInfo } from "../settings/api";

/** The short words for how a task got its agent. */
export function routedLabel(info: RouteInfo): string {
  if (info.source === "rule") return info.ruleName ? `Rule: ${info.ruleName}` : "Rule";
  if (info.source === "explicit") return "Explicit (orchestrator)";
  return "Default";
}

export function RoutedBadge({ info }: { info: RouteInfo }) {
  const icon = info.source === "rule" ? "filter" : info.source === "explicit" ? "robot" : "roster";
  return (
    <Badge icon={icon} title={info.reason} className="max-w-full">
      <span className="truncate">{routedLabel(info)}</span>
    </Badge>
  );
}
