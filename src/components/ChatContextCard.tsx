import { useState } from "react";
import type { ChatContextInfo, ChatSpend, SpendTotals } from "../chats/api";
import { formatTokens, formatUsd } from "../lib/format";
import { Badge, Button, Dialog, Icon, Menu, MenuItem } from "../ui";
import { contextParts, shareText } from "./contextParts";

/** Its own key: the old card's "closed" hid more than this one does. */
const OPEN_KEY = "hub.overview.context";

export interface ChatContextPanelState {
  info: ChatContextInfo;
  /** What the whole chat used, subagents included; null until read. */
  spend: ChatSpend | null;
  running: boolean;
  refreshing: boolean;
  resetting: boolean;
  compacting: boolean;
  /** Non-null when the chat is read-only (for example its worktree was removed, T-101). */
  readOnlyReason?: string | null;
  onRefresh: () => void;
  onReset: () => void;
  onCompact: () => void;
  onViewHandoff: () => void;
}

function usagePct(used: number, max: number): number {
  return max > 0 ? Math.min(100, (used / max) * 100) : 0;
}

function pctToneClass(pct: number): string {
  if (pct >= 90) return "text-danger";
  if (pct >= 75) return "text-warning";
  return "text-text";
}

/**
 * How full the window is and what fills it: the share, the tokens left, one stacked bar and the list of
 * its parts. Pointing at a part, on the bar or in the list, dims the others. Used by the Context card
 * and by the composer's dialog. The parts are the ones Claude Code reports (T-074), grouped.
 */
function ContextUse({ info, details }: { info: ChatContextInfo; details: boolean }) {
  const [hot, setHot] = useState<string | null>(null);
  const known = info.windowTokens > 0;
  const pct = usagePct(info.usedTokens, info.windowTokens);
  const approx = info.exact ? "" : "~";
  const parts = contextParts(info);
  // The share, the tokens left and the bar are all of the window; the parts can add up to a little more or
  // less than the total, because Claude Code reports them apart from it.
  const of = known ? info.windowTokens : parts.reduce((sum, p) => sum + p.tokens, 0);
  const dim = (id: string) => `transition-opacity duration-[120ms] ${hot && hot !== id ? "opacity-30" : ""}`;
  return (
    <>
      <div className="flex items-baseline gap-1.5">
        <span className={`text-stat ${known ? pctToneClass(pct) : "text-text"}`}>
          {known ? `${approx}${Math.round(pct)}%` : `${approx}${formatTokens(info.usedTokens)}`}
        </span>
        <span className="text-[12px] text-text-muted">{known ? "used" : "tokens used"}</span>
        {pct >= 90 ? (
          <Badge tone="danger" icon="alert">
            {pct >= 100 ? "Full" : "Nearly full"}
          </Badge>
        ) : pct >= 75 ? (
          <Badge tone="warning" icon="alert">
            High
          </Badge>
        ) : null}
        {known && (
          <span className="ml-auto truncate text-[12px] text-text-muted tabular-nums">
            {formatTokens(Math.max(0, info.windowTokens - info.usedTokens))} tok left
          </span>
        )}
      </div>
      {!known && <p className="text-[12px] text-text-muted">The window size is known after the first reply.</p>}
      {parts.length > 0 && (
        <div
          role="img"
          aria-label={
            known
              ? `Context window used: ${Math.round(pct)}%`
              : `What fills the context: ${parts.map((p) => p.label).join(", ")}`
          }
          className="flex h-3 gap-0.5 overflow-hidden rounded-sm bg-surface-raised"
        >
          {parts.map((p) => (
            <span
              key={p.id}
              onPointerEnter={() => setHot(p.id)}
              onPointerLeave={() => setHot(null)}
              className={`h-full min-w-0.5 ${p.ink} ${dim(p.id)}`}
              style={{ width: `${(p.tokens / of) * 100}%` }}
            />
          ))}
        </div>
      )}
      {details && (
        <ul className="flex flex-col gap-1.5 text-[12px]">
          {[...parts]
            .sort((a, b) => b.tokens - a.tokens)
            .map((p) => (
              <li
                key={p.id}
                onPointerEnter={() => setHot(p.id)}
                onPointerLeave={() => setHot(null)}
                className={`flex items-center gap-2 ${dim(p.id)}`}
              >
                <span aria-hidden="true" className={`size-2 shrink-0 rounded-xs ${p.ink}`} />
                <span className="min-w-0 flex-1 truncate text-text-secondary">{p.label}</span>
                <span className="font-mono text-[11px] text-text-muted tabular-nums">{formatTokens(p.tokens)}</span>
                <span className="w-9 text-right font-mono text-[11px] text-text-muted tabular-nums">
                  {shareText(p.tokens, of)}
                </span>
              </li>
            ))}
        </ul>
      )}
    </>
  );
}

