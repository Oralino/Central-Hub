// The answer at the top of both Roster views (T-160): one sentence with an icon and a line below it.
// TeamAnswer says who can help in chats, or who can't work; ChatLimits says what the limits come to.
import type { ReactNode } from "react";
import type { AgentSpec, MemberStatus, RosterPreset } from "./api";
import { teamHealth } from "./team";
import { Button, Icon, type IconName } from "../ui";

const ICON_TONE = { ok: "text-success", warn: "text-warning", muted: "text-text-muted" } as const;

export function Answer({
  icon,
  tone,
  title,
  children,
}: {
  icon: IconName;
  tone: keyof typeof ICON_TONE;
  title: string;
  children: ReactNode;
}) {
  return (
    <div className="flex items-start gap-3">
      <Icon name={icon} size={20} className={`mt-1 shrink-0 ${ICON_TONE[tone]}`} />
      <div className="min-w-0 flex-1">
        <p className="text-[20px] leading-snug tracking-tight text-text" aria-live="polite">
          {title}
        </p>
        <div className="flex flex-wrap items-center gap-x-1.5 text-[12px] text-text-secondary">{children}</div>
      </div>
    </div>
  );
}

export function TeamAnswer({
  team,
  statuses,
  chatsOn,
  defaultName,
  onOpen,
}: {
  team: RosterPreset;
  statuses: Map<string, MemberStatus> | null;
  chatsOn: boolean;
  /** The team new chats start with, or null when it is this one. */
  defaultName: string | null;
  onOpen: (a: AgentSpec) => void;
}) {
  const { total, broken, exhausted, switchedOff } = teamHealth(team, statuses);
  const names = (list: AgentSpec[]) =>
    list.map((a) => (
      <Button key={a.id} variant="ghost" size="sm" className="-mx-1" onClick={() => onOpen(a)}>
        {a.role}
      </Button>
    ));
  const start = defaultName ? `New chats start with ${defaultName}.` : "New chats start with this team.";

  if (total === 0)
    return (
      <Answer icon="roster" tone="muted" title="This team has no members yet">
        Add a model you'd like to hand work to. Whichever model you chat with leads.
      </Answer>
    );
  if (broken.length > 0)
    return (
      <Answer
        icon="alert"
        tone="warn"
        title={
          broken.length === 1
            ? `${broken[0].role} can't work right now`
            : `${broken.length} members can't work right now`
        }
      >
        <span>Open to see why:</span>
        {names(broken)}
      </Answer>
    );
  if (exhausted.length > 0)
    return (
      <Answer
        icon="alert"
        tone="warn"
        title={
          exhausted.length === 1
            ? `${exhausted[0].role} is out of quota`
            : `${exhausted.length} members are out of quota`
        }
      >
        <span>Back when the plan resets:</span>
        {names(exhausted)}
      </Answer>
    );
  if (!chatsOn)
    return (
      <Answer icon="roster" tone="muted" title="Chats work without the team">
        Build jobs still use it. Turn on Use in chats to let the model you talk to hand work out.
      </Answer>
    );
  if (!statuses)
    return (
      <Answer icon="roster" tone="muted" title="Checking who can work">
        {start}
      </Answer>
    );
  const able = total - switchedOff.length;
  return (
    <Answer
      icon="check"
      tone="ok"
      title={
        able === total
          ? total === 1
            ? "The one member can help in chats"
            : `All ${total} members can help in chats`
          : `${able} of ${total} members can help in chats`
      }
    >
      {switchedOff.length > 0 && (
        <>
          <span>Only in build jobs:</span>
          {names(switchedOff)}
        </>
      )}
      <span className="text-text-muted">{start}</span>
    </Answer>
  );
}
