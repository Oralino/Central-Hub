// Usage > Memory (T-063, T-157): this computer's RAM as one bar split into Central, its agents,
// local models, other programs and free, then one row per process tree, and the last hour behind
// a fold. Fed by the 5 s sampler in `ram/mod.rs`.
import { useMemo, useState } from "react";
import { formatMb } from "../lib/format";
import type { RamNow, RamSample, Tracked } from "../ram/api";
import { useRamHistory, useRamNow } from "../ram/useRam";
import {
  Callout,
  Icon,
  ProviderMark,
  providerName,
  toProvider,
  SectionHeader,
  StackedArea,
  type AreaSeries,
  type AreaTone,
} from "../ui";
import { Figure } from "./TokensSection";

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
  if (key.startsWith("grok") || key === "xai") return { tone: "grok", family: "grok", name: "Grok" };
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
    { key: "app", label: "Central", tone: "neutral", values: history.map((s) => s.appMb) },
    ...[...families].map(([family, f]) => ({
      key: family,
      label: names[family] ? `${f.name}: ${names[family]}` : f.name,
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
  if (t.kind === "agent") return `Job ${t.jobId}, ${t.label}`;
  return `${t.label}, loaded model`;
}

function rowsOf(now: RamNow): Row[] {
  const rows: Row[] = [
    ...now.local.map((l) => ({
      key: `local:${l.provider}`,
      provider: l.provider,
      name: nameOf(l.provider),
      what: l.models.length ? `${l.models.join(", ")}, loaded` : "Running, no model loaded",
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
    name: "Central",
    what: "Window and WebView2",
    mb: now.sample.appMb,
    peak: now.appPeakMb,
    running: true,
  });
  return rows;
}

const sum = (parts: Record<string, number>) => Object.values(parts).reduce((a, b) => a + b, 0);

const HOUR_ID = "usage-memory-hour";

export function MemorySection() {
  const now = useRamNow();
  const history = useRamHistory();
  const [hourOpen, setHourOpen] = useState(false);
  const series = useMemo(() => (hourOpen ? bands(history, now) : []), [hourOpen, history, now]);

  if (!now) return <p className="text-text-secondary">Reading memory…</p>;
  if (!now.supported) {
    return (
      <section className="space-y-3">
        <SectionHeader title="This computer" />
        <Callout tone="info">RAM readings are only available on Windows.</Callout>
      </section>
    );
  }

  const { appMb, freeMb } = now.sample;
  const agents = sum(now.sample.agentsMb);
  const local = sum(now.sample.localMb);
  const running = now.tracked.filter((t) => t.kind !== "local" && t.running).length;
  const loaded = [
    ...now.local.flatMap((l) => l.models.map((m) => `${toneOf(l.provider).name}: ${m}`)),
    ...now.tracked.filter((t) => t.kind === "local" && t.running).map((t) => `Strata: ${t.label}`),
  ];
  const overBudget = appMb > now.appBudgetMb;
  const parts = [
    { name: "Central", mb: appMb, fill: "bg-text", note: `of its ${now.appBudgetMb} MB budget`, warn: overBudget },
    { name: "Agents", mb: agents, fill: "bg-chart-2", note: running > 0 ? `${running} running` : "None running" },
    { name: "Local models", mb: local, fill: "bg-chart-1", note: loaded.join(", ") || "None loaded" },
    {
      name: "Other programs",
      mb: Math.max(0, now.ramTotalMb - freeMb - appMb - agents - local),
      fill: "bg-chart-input",
      note: "Everything else on this PC",
    },
    { name: "Free", mb: freeMb, fill: "bg-surface-raised", note: `of ${formatMb(now.ramTotalMb)}` },
  ];
  const rows = rowsOf(now);
  const maxMb = Math.max(1, ...rows.map((r) => r.mb));
  const peak = Math.max(0, ...history.map((s) => s.appMb + sum(s.agentsMb) + sum(s.localMb)));

  return (
    <>
      <section>
        <SectionHeader title="This computer" meta="Live, every 5 s" />
        <div className="mt-4 mb-4.5 flex flex-wrap gap-x-11 gap-y-3.5">
          <Figure value={formatMb(appMb + agents + local)} label="used by Central, its agents and local models" />
          <Figure value={formatMb(freeMb)} label="free" />
        </div>
        <div
          role="img"
          aria-label={parts.map((p) => `${p.name} ${formatMb(p.mb)}`).join(", ")}
          className="mb-3.5 flex h-3 gap-0.5"
        >
          {parts
            .filter((p) => p.mb > 0)
            .map((p) => (
              <span
                key={p.name}
                className={`min-w-1 basis-0 rounded-xs ${p.fill} ${p.name === "Free" ? "ring-1 ring-line-strong ring-inset" : ""}`}
                style={{ flexGrow: p.mb }}
              />
            ))}
        </div>
        <dl className="grid grid-cols-2 gap-x-6 gap-y-3.5 @lg:grid-cols-3 @3xl:grid-cols-5">
          {parts.map((p) => (
            <div key={p.name} className="min-w-0">
              <dt className="flex items-center gap-2 text-[12px] text-text-secondary">
                <span
                  aria-hidden="true"
                  className={`size-2 shrink-0 rounded-xs ring-1 ring-line-strong ring-inset ${p.fill}`}
                />
                {p.name}
              </dt>
              <dd className="pl-4 font-mono text-text tabular-nums">{formatMb(p.mb)}</dd>
              <dd
                title={p.note}
                className={`flex items-center gap-1 pl-4 text-[11px] ${p.warn ? "text-warning" : "text-text-muted"}`}
              >
                {p.warn && <Icon name="alert" size={12} className="shrink-0" />}
                <span className="truncate">{p.warn ? `over its ${now.appBudgetMb} MB budget` : p.note}</span>
              </dd>
            </div>
          ))}
        </dl>
      </section>

      <section>
        <SectionHeader title="What's running" className="mb-2" />
        {rows.map((r) => {
          const provider = toProvider(r.provider);
          return (
            <div
              key={r.key}
              className="grid h-9.5 grid-cols-[1.25rem_minmax(0,1fr)_4rem_5.5rem] items-center gap-3 border-t border-line px-2 text-[12px] @2xl:grid-cols-[1.25rem_minmax(0,1fr)_minmax(2rem,0.6fr)_4rem_5.5rem]"
            >
              <span aria-hidden="true" className="flex">
                {provider && <ProviderMark provider={provider} size="sm" />}
              </span>
              <span className="truncate text-[13px] text-text" title={`${r.name}: ${r.what}`}>
                {r.name} <span className="text-[12px] text-text-muted">{r.running ? r.what : `${r.what}, ended`}</span>
              </span>
              <span aria-hidden="true" className="hidden h-1 rounded-full bg-line-strong @2xl:block">
                <span
                  className="block h-full rounded-full bg-text-tertiary"
                  style={{ width: `${r.mb > 0 ? Math.max(3, (r.mb / maxMb) * 100) : 0}%` }}
                />
              </span>
              <span className="text-right font-mono text-text tabular-nums">{r.running ? formatMb(r.mb) : "–"}</span>
              <span className="text-right font-mono text-[11px] text-text-muted tabular-nums">
                {r.peak ? `peak ${formatMb(r.peak)}` : ""}
              </span>
            </div>
          );
        })}
      </section>

      {history.length > 1 && (
        <section>
          <SectionHeader
            title="Last hour"
            meta={`Peak ${formatMb(peak)}`}
            collapsed={!hourOpen}
            onToggle={() => setHourOpen((o) => !o)}
            controls={HOUR_ID}
          />
          {hourOpen && (
            <div id={HOUR_ID} className="mt-4">
              <StackedArea
                series={series}
                format={formatMb}
                pointLabel={(i) => minutesAgo(history, i)}
                axis={[minutesAgo(history, 0), "Now"]}
                label="RAM of Central, agents and local models over the last hour"
              />
            </div>
          )}
        </section>
      )}
    </>
  );
}
