import type { ChatContextInfo } from "../chats/api";
import { formatTokens } from "../lib/format";
import { Badge, Button, Dialog, Disclosure, Meter, Menu, MenuItem } from "../ui";

export interface ChatContextPanelState {
  info: ChatContextInfo;
  running: boolean;
  refreshing: boolean;
  resetting: boolean;
  compacting: boolean;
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

function BreakdownRow({ label, tokens }: { label: string; tokens: number }) {
  return (
    <div className="flex items-baseline justify-between gap-2 text-[12px]">
      <span className="text-text-secondary">{label}</span>
      <span className="font-mono text-[11px] text-text-muted tabular-nums">{formatTokens(tokens)} tok</span>
    </div>
  );
}

/** Shared meter + token breakdown used in both the right-hand Context card and composer dialog. */
export function ChatContextBody({ info }: { info: ChatContextInfo }) {
  const pct = usagePct(info.usedTokens, info.windowTokens);
  const pctLabel = `${info.exact ? "" : "~"}${Math.round(pct)}%`;
  const usageLabel = `${info.exact ? "" : "~"}${formatTokens(info.usedTokens)}/${formatTokens(info.windowTokens)} tok`;

  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex flex-col gap-1">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            <span className={`text-title tabular-nums ${pctToneClass(pct)}`}>{pctLabel}</span>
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
          <span className="font-mono text-[11px] whitespace-nowrap text-text-muted tabular-nums">{usageLabel}</span>
        </div>
        <span className="truncate text-[11px] text-text-muted">
          {info.exact ? "Last turn" : "Estimated"} · {info.modelLabel}
        </span>
      </div>

      <Meter
        value={info.usedTokens}
        max={info.windowTokens}
        warnAt={75}
        dangerAt={90}
        ariaLabel="Context window used"
      />

      <div className="h-px bg-line" aria-hidden="true" />

      <div className="flex flex-col gap-1.5">
        <BreakdownRow label="Messages" tokens={info.messagesTokens} />
        {info.systemTokens > 0 && <BreakdownRow label="Tools & system" tokens={info.systemTokens} />}
        {info.cachedTokens > 0 && <BreakdownRow label="Prompt cache hit" tokens={info.cachedTokens} />}
        <BreakdownRow label="Handoff brief" tokens={info.handoffTokens} />
      </div>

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

/** The 16px ring on the closed Context row: the share of the window used, in text ink, warning
 * from 75% and danger from 90% (the same steps as the percentage beside it). */
function MiniRing({ pct }: { pct: number }) {
  const r = 6;
  const c = 2 * Math.PI * r;
  const tone = pct >= 90 ? "stroke-danger" : pct >= 75 ? "stroke-warning" : "stroke-text-secondary";
  return (
    <svg width={16} height={16} viewBox="0 0 16 16" className="-rotate-90" aria-hidden="true">
      <circle cx={8} cy={8} r={r} fill="none" strokeWidth={2.5} className="stroke-surface-raised" />
      <circle
        cx={8}
        cy={8}
        r={r}
        fill="none"
        strokeWidth={2.5}
        strokeDasharray={`${(c * Math.min(100, pct)) / 100} ${c}`}
        className={tone}
      />
    </svg>
  );
}

/** The open Context row's short body (owner mockup, T-053): tokens used of the window, the
 * meter and a one-line breakdown. The composer's dialog keeps the full ChatContextBody. */
function PanelContextBody({ info }: { info: ChatContextInfo }) {
  const approx = info.exact ? "" : "~";
  // Mockup order: System, Tools, Messages. The hub reads one figure for everything that isn't a
  // message (system prompt and tools together), so System and Tools share one entry.
  const parts = [
    info.systemTokens > 0 && `System and tools ${formatTokens(info.systemTokens)}`,
    `Messages ${formatTokens(info.messagesTokens)}`,
  ].filter(Boolean);
  return (
    <>
      <span className="text-[12px] text-text-muted tabular-nums">
        {approx}
        {formatTokens(info.usedTokens)} / {formatTokens(info.windowTokens)} tokens
      </span>
      <Meter
        value={info.usedTokens}
        max={info.windowTokens}
        warnAt={75}
        dangerAt={90}
        ariaLabel="Context window used"
      />
      <span
        className="text-[12px] text-text-muted tabular-nums"
        title={`${info.exact ? "Last turn" : "Estimated"} · ${info.modelLabel}`}
      >
        {parts.join(" · ")}
      </span>
    </>
  );
}

/**
 * Right-hand Context panel row for an open chat (T-046, a Disclosure row since T-053): closed it
 * shows the share of the window used; open, the live meter, breakdown, detected `HANDOFF.md`,
 * Reset with handoff, and a "more" menu with Compact chat, View handoff and Refresh. Opens by
 * itself once usage reaches 75%, where Reset turns primary.
 */
export function ChatContextCard({
  info,
  running,
  refreshing,
  resetting,
  compacting,
  onRefresh,
  onReset,
  onCompact,
  onViewHandoff,
}: ChatContextPanelState) {
  const pct = usagePct(info.usedTokens, info.windowTokens);
  const busy = resetting || compacting;
  const resetTitle = running
    ? "Wait for the reply to finish"
    : !info.canReset
      ? "Send a message first before resetting"
      : "Start a fresh session on this model seeded with the handoff";

  return (
    <Disclosure
      id="panel.context"
      title="Context"
      lead={<MiniRing pct={pct} />}
      summary={<span className={pctToneClass(pct)}>{Math.round(pct)}%</span>}
      attention={pct >= 75}
    >
      <PanelContextBody info={info} />

      <div className="mt-1 flex gap-1.5">
        <Button
          size="sm"
          variant={pct >= 75 ? "primary" : "secondary"}
          icon="refresh"
          busy={resetting || compacting}
          disabled={running || busy || !info.canReset}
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
          {info.canCompact && (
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
    </Disclosure>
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
  const { info, running, resetting, compacting, onRefresh, onReset, onCompact, onViewHandoff, refreshing } = state;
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
          {info.canCompact && (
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
            disabled={running || busy || !info.canReset}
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
        <ChatContextBody info={info} />
      </div>
    </Dialog>
  );
}
