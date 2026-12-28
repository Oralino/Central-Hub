// One member, or the build job lead, as one line of the Roster (T-160): who, what it does, the exact
// model, what it costs and whether chats use it. Rendered by RosterView; opens in place to MemberEditor.
import type { ReactNode } from "react";
import { parseRouterModel } from "../providers/display";
import { EFFORT_LABELS, isOrchestratorAgent, type AgentSpec, type MemberStatus } from "./api";
import { canDo, inChats, kindLabel, memberNote } from "./team";
import { ExpandRow, Icon, ProviderMark, Toggle, providerName, toProvider } from "../ui";

export function MemberRow({
  agent,
  status,
  chatsOn,
  open,
  onOpen,
  onUseInChats,
  children,
}: {
  agent: AgentSpec;
  status: MemberStatus | null;
  chatsOn: boolean;
  open: boolean;
  onOpen: () => void;
  onUseInChats?: (on: boolean) => void;
  /** The form, rendered only while open. */
  children: ReactNode;
}) {
  const isLead = isOrchestratorAgent(agent);
  const router = agent.provider === "router" ? parseRouterModel(agent.model) : null;
  const provider = router ? null : toProvider(agent.provider);
  const note = isLead ? null : memberNote(agent, status);
  const broken = !!status && status.state !== "ready";
  const why = !chatsOn ? "Turn on Use in chats first" : broken ? "It can't work right now" : undefined;
  const effort = agent.effort ? EFFORT_LABELS[agent.effort].toLowerCase() : "default";
  return (
    <ExpandRow
      open={open}
      onToggle={onOpen}
      itemId={agent.id}
      details={children}
      trailing={
        <span className="flex w-10 justify-end">
          {!isLead && (
            <Toggle
              checked={inChats(agent) && chatsOn && !broken}
              disabled={!chatsOn || broken}
              title={why}
              aria-label={`Use ${agent.role} in chats`}
              onChange={(on) => onUseInChats?.(on)}
            />
          )}
        </span>
      }
    >
      <span className="flex items-center gap-3">
        {router ? (
          <ProviderMark
            provider={router.entryId ?? "router"}
            name={router.entryId ? providerName(router.entryId) : "Central API"}
            size="sm"
          />
        ) : (
          provider && <ProviderMark provider={provider} size="sm" />
        )}
        <span className="flex min-w-0 flex-1 flex-col @3xl:grid @3xl:grid-cols-[minmax(0,1.1fr)_minmax(0,1fr)_minmax(0,1.8fr)] @3xl:items-baseline @3xl:gap-x-4">
          <span className="truncate text-text" title={isLead ? undefined : agent.role}>
            {isLead ? "Build job lead" : agent.role}
            {agent.count > 1 && <span className="text-text-muted"> x{agent.count}</span>}
          </span>
          <span className="truncate text-[12px] text-text-muted">
            {isLead ? "Splits the work" : `${kindLabel(agent)}, ${canDo(agent).toLowerCase()}`}
          </span>
          <span className="truncate text-[12px] text-text-muted" title={router ? router.modelName : agent.model}>
            <span className="font-mono text-text-secondary">{router ? router.modelName : agent.model}</span>, {effort}{" "}
            effort
          </span>
        </span>
        {!note && <span aria-hidden="true" className="hidden w-28 shrink-0 @3xl:block" />}
        {note && (
          <span
            className={`flex shrink-0 items-center justify-end gap-1.5 text-[12px] @3xl:w-28 ${note.warn ? "text-warning" : "text-text-muted"}`}
          >
            {note.warn && <Icon name="alert" size={12} className="shrink-0" />}
            {note.text}
          </span>
        )}
      </span>
    </ExpandRow>
  );
}
