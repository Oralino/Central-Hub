import { useEffect, useId, useRef, useState } from "react";
import type { ChatContextInfo, ChatSpend, SpendTotals } from "../chats/api";
import { formatTokens, formatUsd } from "../lib/format";
import { useLoaded } from "../lib/useLoaded";
import { api as usageApi } from "../usage/client";
import { Badge, Button, Dialog, Icon, Meter, Menu, MenuItem } from "../ui";

const OPEN_KEY = "hub.disclosure.panel.context";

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

/** A share of the window as text: "<1%" for a part too small to round to a whole percent. */
function formatShare(tokens: number, of: number): string {
  if (of <= 0 || tokens <= 0) return "";
  const pct = (tokens / of) * 100;
  return pct < 0.5 ? "<1%" : `${Math.round(pct)}%`;
}

function BreakdownRow({ label, tokens, share }: { label: string; tokens: number; share?: string }) {
  return (
    <div className="flex items-baseline justify-between gap-2 text-[12px]">
      <span className="text-text-secondary">{label}</span>
      <span className="font-mono text-[11px] text-text-muted tabular-nums">
        {formatTokens(tokens)} tok{share ? ` · ${share}` : ""}
      </span>
    </div>
  );
}

/**
 * The parts of the window as Claude Code itself reported them (T-074): each with its tokens and
 * its share of the window, then the free space. Without a known window the shares are of what is
 * used, and there is no free space to show.
 */
function CategoryRows({ info }: { info: ChatContextInfo }) {
  const categories = info.categories ?? [];
  const known = info.windowTokens > 0;
  const used = categories.reduce((sum, c) => sum + c.tokens, 0);
  const free = Math.max(0, info.windowTokens - Math.max(info.usedTokens, used));
  return (
    <div className="flex flex-col gap-1.5">
      {categories.map((c) => (
        <BreakdownRow
          key={c.name}
          label={c.name}
          tokens={c.tokens}
          share={formatShare(c.tokens, known ? info.windowTokens : used)}
        />
      ))}
      {known && <BreakdownRow label="Free space" tokens={free} share={formatShare(free, info.windowTokens)} />}
    </div>
  );
}

/** Shared meter + token breakdown used in both the right-hand Context card and composer dialog. */
export function ChatContextBody({ info }: { info: ChatContextInfo }) {
  const known = info.windowTokens > 0;
  const pct = usagePct(info.usedTokens, info.windowTokens);
  const approx = info.exact ? "" : "~";
  // Until Claude Code reports its window there is no percentage: only the tokens used.
  const pctLabel = known ? `${approx}${Math.round(pct)}%` : `${approx}${formatTokens(info.usedTokens)}`;
  const usageLabel = known
    ? `${approx}${formatTokens(info.usedTokens)}/${formatTokens(info.windowTokens)} tok`
    : "tokens used";

  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex flex-col gap-1">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            <span className={`text-title tabular-nums ${known ? pctToneClass(pct) : "text-text"}`}>{pctLabel}</span>
            {!known ? null : pct >= 90 ? (
              <Badge tone="danger" icon="alert">
                Nearly full
              </Badge>
            ) : pct >= 75 ? (
              <Badge tone="warning" icon="alert">
                High
              </Badge>
            ) : null}
          </div>
          <span className="font-mono text-[11px] whitespace-nowrap text-text-muted tabular-nums">{usageLabel}</span>
        </div>
        <span className="truncate text-[11px] text-text-muted">
          {info.exact ? "Last turn" : "Estimated"} · {info.modelLabel}
        </span>
      </div>

      {known ? (
        <Meter
          value={info.usedTokens}
          max={info.windowTokens}
          warnAt={75}
          dangerAt={90}
          ariaLabel="Context window used"
        />
      ) : (
        <span className="text-[11px] text-text-muted">The window size is known after the first reply.</span>
      )}

      <div className="h-px bg-line" aria-hidden="true" />

      {info.categories && info.categories.length > 0 ? (
        <CategoryRows info={info} />
      ) : (
        <div className="flex flex-col gap-1.5">
          <BreakdownRow label="Messages" tokens={info.messagesTokens} />
          {info.systemTokens > 0 && <BreakdownRow label="Tools & system" tokens={info.systemTokens} />}
          {info.cachedTokens > 0 && <BreakdownRow label="Prompt cache hit" tokens={info.cachedTokens} />}
        </div>
      )}
      <BreakdownRow label="Handoff brief" tokens={info.handoffTokens} />

      {info.handoffFile && (
        <div className="flex min-w-0 items-center justify-between gap-2 pt-0.5">
          <Badge icon="file" mono title={info.handoffFile} className="max-w-full min-w-0 overflow-hidden">
            <span className="min-w-0 truncate">{info.handoffFile}</span>
          </Badge>
          <span className="shrink-0 text-[11px] text-text-muted">Used on reset</span>
        </div>
      )}
    </div>
  );
}

