// The open chat's own totals (T-072, combined with T-080/T-083 rows): tokens, cost, time, tokens
// per turn, memory, the models it ran and what its subagents used, as one LedgerRow of Overview's Setup.
import { memo, useEffect, useMemo, useState } from "react";
import { api } from "../chats/client";
import { useLiveChat, type LiveItem } from "../chats/liveRuns";
import { chatKey, type ChatSpend, type ChatStats, type ChatSummary } from "../chats/api";
import { formatMb, formatTokens, formatUsd } from "../lib/format";
import { formatDuration } from "../lib/time";
import { chatRam, useRamNow } from "../ram/useRam";
import { parseRouterModel } from "../providers/display";
import { LedgerRow, ProviderMark, providerName, toProvider } from "../ui";
import { WholeChat } from "./ChatContextCard";

/** The peak RAM the chat's last finished reply reported, scanning back without copying. */
function lastPeakMb(items: LiveItem[]): number | undefined {
  for (let i = items.length - 1; i >= 0; i--) {
    const it = items[i];
    if (it.kind === "worked") return it.peakMb;
  }
  return undefined;
}

/**
 * Subscribes to the live chat (which changes on every streamed delta) and hands the row only
 * what it shows, so the row itself re-renders when a reply starts or ends, not per token. Keyed
 * by chat, so switching chats never shows the previous chat's totals.
 */
export function ChatTotals({ chat, spend }: { chat: ChatSummary; spend: ChatSpend | null }) {
  const live = useLiveChat(chat);
  const { doneCount } = live;
  // A "worked" line is added when a reply ends, so the scan only reruns then.
  const peak = useMemo(() => lastPeakMb(live.items), [doneCount]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <ChatTotalsRow
      key={chatKey(chat)}
      chat={chat}
      spend={spend}
      running={live.run !== null}
      runId={live.run?.id ?? ""}
      lastPeakMb={peak}
      tick={doneCount}
    />
  );
}

// ---- This chat ------------------------------------------------------------------------

const BILLING_LABEL = { plan: "plan", api: "API", quota: "quota", local: "local" } as const;

