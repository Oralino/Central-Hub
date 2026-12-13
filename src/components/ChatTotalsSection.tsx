// The open chat's own totals (T-072, combined with T-080/T-083 rows): tokens, cost, time, tokens
// per turn, memory and the models it ran, as one LedgerRow of the right-hand panel.
import { useEffect, useRef, useState } from "react";
import { api } from "../chats/client";
import { useLiveChat, type LiveItem } from "../chats/liveRuns";
import { chatKey, type ChatStats, type ChatSummary } from "../chats/api";
import { formatMb, formatTokens, formatUsd } from "../lib/format";
import { formatDuration } from "../lib/time";
import { chatRam, useRamNow } from "../ram/useRam";
import { LedgerRow, ProviderMark, toProvider } from "../ui";

export function ChatTotals({ chat }: { chat: ChatSummary }) {
  const live = useLiveChat(chat);
  return (
    <ChatTotalsRow
      chat={chat}
      running={live.run !== null}
      runId={live.run?.id ?? ""}
      items={live.items}
      tick={live.doneCount}
    />
  );
}

// ---- This chat ------------------------------------------------------------------------

const BILLING_LABEL = { plan: "plan", api: "API", quota: "quota", local: "local" } as const;

function ChatTotalsRow({
  chat,
  running,
  runId,
  items,
  tick,
}: {
  chat: ChatSummary;
  running: boolean;
  runId: string;
  items: LiveItem[];
  tick: number;
}) {
  const [stats, setStats] = useState<ChatStats | null>(null);
  const [poll, setPoll] = useState(0);
  const key = chatKey(chat);
  const keyRef = useRef(key);
  keyRef.current = key;
  // A Claude Code session file grows while the reply runs: re-read it every 10 s.
  useEffect(() => {
    if (!running) return;
    const t = setInterval(() => setPoll((n) => n + 1), 10_000);
    return () => clearInterval(t);
  }, [running]);
  useEffect(() => {
    if (chat.isNew) {
      setStats(null);
      return;
    }
    let alive = true;
    api
      .getChatStats(chat.tool, chat.id)
      .then((s) => alive && keyRef.current === key && setStats(s))
      .catch(() => alive && setStats(null));
    return () => {
      alive = false;
    };
  }, [key, chat.isNew, chat.tool, chat.id, tick, running, poll]);
  const ramNow = useRamNow();
  const ram = running ? chatRam(ramNow, runId) : undefined;
  const lastWorked = [...items].reverse().find((it) => it.kind === "worked");
  const peakMb = ram?.peakMb ?? (lastWorked?.kind === "worked" ? lastWorked.peakMb : undefined);

  if (!stats) {
    return (
      <LedgerRow
        icon="usage"
        label="This chat"
        value={chat.isNew ? "—" : "…"}
        autoOpen
        storageKey="hub.ledger.panel.chat"
      >
        <span className="text-[12px] text-text-muted">
          {chat.isNew ? "Totals show after the first reply." : "Reading totals…"}
        </span>
      </LedgerRow>
    );
  }
  const tokens = stats.inputTokens + stats.outputTokens;
  const billing = stats.models[0]?.billing ?? "local";
  const costLabel = stats.costUsd !== null ? formatUsd(stats.costUsd) : BILLING_LABEL[billing];
  const max = Math.max(1, ...stats.turns.map((t) => t.tokens));
  return (
    <LedgerRow
      icon={stats.costUsd !== null ? "dollar" : "usage"}
      label="This chat"
      value={<span className="tabular-nums">{stats.costUsd !== null ? costLabel : `${formatTokens(tokens)} tok`}</span>}
      autoOpen
      storageKey="hub.ledger.panel.chat"
    >
      <div className="grid grid-cols-3 gap-2">
        <Stat
          label="Cost"
          value={stats.costUsd !== null ? formatUsd(stats.costUsd) : "—"}
          hint={stats.costUsd !== null ? "API" : `on ${BILLING_LABEL[billing]}`}
        />
        <Stat
          label="Tokens"
          value={formatTokens(tokens)}
          hint={`${stats.turnCount} turn${stats.turnCount === 1 ? "" : "s"}`}
        />
        <Stat label="Time" value={stats.busyMs > 0 ? formatDuration(stats.busyMs) : "—"} hint="agent busy" />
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
                className={`min-h-[2px] flex-1 rounded-[2px] ${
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
      {stats.models.length > 0 && (
        <>
          <div className="h-px bg-line" aria-hidden="true" />
          <ul className="flex flex-col gap-2" aria-label="Models">
            {stats.models.map((m) => {
              const provider = toProvider(m.source ?? m.tool);
              const share = m.costUsd !== null ? formatUsd(m.costUsd) : BILLING_LABEL[m.billing];
              return (
                <li key={`${m.tool}:${m.source}:${m.model}`} className="flex min-w-0 items-center gap-2">
                  {provider ? <ProviderMark provider={provider} size="sm" /> : <span className="size-5 shrink-0" />}
                  <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-text">{m.model}</span>
                  <span className="shrink-0 text-[11px] text-text-muted tabular-nums">
                    {m.turns > 0 ? `${m.turns} turn${m.turns === 1 ? "" : "s"} · ${share}` : share}
                  </span>
                </li>
              );
            })}
          </ul>
        </>
      )}
      {!stats.complete && (
        <span className="text-[11px] text-text-muted">
          Antigravity doesn't report usage, so its turns aren't counted.
        </span>
      )}
    </LedgerRow>
  );
}

function Stat({ label, value, hint }: { label: string; value: string; hint: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5 rounded-md border border-line bg-bg px-2 py-1.5">
      <span className="text-[10px] tracking-wide text-text-muted uppercase">{label}</span>
      <span className="truncate text-[16px] font-light text-text tabular-nums">{value}</span>
      <span className="truncate text-[10px] text-text-muted">{hint}</span>
    </div>
  );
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