/** What the composer's dialog adds to the card's figures: the handoff brief a reset would use. */
function HandoffLine({ info }: { info: ChatContextInfo }) {
  return (
    <div className="flex min-w-0 items-center justify-between gap-2 border-t border-line pt-2.5 text-[12px]">
      <span className="shrink-0 text-text-secondary">Handoff brief</span>
      {info.handoffFile && (
        <Badge icon="file" mono title={info.handoffFile} className="max-w-full min-w-0 overflow-hidden">
          <span className="min-w-0 truncate">{info.handoffFile}</span>
        </Badge>
      )}
      <span className="shrink-0 font-mono text-[11px] text-text-muted tabular-nums">
        {formatTokens(info.handoffTokens)} tok
      </span>
    </div>
  );
}

/** What the chat used in all (T-135), under the window's split: one line, plus the chat's own share and its
 * subagents' when it started any. Dollars show only when an API key paid. */
export function WholeChat({ spend, className = "" }: { spend: ChatSpend; className?: string }) {
  const used = (t: SpendTotals) => t.inputTokens + t.outputTokens;
  const text = (tokens: number, usd: number) => `${formatTokens(tokens)} tok${usd > 0 ? ` (${formatUsd(usd)})` : ""}`;
  const { main, subagents, subagentCount } = spend;
  const total = used(main) + used(subagents);
  const cached = main.cachedTokens + subagents.cachedTokens;
  if (total + cached === 0) return null;
  const rows =
    subagentCount > 0
      ? [
          { label: "This chat", part: main },
          { label: subagentCount === 1 ? "1 subagent" : `${subagentCount} subagents`, part: subagents },
        ]
      : [];
  return (
    <div className={`flex flex-col gap-1.5 text-[12px] text-text-secondary ${className}`}>
      <div className="flex items-center justify-between gap-2 text-text">
        Whole chat
        <span className="font-mono text-[11px] tabular-nums">{text(total, main.costUsd + subagents.costUsd)}</span>
      </div>
      {rows.map((r) => (
        <div key={r.label} className="flex items-center justify-between gap-2">
          {r.label}
          <span className="font-mono text-[11px] text-text-muted tabular-nums">
            {text(used(r.part), r.part.costUsd)}
          </span>
        </div>
      ))}
      <p className="text-[11px] text-text-muted">
        New input and output.{cached > 0 && ` ${formatTokens(cached)} more came from the cache.`}
      </p>
    </div>
  );
}

/**
 * The Context card's inner body: usage share, stacked bar, parts list and actions (Compact, Reset,
 * More menu). Shared by `ChatContextCard` in Overview and by `PanelStatus`'s Context popover.
 */
export function ChatContextBody({
  info,
  running,
  refreshing,
  resetting,
  compacting,
  readOnlyReason,
  onRefresh,
  onReset,
  onCompact,
  onViewHandoff,
  details,
}: ChatContextPanelState & { details: boolean }) {
  const pct = usagePct(info.usedTokens, info.windowTokens);
  const busy = resetting || compacting;
  const canCompact = info.canCompact && !readOnlyReason;
  const main = pct >= 75 ? "primary" : "secondary";
  const resetTitle = running
    ? "Wait for the reply to finish"
    : readOnlyReason
      ? readOnlyReason
      : !info.canReset
        ? "Send a message first before resetting"
        : "Start a fresh session on this model seeded with the handoff";
  return (
    <div className="flex flex-col gap-3">
      <ContextUse info={info} details={details} />
      <div className="flex flex-wrap items-center gap-1">
        {canCompact && (
          <Button
            size="sm"
            variant={main}
            icon="collapse"
            busy={compacting}
            disabled={running || busy}
            title={running ? "Wait for the reply to finish" : "Replace the older messages with a summary"}
            onClick={onCompact}
          >
            {compacting ? "Compacting…" : "Compact chat"}
          </Button>
        )}
        <Button
          size="sm"
          variant={canCompact ? "ghost" : main}
          busy={resetting}
          disabled={running || busy || !!readOnlyReason || !info.canReset}
          title={resetTitle}
          onClick={onReset}
        >
          {resetting ? "Resetting…" : "Reset with handoff"}
        </Button>
        <span className="-mr-1.75 ml-auto">
          <Menu
            label="Context actions"
            placement="bottom-end"
            width={184}
            trigger={(props) => (
              <Button {...props} variant="ghost" size="sm" iconOnly icon="more" aria-label="More context actions" />
            )}
          >
            <MenuItem icon="file" disabled={!info.handoffText} onSelect={onViewHandoff}>
              View handoff
            </MenuItem>
            <MenuItem icon="refresh" disabled={refreshing} onSelect={onRefresh}>
              {refreshing ? "Refreshing…" : "Refresh"}
            </MenuItem>
          </Menu>
        </span>
      </div>
    </div>
  );
}

