// Callout: an inline notice inside a screen or dialog (a failed load, a skipped file, a limit
// reached). Danger and warning notices are announced; success and info ones are not.
import type { ReactNode } from "react";
import { Icon, type IconName } from "./icons";

type CalloutTone = "danger" | "warning" | "success" | "info";

const TONE: Record<CalloutTone, { box: string; icon: IconName }> = {
  danger: { box: "border-danger/40 bg-danger-tint text-danger", icon: "alert" },
  warning: { box: "border-warning/40 bg-warning-tint text-warning", icon: "alert" },
  success: { box: "border-line bg-surface-card text-text-secondary", icon: "check" },
  info: { box: "border-line bg-surface-card text-text-secondary", icon: "info" },
};

export function Callout({
  tone,
  icon,
  className = "",
  children,
}: {
  tone: CalloutTone;
  /** Defaults to the tone's icon; pass null for none. */
  icon?: IconName | null;
  className?: string;
  children: ReactNode;
}) {
  const t = TONE[tone];
  const iconName = icon === undefined ? t.icon : icon;
  const urgent = tone === "danger" || tone === "warning";
  return (
    <div
      role={urgent ? "alert" : "note"}
      className={`flex items-start gap-2 rounded-md border px-3 py-2 text-[12px] ${t.box} ${className}`}
    >
      {iconName && (
        <Icon name={iconName} size={14} className={`mt-0.5 shrink-0 ${tone === "success" ? "text-success" : ""}`} />
      )}
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}
