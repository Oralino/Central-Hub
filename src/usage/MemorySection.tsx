// Usage > Memory (T-063): RAM of the hub app, its agents and local models right now, the last
// hour stacked by part, and one row per process tree. Fed by the 5 s sampler in `ram/mod.rs`.
import { useMemo } from "react";
import { formatMb } from "../lib/format";
import type { RamNow, RamSample, Tracked } from "../ram/api";
import { useRamHistory, useRamNow } from "../ram/useRam";
import {
  Callout,
  ProviderChip,
  providerName,
  toProvider,
  SectionHeader,
  StackedArea,
  StatCard,
  type AreaSeries,
  type AreaTone,
} from "../ui";

/** The chart colour of a provider key (backend `ram` keys and job ProviderKind ids). */
function toneOf(provider: string): { tone: AreaTone; family: string; name: string } {
  const key = provider.toLowerCase().replace(/[\s_-]+/g, "");
  if (key.startsWith("claude") || key.startsWith("anthropic"))
    return { tone: "claude", family: "claude", name: "Claude" };
  if (key === "antigravity" || key === "agy")
    return { tone: "antigravity", family: "antigravity", name: "Antigravity" };
  if (key === "ollama") return { tone: "ollama", family: "ollama", name: "Ollama" };
  if (key === "strata") return { tone: "strata", family: "strata", name: "Strata" };
  if (key.startsWith("freellm") || key === "gateway") return { tone: "freellm", family: "freellm", name: "FreeLLM" };
  if (key === "codex" || key.startsWith("openai")) return { tone: "codex", family: "codex", name: "Codex" };
  return { tone: "neutral", family: key, name: provider };
}

/** One band for the app, then one per provider family seen in the hour (agents and local models together). */
function bands(history: RamSample[], now: RamNow | null): AreaSeries[] {
  const families = new Map<string, { tone: AreaTone; name: string }>();
  const byFamily = (parts: Record<string, number>) => {
    const out: Record<string, number> = {};
    for (const [provider, mb] of Object.entries(parts)) {
      const t = toneOf(provider);
      families.set(t.family, { tone: t.tone, name: t.name });
      out[t.family] = (out[t.family] ?? 0) + mb;
    }
    return out;
  };
  const rows = history.map((s) => addInto(byFamily(s.agentsMb), byFamily(s.localMb)));
  const names = now?.local.length ? localNames(now) : {};
  return [
    { key: "app", label: "Hub app", tone: "neutral", values: history.map((s) => s.appMb) },
    ...[...families].map(([family, f]) => ({
      key: family,
      label: names[family] ? `${f.name} · ${names[family]}` : f.name,
      tone: f.tone,
      values: rows.map((r) => r[family] ?? 0),
    })),
  ];
}

function addInto(a: Record<string, number>, b: Record<string, number>) {
  const out = { ...a };
  for (const [k, v] of Object.entries(b)) out[k] = (out[k] ?? 0) + v;
  return out;
}

function localNames(now: RamNow): Record<string, string> {
  return Object.fromEntries(now.local.filter((l) => l.models.length).map((l) => [l.provider, l.models.join(", ")]));
}

function minutesAgo(history: RamSample[], i: number): string {
  const last = history[history.length - 1];
  const s = history[i];
  if (!last || !s) return "";
  const m = Math.round((last.tMs - s.tMs) / 60_000);
  return m <= 0 ? "Now" : `${m} min ago`;
}

function nameOf(provider: string): string {
  const p = toProvider(provider);
  return p ? providerName(p) : provider;
}

interface Row {
  key: string;
  provider: string;
  name: string;
  what: string;
  mb: number;
  peak: number | null;
  running: boolean;
}

function trackedWhat(t: Tracked): string {
  if (t.kind === "chat") return "Chat reply";
  if (t.kind === "agent") return `Job ${t.jobId} · ${t.label}`;
  return `${t.label} · loaded model`;
}

function rowsOf(now: RamNow): Row[] {
  const rows: Row[] = [
    ...now.local.map((l) => ({
      key: `local:${l.provider}`,
      provider: l.provider,
      name: nameOf(l.provider),
      what: l.models.length ? `${l.models.join(", ")} · loaded` : "Running, no model loaded",
      mb: l.mb,
      peak: null,
      running: true,
    })),
    ...now.tracked.map((t) => ({
      key:
        t.kind === "chat"
          ? `chat:${t.runId}`
          : t.kind === "agent"
            ? `agent:${t.jobId}:${t.agentId}`
            : `local:${t.label}`,
      provider: t.provider,
      name: t.kind === "chat" ? t.label : nameOf(t.provider),
      what: trackedWhat(t),
      mb: t.mb,
      peak: t.peakMb,
      running: t.running,
    })),
  ].sort((a, b) => b.mb - a.mb || (b.peak ?? 0) - (a.peak ?? 0));
  rows.push({
    key: "app",
    provider: "hub",
    name: "Hub app",
    what: "Central Hub (window and WebView2)",
    mb: now.sample.appMb,
    peak: now.appPeakMb,
    running: true,
  });
  return rows;
}