/**
 * The Context card at the top of the side panel's Overview (T-046, T-151): how full the window is, what
 * fills it, and the two ways to make room. The title folds the list of parts. Compact is the main
 * action from 75%; a chat that can't be compacted offers Reset instead. What the whole chat used and
 * the plan limits are in Setup.
 */
export function ChatContextCard(props: ChatContextPanelState) {
  const [open, setOpen] = useState(() => {
    try {
      return localStorage.getItem(OPEN_KEY) !== "0";
    } catch {
      return true;
    }
  });
  const toggle = () => {
    setOpen(!open);
    try {
      localStorage.setItem(OPEN_KEY, open ? "0" : "1");
    } catch {
      // Storage can be unavailable; the card still works for this session.
    }
  };
  return (
    <section aria-label="Context" className="flex flex-col gap-3 rounded-lg border border-line px-3.5 pb-3.5">
      <h3 className="-mb-2 flex">
        <button
          type="button"
          aria-expanded={open}
          onClick={toggle}
          title={open ? "Hide what fills the context" : "Show what fills the context"}
          className="flex min-h-10 min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-md text-left text-text-secondary outline-none hover:text-text focus-visible:shadow-focus"
        >
          <span className="flex-1">Context</span>
          <span className="min-w-0 truncate text-[12px] font-normal text-text-muted">{props.info.modelLabel}</span>
          <Icon
            name="chev-r"
            size={12}
            className={`shrink-0 text-text-muted transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
          />
        </button>
      </h3>
      <ChatContextBody {...props} details={open} />
    </section>
  );
}

/** Dialog opened by the composer `%` pill so narrow (<1200px) windows have the same controls. */
export function ChatContextDialog({
  open,
  onClose,
  state,
}: {
  open: boolean;
  onClose: () => void;
  state: ChatContextPanelState | null;
}) {
  if (!state) return null;
  const {
    info,
    spend,
    running,
    resetting,
    compacting,
    readOnlyReason,
    onRefresh,
    onReset,
    onCompact,
    onViewHandoff,
    refreshing,
  } = state;
  const pct = usagePct(info.usedTokens, info.windowTokens);
  const busy = resetting || compacting;

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Chat context"
      description={info.modelLabel}
      size="md"
      footer={
        <>
          <Button variant="ghost" size="sm" className="mr-auto" onClick={onClose}>
            Close
          </Button>
          <Button
            variant="ghost"
            size="sm"
            icon="file"
            disabled={!info.handoffText}
            onClick={() => {
              onClose();
              onViewHandoff();
            }}
          >
            View handoff
          </Button>
          {info.canCompact && !readOnlyReason && (
            <Button
              variant="secondary"
              size="sm"
              icon="collapse"
              busy={compacting}
              disabled={running || busy}
              onClick={() => {
                onClose();
                onCompact();
              }}
            >
              Compact chat
            </Button>
          )}
          <Button
            variant={pct >= 75 ? "primary" : "secondary"}
            size="sm"
            icon="refresh"
            busy={resetting}
            disabled={running || busy || !!readOnlyReason || !info.canReset}
            title={readOnlyReason ?? undefined}
            onClick={() => {
              onClose();
              onReset();
            }}
          >
            Reset with handoff
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-end">
          <Button
            variant="ghost"
            size="sm"
            icon="refresh"
            busy={refreshing}
            disabled={refreshing}
            aria-label="Refresh context"
            onClick={onRefresh}
          >
            Refresh
          </Button>
        </div>
        <div className="flex flex-col gap-2.5">
          <ContextUse info={info} details />
          <HandoffLine info={info} />
          {spend && <WholeChat spend={spend} className="border-t border-line pt-2.5" />}
        </div>
      </div>
    </Dialog>
  );
}
