import { useEffect, useId, useRef, useState } from "react";
import type { ChatContextInfo, ChatRef } from "../chats/api";
import { api } from "../chats/client";
import { formatTokens } from "../lib/format";
import { useLoaded } from "../lib/useLoaded";
import { api as usageApi } from "../usage/client";
import { useChatPanelData } from "./useChatPanelData";
import { Badge, Button, Dialog, Icon, Meter, Menu, MenuItem, toProvider } from "../ui";

const OPEN_KEY = "hub.disclosure.panel.context";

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

/** One part of the window: its name, tokens and the chart colour of its dot and bar segment. */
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
  // The quota command names providers in snake case ("claude_code"), so compare normalised ids.
  const pool = quotas.value.find((q) => toProvider(q.provider) === "claudeCode" && q.status === "available")?.pools[0];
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

/** What the window's parts are coloured with when the Context is open: the chart series tokens,
 * in order, since each part is a series of the same whole (DESIGN.md "Charts"), then two greys so
 * a seventh or eighth part never repeats a colour. Claude Code reports up to seven parts. */
const SERIES = [
  "bg-chart-1",
  "bg-chart-2",
  "bg-chart-3",
  "bg-chart-4",
  "bg-chart-5",
  "bg-chart-6",
  "bg-text-secondary",
  "bg-text-muted",
];

/** The folder's instruction files as small mono badges; a missing one is struck through. */
function InstructionFiles({ files }: { files: { name: string; found: boolean }[] }) {
  if (files.length === 0) return null;
  return (
    <ul className="flex flex-wrap gap-1.5" aria-label="Instruction files">
      {files.map((f) => (
        <li key={f.name}>
          <Badge
            mono
            title={f.found ? "Found in this folder" : "Not in this folder"}
            className={f.found ? "" : "bg-transparent text-text-muted line-through ring-1 ring-line ring-inset"}
          >
            {f.name}
            <span className="sr-only">{f.found ? ", found" : ", not found"}</span>
          </Badge>
        </li>
      ))}
    </ul>
  );
}

/**
 * Where the chat runs, inside the Context (T-122, was the Environment row of T-083). Closed: the
 * folder path with its branch, and the instruction files under it. Open: the same facts as
 * labelled lines under an "Environment" label. Renders nothing for a chat with no folder.
 */