/** What the chat used in all (T-135), under the window's split: one line, plus the chat's own share and its
 * subagents' when it started any. Dollars show only when an API key paid. */
function WholeChat({ spend, className = "" }: { spend: ChatSpend; className?: string }) {
  const used = (t: SpendTotals) => t.inputTokens + t.outputTokens;
  const text = (tokens: number, usd: number) => `${formatTokens(tokens)} tok${usd > 0 ? ` · ${formatUsd(usd)}` : ""}`;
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

/** Remembers the owner's open/closed choice for the Context card (the key the old Disclosure row
 * used, so the choice carries over) and opens it by itself when `attention` turns true. */
function useOpen(attention: boolean): [boolean, () => void] {
  const [open, setOpen] = useState(() => {
    try {
      return localStorage.getItem(OPEN_KEY) === "1";
    } catch {
      return false;
    }
  });
  const was = useRef(attention);
  useEffect(() => {
    if (attention && !was.current) setOpen(true);
    was.current = attention;
  }, [attention]);
  const toggle = () =>
    setOpen((o) => {
      try {
        localStorage.setItem(OPEN_KEY, o ? "0" : "1");
      } catch {
        // Storage can be unavailable; the card still works for this session.
      }
      return !o;
    });
  return [open, toggle];
}

/** One part of the window: its name, tokens and the neutral ink of its dot and bar segment. */
interface Slice {
  key: string;
  label: string;
  tokens: number;
  ink: string;
}

/** The 5-hour and weekly plan limits (used share) of Claude Code, when it is signed in. */
function PlanLimits() {
  const [quotas] = useLoaded(() => usageApi.getProviderQuotas());
  if (quotas.status !== "ready") return null;
  const pool = quotas.value.find((q) => q.provider === "claudeCode" && q.status === "available")?.pools[0];
  if (!pool) return null;
  const limits = [
    { key: "5h", label: "5-hour", left: pool.fiveHourRemainingPct },
    { key: "week", label: "Week", left: pool.weeklyRemainingPct },
  ].filter((l): l is { key: string; label: string; left: number } => l.left !== null);
  if (limits.length === 0) return null;
  return (
    <div className="grid grid-cols-2 gap-3">
      {limits.map((l) => {
        const used = Math.round(100 - l.left);
        return <Meter key={l.key} label={l.label} value={used} max={100} ariaLabel={`${l.label} plan limit used`} />;
      })}
    </div>
  );
}

/**
 * The Context card of the chat's side panel (T-046, the one raised card since T-080). Closed it
 * shows only the share of the window used (the tokens used while the window is unknown) and one
 * thin neutral bar. Open, it adds the split of the window, its parts with shares and the free
 * space, the cache note, what the whole chat used, the plan limits and, behind a divider, Reset with handoff and a "more"
 * menu with Compact chat, View handoff and Refresh. Opens by itself once usage reaches 75%,
 * where Reset turns primary.
 */
export function ChatContextCard({
  info,
  spend,
  running,
  refreshing,
  resetting,
  compacting,
  readOnlyReason,
  onRefresh,
  onReset,
  onCompact,
  onViewHandoff,
}: ChatContextPanelState) {
  const pct = usagePct(info.usedTokens, info.windowTokens);
  const [open, toggle] = useOpen(pct >= 75);
  const busy = resetting || compacting;
  const approx = info.exact ? "" : "~";
  // 0 until the window is known: then there is no share to show, only the tokens used.
  const known = info.windowTokens > 0;
  const window = Math.max(1, info.windowTokens);
  // The parts Claude Code reported (T-074) when it did, else the hub's own two-part split.
  const inks = ["bg-text-muted", "bg-text-secondary", "bg-text-tertiary", "bg-line-strong", "bg-text"];
  const slices: Slice[] = (
    info.categories && info.categories.length > 0
      ? info.categories.map((c, i) => ({ key: c.name, label: c.name, tokens: c.tokens, ink: inks[i % inks.length] }))
      : [
          { key: "sys", label: "System and tools", tokens: info.systemTokens, ink: "bg-text-muted" },
          { key: "msg", label: "Messages", tokens: info.messagesTokens, ink: "bg-text-secondary" },
        ]
  ).filter((s) => s.tokens > 0);
  const sliceTotal = slices.reduce((sum, s) => sum + s.tokens, 0);
  const free = Math.max(0, info.windowTokens - Math.max(info.usedTokens, sliceTotal));
  const share = (t: number) => (known ? ` · ${((t / window) * 100).toFixed(1)}%` : "");
  const bodyId = useId();
  const resetTitle = running
    ? "Wait for the reply to finish"
    : readOnlyReason
      ? readOnlyReason
      : !info.canReset
        ? "Send a message first before resetting"
        : "Start a fresh session on this model seeded with the handoff";

  return (
    <section aria-label="Context" className="rounded-xl border border-line bg-surface-card p-4">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={bodyId}
        onClick={toggle}
        className="flex w-full cursor-pointer items-baseline gap-2 text-left"
      >
        <span className={`text-stat ${known ? pctToneClass(pct) : "text-text"}`}>
          {known ? `${approx}${Math.round(pct)}%` : `${approx}${formatTokens(info.usedTokens)}`}
        </span>
        <span className="min-w-0 flex-1 truncate text-[12px] text-text-muted">
          {known ? `of ${formatTokens(info.windowTokens)} tokens` : "tokens used"}
        </span>
        <Icon
          name="chev-r"
          size={12}
          className={`shrink-0 self-center text-text-muted transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
        />
      </button>
      {known && (
        <div className="mt-3.5" title={`${info.exact ? "Last turn" : "Estimated"} · ${info.modelLabel}`}>
          {open && slices.length > 0 ? (
            <div
              role="img"
              aria-label={`Context window used: ${Math.round(pct)}%`}
              className="flex h-1.5 gap-0.5 overflow-hidden rounded-full bg-surface-raised"
            >
              {slices.map((s) => (
                <div key={s.key} className={`h-full ${s.ink}`} style={{ width: `${(s.tokens / window) * 100}%` }} />
              ))}
            </div>
          ) : (
            <Meter
              value={info.usedTokens}
              max={info.windowTokens}
              warnAt={101}
              dangerAt={101}
              ariaLabel="Context window used"
            />
          )}
        </div>
      )}
      <div id={bodyId} hidden={!open}>
        {open && (
          <div className="mt-3.5 flex flex-col gap-3 border-t border-line pt-3.5 text-[12px] text-text-muted">
            <div className="flex items-center gap-2">
              <span className="tabular-nums">
                {approx}
                {formatTokens(info.usedTokens)}
                {known ? ` of ${formatTokens(info.windowTokens)} tokens` : " tokens used"}
              </span>
              {pct >= 90 ? (
                <Badge tone="danger" icon="alert">
                  Nearly full
                </Badge>
              ) : pct >= 75 ? (
                <Badge tone="warning" icon="alert">
                  High
                </Badge>
              ) : null}
            </div>
            <ul className="flex flex-col gap-1.5 text-text-secondary">
              {slices.map((s) => (
                <li key={s.key} className="flex items-center gap-2">
                  <span aria-hidden="true" className={`size-2 shrink-0 rounded-full ${s.ink}`} />
                  {s.label}
                  <span className="ml-auto font-mono text-[11px] text-text-muted tabular-nums">
                    {formatTokens(s.tokens)}
                    {share(s.tokens)}
                  </span>
                </li>
              ))}
              {known && (
                <li className="flex items-center gap-2 text-text-muted">
                  <span
                    aria-hidden="true"
                    className="size-2 shrink-0 rounded-full bg-surface-raised ring-1 ring-line-strong ring-inset"
                  />
                  Free space
                  <span className="ml-auto font-mono text-[11px] tabular-nums">
                    {formatTokens(free)}
                    {share(free)}
                  </span>
                </li>
              )}
            </ul>
            {info.cachedTokens > 0 && (
              <p className="text-[11px]">{formatTokens(info.cachedTokens)} tokens came from the prompt cache.</p>
            )}
            {spend && <WholeChat spend={spend} className="border-t border-line pt-3.5" />}
            <PlanLimits />
            <div className="flex gap-1.5 border-t border-line pt-3.5">
              <Button
                size="sm"
                variant={pct >= 75 ? "primary" : "secondary"}
                icon="refresh"
                busy={busy}
                disabled={running || busy || !!readOnlyReason || !info.canReset}
                title={resetTitle}
                className="flex-1 justify-center"
                onClick={onReset}
              >
                {resetting ? "Resetting…" : compacting ? "Compacting chat…" : "Reset with handoff"}
              </Button>
              <Menu
                label="Context actions"
                placement="bottom-end"
                width={184}
                trigger={(props) => (
                  <Button {...props} variant="ghost" size="sm" iconOnly icon="more" aria-label="More context actions" />
                )}
              >
                {info.canCompact && !readOnlyReason && (
                  <MenuItem icon="collapse" disabled={running || busy} onSelect={onCompact}>
                    Compact chat
                  </MenuItem>
                )}
                <MenuItem icon="file" disabled={!info.handoffText} onSelect={onViewHandoff}>
                  View handoff
                </MenuItem>
                <MenuItem icon="refresh" disabled={refreshing} onSelect={onRefresh}>
                  {refreshing ? "Refreshing…" : "Refresh"}
                </MenuItem>
              </Menu>
            </div>
          </div>
        )}
      </div>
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
          <ChatContextBody info={info} />
          {spend && <WholeChat spend={spend} className="border-t border-line pt-2.5" />}
        </div>
      </div>
    </Dialog>
  );
}
