// Answer (COMPONENTS.md "Answer"): the top sentence of a view, with a state icon beside it and a
// line of details underneath. Sets aria-live="polite" on the title (or the whole block with
// announceAll). Used by the Roster, Extensions and Usage tabs.
import type { ReactNode } from "react";
import { useAnnounced } from "./Announcer";
import { Icon, type IconName } from "./icons";

const ICON_TONE = {
  running: "text-accent",
  ok: "text-success",
  warn: "text-warning",
  danger: "text-danger",
  muted: "text-text-muted",
} as const;

export type AnswerTone = keyof typeof ICON_TONE;

export function Answer({
  icon,
  tone,
  title,
  announceAll,
  className,
  children,
}: {
  icon: IconName;
  tone: AnswerTone;
  title: ReactNode;
  /** Put aria-live="polite" on the whole block rather than only the title, so detail updates are announced too. */
  announceAll?: boolean;
  className?: string;
  children?: ReactNode;
}) {
  const announced = useAnnounced(title);
  return (
    <div
      className={`flex items-start gap-3${className ? ` ${className}` : ""}`}
      aria-live={announceAll ? "polite" : undefined}
    >
      <Icon name={icon} size={20} className={`mt-1 shrink-0 ${ICON_TONE[tone]}`} />
      <div className="min-w-0 flex-1">
        <p
          className="text-[20px] leading-snug tracking-tight text-text"
          aria-live={announceAll || announced ? undefined : "polite"}
        >
          {title}
        </p>
        {children != null && children !== false && (
          <div className="flex flex-wrap items-center gap-x-1.5 text-[12px] text-text-secondary">{children}</div>
        )}
      </div>
    </div>
  );
}