const sum = (parts: Record<string, number>) => Object.values(parts).reduce((a, b) => a + b, 0);
const value = (mb: number) => formatMb(mb).split(" ");

export function MemorySection() {
  const now = useRamNow();
  const history = useRamHistory();
  const series = useMemo(() => bands(history, now), [history, now]);
  const trend = (pick: (s: RamSample) => number) => history.slice(-24).map(pick);

  if (now && !now.supported) {
    return (
      <section className="space-y-2.5">
        <SectionHeader title="Memory" />
        <Callout tone="info">RAM readings are only available on Windows.</Callout>
      </section>
    );
  }

  const agents = now ? sum(now.sample.agentsMb) : 0;
  const local = now ? sum(now.sample.localMb) : 0;
  const running = now?.tracked.filter((t) => t.kind !== "local" && t.running) ?? [];
  const agentPeak = Math.max(0, ...history.map((s) => sum(s.agentsMb)));
  const loaded = now?.local.flatMap((l) => l.models.map((m) => `${toneOf(l.provider).name} · ${m}`)) ?? [];
  const strata = now?.tracked.filter((t) => t.kind === "local" && t.running).map((t) => `Strata · ${t.label}`) ?? [];
  const rows = now ? rowsOf(now) : [];
  const maxMb = Math.max(1, ...rows.map((r) => r.mb));
  const [appValue, appUnit] = value(now?.sample.appMb ?? 0);
  const [agentValue, agentUnit] = value(agents);
  const [localValue, localUnit] = value(local);
  const [freeValue, freeUnit] = value(now?.sample.freeMb ?? 0);

  return (
    <section className="space-y-2.5">
      <SectionHeader title="Memory" meta="Right now · sampled every 5 s" />
      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <StatCard
          label="Hub app"
          value={now ? appValue : "…"}
          unit={now ? appUnit : undefined}
          bar={
            now
              ? {
                  pct: Math.min(100, (now.sample.appMb / now.appBudgetMb) * 100),
                  tone: now.sample.appMb > now.appBudgetMb ? "warning" : "text",
                }
              : undefined
          }
          sub={now ? `of the ${now.appBudgetMb} MB budget · peak ${formatMb(now.appPeakMb)}` : "Window and WebView2"}
          subTone={now && now.sample.appMb > now.appBudgetMb ? "warning" : "muted"}
          trend={history.length > 1 ? trend((s) => s.appMb) : undefined}
        />
        <StatCard
          label="Agents"
          value={now ? agentValue : "…"}
          unit={now ? agentUnit : undefined}
          sub={running.length ? `${running.length} running · peak ${formatMb(agentPeak)}` : "None running"}
          trend={agents > 0 && history.length > 1 ? trend((s) => sum(s.agentsMb)) : undefined}
        />
        <StatCard
          label="Local models"
          value={now ? localValue : "…"}
          unit={now ? localUnit : undefined}
          sub={[...loaded, ...strata].join(", ") || "None loaded"}
        />
        <StatCard
          label="Free RAM"
          value={now ? freeValue : "…"}
          unit={now ? freeUnit : undefined}
          bar={
            now && now.ramTotalMb > 0 ? { pct: (now.sample.freeMb / now.ramTotalMb) * 100, tone: "text" } : undefined
          }
          sub={now && now.ramTotalMb > 0 ? `of ${formatMb(now.ramTotalMb)} on this computer` : "This computer"}
        />
      </div>

      {history.length > 1 && (
        <div className="rounded-lg border border-line bg-surface-card p-3.5">
          <StackedArea
            series={series}
            format={formatMb}
            pointLabel={(i) => minutesAgo(history, i)}
            axis={[minutesAgo(history, 0), "Now"]}
            label="RAM of the hub app, agents and local models over the last hour"
          />
        </div>
      )}

      {rows.length > 0 && (
        <div className="divide-y divide-line rounded-lg border border-line bg-surface-card">
          {rows.map((r) => (
            <div
              key={r.key}
              className="grid grid-cols-[152px_minmax(0,1fr)_160px_74px_90px] items-center gap-3 px-3.5 py-2.5"
            >
              <div className="min-w-0">
                <ProviderChip provider={r.provider}>{r.name}</ProviderChip>
              </div>
              <span className={`truncate text-[12px] ${r.running ? "text-text-secondary" : "text-text-tertiary"}`}>
                {r.running ? r.what : `${r.what} · ended`}
              </span>
              <div className="h-2 overflow-hidden rounded-full border border-line" aria-hidden="true">
                <div
                  className="h-full rounded-full bg-text-tertiary"
                  style={{ width: `${r.mb > 0 ? Math.max(3, (r.mb / maxMb) * 100) : 0}%` }}
                />
              </div>
              <span className="text-right text-[12px] text-text tabular-nums">{r.running ? formatMb(r.mb) : "–"}</span>
              <span className="text-right font-mono text-[11px] text-text-tertiary tabular-nums">
                {r.peak ? `peak ${formatMb(r.peak)}` : ""}
              </span>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