function ContextEnvironment({ chat, open }: { chat: ChatRef; open: boolean }) {
  const env = useChatPanelData(chat, api.getChatEnvironment);
  if (!env || !env.folder) return null;
  const branch = env.isRepo && env.branch ? env.branch : null;
  const gone = !env.folderExists && (
    <p className="flex items-center gap-2 text-[12px] text-warning">
      <Icon name="alert" size={14} className="shrink-0" />
      This folder is no longer on disk.
    </p>
  );
  if (!open) {
    return (
      <div className="flex flex-col gap-2 border-t border-line pt-3">
        <div className="flex min-w-0 items-center gap-2 text-[12px]">
          <Icon name="folder" size={13} className="shrink-0 text-text-muted" />
          <span className="min-w-0 flex-1 truncate font-mono text-text-secondary" title={env.folder}>
            {env.folder}
          </span>
          {branch && (
            <Badge mono icon="branch" title={branch} className="max-w-[45%] min-w-0 shrink-0 overflow-hidden">
              <span className="min-w-0 truncate">{branch}</span>
            </Badge>
          )}
        </div>
        <InstructionFiles files={env.instructions} />
        {gone}
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-2 border-t border-line pt-3 text-[12px]">
      <span className="text-label text-text-tertiary">Environment</span>
      <div className="flex items-baseline justify-between gap-3">
        <span className="shrink-0 text-text-muted">Folder</span>
        <span className="min-w-0 truncate font-mono text-text-secondary" title={env.folder}>
          {env.folder}
        </span>
      </div>
      <div className="flex items-baseline justify-between gap-3">
        <span className="shrink-0 text-text-muted">Branch</span>
        <span className="min-w-0 truncate font-mono text-text-secondary" title={branch ?? undefined}>
          {branch ?? (env.folderExists ? "Not a git repository" : "Unknown")}
        </span>
      </div>
      {env.instructions.length > 0 && (
        <div className="flex items-start justify-between gap-3">
          <span className="shrink-0 pt-0.5 text-text-muted">Instructions</span>
          <InstructionFiles files={env.instructions} />
        </div>
      )}
      {gone}
    </div>
  );
}

/**
 * The Context of the chat's side panel (T-046; redesigned in T-122). It leads the panel: an
 * uppercase "Context" label with a status word and a chevron, then the share of the window used
 * as a large number (the tokens used while the window is unknown) over a thin bar. Closed, the
 * bar is one colour, amber from 75% and red from 90%, and the folder, branch and instruction
 * files sit under it. Open, the bar splits into the parts that fill the window, each in its own
 * chart colour, listed with tokens and share, then the cache note, the plan limits and the full
 * Environment. Reset with handoff and a "more" menu (Compact chat, View handoff, Refresh) end it
 * either way. Opens by itself once usage reaches 75%, where Reset turns primary.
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
  chat,
}: ChatContextPanelState & { chat?: ChatRef }) {
  const pct = usagePct(info.usedTokens, info.windowTokens);
  const [open, toggle] = useOpen(pct >= 75);
  const busy = resetting || compacting;
  const approx = info.exact ? "" : "~";
  // 0 until the window is known: then there is no share to show, only the tokens used.
  const known = info.windowTokens > 0;
  const window = Math.max(1, info.windowTokens);
  // The parts Claude Code reported (T-074) when it did, else the hub's own two-part split.
  const slices: Slice[] = (
    info.categories && info.categories.length > 0
      ? info.categories.map((c, i) => ({
          key: c.name,
          label: c.name,
          tokens: c.tokens,
          ink: SERIES[i % SERIES.length],
        }))
      : [
          { key: "sys", label: "System and tools", tokens: info.systemTokens, ink: SERIES[1] },
          { key: "msg", label: "Messages", tokens: info.messagesTokens, ink: SERIES[0] },
        ]
  ).filter((s) => s.tokens > 0);
  const sliceTotal = slices.reduce((sum, s) => sum + s.tokens, 0);
  const free = Math.max(0, info.windowTokens - Math.max(info.usedTokens, sliceTotal));
  const share = (t: number) => (known ? formatShare(t, window) : "");
  const bodyId = useId();
  const resetTitle = running
    ? "Wait for the reply to finish"
    : !info.canReset
      ? "Send a message first before resetting"
      : "Start a fresh session on this model seeded with the handoff";
  const status = !known ? null : pct >= 90 ? (
    <Badge tone="danger" icon="alert">
      Almost full
    </Badge>
  ) : pct >= 75 ? (
    <Badge tone="warning" icon="alert">
      Getting full
    </Badge>
  ) : (
    <Badge>Plenty of room</Badge>
  );

  return (
    <section aria-label="Context" className="flex flex-col gap-3">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={bodyId}
        onClick={toggle}
        className="-mx-1 flex cursor-pointer items-center gap-2 rounded-md px-1 text-left outline-none focus-visible:shadow-focus"
      >
        <span className="flex-1 text-label text-text-tertiary">Context</span>
        {status}
        <Icon
          name="chev-r"
          size={12}
          className={`shrink-0 text-text-muted transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
        />
      </button>
      <div
        className="flex items-end justify-between gap-3"
        title={`${info.exact ? "Last turn" : "Estimated"} · ${info.modelLabel}`}
      >
        <span
          className={`text-[40px] leading-none font-light tracking-tight tabular-nums ${known ? pctToneClass(pct) : "text-text"}`}
        >
          {known ? (
            <>
              {approx}
              {Math.round(pct)}
              <span className="ml-0.5 text-[20px] text-text-tertiary">%</span>
            </>
          ) : (
            `${approx}${formatTokens(info.usedTokens)}`
          )}
        </span>
        <span className="pb-1 font-mono text-[12px] whitespace-nowrap text-text-muted tabular-nums">
          {known ? `${approx}${formatTokens(info.usedTokens)} of ${formatTokens(info.windowTokens)}` : "tokens used"}
        </span>
      </div>
      {known ? (
        open && slices.length > 0 ? (
          <div
            role="img"
            aria-label={`Context window used: ${Math.round(pct)}%, split into ${slices.length} parts`}
            className="flex h-2 gap-0.5 overflow-hidden rounded-full bg-surface-raised"
          >
            {slices.map((s) => (
              <div key={s.key} className={`h-full ${s.ink}`} style={{ width: `${(s.tokens / window) * 100}%` }} />
            ))}
          </div>
        ) : (
          <Meter
            value={info.usedTokens}
            max={info.windowTokens}
            warnAt={75}
            dangerAt={90}
            ariaLabel="Context window used"
          />
        )
      ) : (
        <span className="text-[11px] text-text-muted">The window size is known after the first reply.</span>
      )}
      <div id={bodyId} hidden={!open}>
        {open && (
          <div className="flex flex-col gap-3 text-[12px] text-text-muted">
            <ul className="flex flex-col gap-1.5 text-text-secondary" aria-label="What fills the window">
              {slices.map((s) => (
                <li key={s.key} className="flex items-center gap-2">
                  <span aria-hidden="true" className={`size-2.5 shrink-0 rounded-xs ${s.ink}`} />
                  <span className="min-w-0 flex-1 truncate">{s.label}</span>
                  <span className="font-mono text-[11px] text-text-secondary tabular-nums">
                    {formatTokens(s.tokens)}
                  </span>
                  <span className="w-9 text-right font-mono text-[11px] text-text-muted tabular-nums">
                    {share(s.tokens)}
                  </span>
                </li>
              ))}
              {known && (
                <li className="flex items-center gap-2 text-text-muted">
                  <span
                    aria-hidden="true"
                    className="size-2.5 shrink-0 rounded-xs bg-surface-raised ring-1 ring-line-strong ring-inset"
                  />
                  <span className="min-w-0 flex-1">Free space</span>
                  <span className="font-mono text-[11px] tabular-nums">{formatTokens(free)}</span>
                  <span className="w-9 text-right font-mono text-[11px] tabular-nums">{share(free)}</span>
                </li>
              )}
            </ul>
            {info.cachedTokens > 0 && (
              <p className="text-[11px]">{formatTokens(info.cachedTokens)} tokens came from the prompt cache.</p>
            )}
            <PlanLimits />
          </div>
        )}
      </div>
      {pct >= 75 && (
        <p className="text-[12px] text-text-secondary">
          {pct >= 90 ? "The agent will start forgetting early messages soon." : "Over three quarters full."} A handoff
          starts a fresh chat with a summary of this one.
        </p>
      )}
      {chat && <ContextEnvironment chat={chat} open={open} />}
      <div className="flex gap-1.5">
        <Button
          size="sm"
          variant={pct >= 75 ? "primary" : "secondary"}
          icon="refresh"
          busy={busy}
          disabled={running || busy || !info.canReset}
          title={resetTitle}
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