const ChatTotalsRow = memo(function ChatTotalsRow({
  chat,
  spend,
  running,
  runId,
  lastPeakMb,
  tick,
}: {
  chat: ChatSummary;
  spend: ChatSpend | null;
  running: boolean;
  runId: string;
  lastPeakMb: number | undefined;
  tick: number;
}) {
  const [stats, setStats] = useState<ChatStats | null>(null);
  const [poll, setPoll] = useState(0);
  // A Claude Code session file grows while the reply runs: re-read it every 10 s.
  useEffect(() => {
    if (!running) return;
    const t = setInterval(() => setPoll((n) => n + 1), 10_000);
    return () => clearInterval(t);
  }, [running]);
  // A chat the hub just started has no totals until its first reply ends. `chat.isNew` stays set for
  // the rest of that session, so the first finished reply (tick > 0) is what ends the wait.
  const waitingForNew = chat.isNew === true && tick === 0;
  useEffect(() => {
    if (waitingForNew) {
      setStats(null);
      return;
    }
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    // A chat the hub just started can reach the chat list a moment after its first reply ends, and
    // the first read then fails ("no longer in the list"): retry briefly rather than stay empty.
    const load = (retriesLeft: number) => {
      api
        .getChatStats(chat.tool, chat.id)
        .then((s) => alive && setStats(s))
        .catch(() => {
          if (!alive) return;
          if (retriesLeft > 0) timer = setTimeout(() => load(retriesLeft - 1), 1000);
          else setStats(null);
        });
    };
    load(chat.isNew ? 6 : 0);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [waitingForNew, chat.tool, chat.id, chat.isNew, tick, running, poll]);
  const ramNow = useRamNow();
  const ram = running ? chatRam(ramNow, runId) : undefined;
  const peakMb = ram?.peakMb ?? lastPeakMb;

  if (!stats) {
    return (
      <LedgerRow icon="usage" label="This chat" value={waitingForNew ? "—" : "…"} storageKey="hub.ledger.panel.totals">
        <span className="text-[12px] text-text-muted">
          {waitingForNew ? "Totals show after the first reply." : "Reading totals…"}
        </span>
      </LedgerRow>
    );
  }
  const tokens = stats.inputTokens + stats.outputTokens;
  // How the chat was paid for, from every model row: a chat that moved from the plan to the API
  // says both, not just how it started.
  const billings = [...new Set(stats.models.map((m) => m.billing))];
  const billingLabel = billings.length ? billings.map((b) => BILLING_LABEL[b]).join(" + ") : BILLING_LABEL.local;
  const costLabel = stats.costUsd !== null ? formatUsd(stats.costUsd) : billingLabel;
  const max = Math.max(1, ...stats.turns.map((t) => t.tokens));
  return (
    <LedgerRow
      icon={stats.costUsd !== null ? "dollar" : "usage"}
      label="This chat"
      value={<span className="tabular-nums">{stats.costUsd !== null ? costLabel : `${formatTokens(tokens)} tok`}</span>}
      storageKey="hub.ledger.panel.totals"
    >
      <div className="flex flex-col gap-1.5">
        <Row
          label="Cost"
          value={stats.costUsd !== null ? `${formatUsd(stats.costUsd)} · ${billingLabel}` : `on ${billingLabel}`}
        />
        <Row
          label="Tokens"
          value={`${formatTokens(tokens)} · ${stats.turnCount} turn${stats.turnCount === 1 ? "" : "s"}`}
        />
        <Row label="Agent busy" value={stats.busyMs > 0 ? formatDuration(stats.busyMs) : "—"} />
      </div>
      {stats.turns.length > 1 && (
        <div className="flex flex-col gap-1">
          <span className="text-[11px] text-text-muted">Tokens per turn</span>
          <div
            role="img"
            aria-label={`Tokens per turn, latest ${formatTokens(stats.turns[stats.turns.length - 1].tokens)}`}
            className="flex h-8 items-end gap-1"
          >
            {stats.turns.map((t, i) => (
              <span
                key={`${t.startedMs}-${i}`}
                title={`${formatTokens(t.tokens)} tokens`}
                className={`min-h-0.5 flex-1 rounded-xs ${
                  running && i === stats.turns.length - 1 ? "bg-accent" : "bg-line-strong"
                }`}
                style={{ height: `${(t.tokens / max) * 100}%` }}
              />
            ))}
          </div>
        </div>
      )}
      <div className="flex flex-col gap-1.5">
        <Row label="Input" value={`${formatTokens(stats.inputTokens)} tok`} />
        <Row label="Output" value={`${formatTokens(stats.outputTokens)} tok`} />
        {stats.cacheReadTokens > 0 && <Row label="Cache read" value={`${formatTokens(stats.cacheReadTokens)} tok`} />}
        {ram?.running && ram.mb > 0 ? (
          <Row label="Memory" value={`${formatMb(ram.mb)} · peak ${formatMb(ram.peakMb)}`} />
        ) : peakMb ? (
          <Row label="Memory" value={`peak ${formatMb(peakMb)}`} />
        ) : null}
      </div>
      {spend && spend.subagentCount > 0 && <WholeChat spend={spend} className="border-t border-line pt-2" />}
      {stats.models.length > 0 && (
        <>
          <div className="h-px bg-line" aria-hidden="true" />
          <ul className="flex flex-col gap-2" aria-label="Models">
            {stats.models.map((m) => {
              const router = m.source === "router" ? parseRouterModel(m.model) : null;
              const provider = router ? null : toProvider(m.source ?? m.tool);
              const share = m.costUsd !== null ? formatUsd(m.costUsd) : BILLING_LABEL[m.billing];
              return (
                <li key={`${m.tool}:${m.source}:${m.model}`} className="flex min-w-0 items-center gap-2">
                  {router ? (
                    <ProviderMark
                      provider={router.entryId ?? "router"}
                      name={router.entryId ? providerName(router.entryId) : "Central API"}
                      size="sm"
                    />
                  ) : provider ? (
                    <ProviderMark provider={provider} size="sm" />
                  ) : (
                    <span className="size-5 shrink-0" />
                  )}
                  <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-text">
                    {router ? router.modelName : m.model}
                  </span>
                  <span className="shrink-0 text-[11px] text-text-muted tabular-nums">
                    {m.turns > 0 ? `${m.turns} turn${m.turns === 1 ? "" : "s"} · ${share}` : share}
                  </span>
                </li>
              );
            })}
          </ul>
        </>
      )}
      {!stats.complete && stats.unreported.length > 0 && (
        <span className="text-[11px] text-text-muted">
          {listNames(stats.unreported)} {stats.unreported.length === 1 ? "doesn't" : "don't"} report usage here, so
          those turns aren't counted.
        </span>
      )}
    </LedgerRow>
  );
});

/** "A", "A and B", "A, B and C". */
function listNames(names: string[]): string {
  return names.length < 2 ? (names[0] ?? "") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

function Row({ label, value, title, mono = false }: { label: string; value: string; title?: string; mono?: boolean }) {
  return (
    <div className="flex items-baseline justify-between gap-3 text-[12px]">
      <span className="shrink-0 text-text-secondary">{label}</span>
      <span
        title={title ?? value}
        className={`min-w-0 truncate text-right text-text-muted tabular-nums ${mono ? "font-mono text-[11px]" : ""}`}
      >
        {value}
      </span>
    </div>
  );
}
