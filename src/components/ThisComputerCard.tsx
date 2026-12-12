import { useEffect, useRef, useState } from "react";
import type { LocalSourceId } from "../chats/api";
import type { StrataRun } from "../strata/api";
import { api as strataApi } from "../strata/client";
import type { MemorySnapshot, ModelNeed } from "../system/api";
import { api } from "../system/client";
import {
  STRATA_CHANGED_EVENT,
  openStrataLoad,
  setOllamaLoaded,
  unloadOtherLocalModels,
  useOllamaPhase,
} from "../system/localLoad";
import { Disclosure, Meter, StatusDot, Toggle, useToast } from "../ui";

/** A model that runs on this PC, picked in the new-chat picker or behind an open chat. */
export interface LocalModel {
  source: LocalSourceId;
  model: string;
}

/** Sources whose models load on this PC; the card shows only for these. */
export const ON_THIS_PC: LocalSourceId[] = ["ollama", "strata"];
const POLL_MS = 2000;
/** How often an unknown model need is asked again. */
const RETRY_MS = 30_000;
/** The context panel is hidden below this width (ContextPanel.tsx). */
const PANEL_QUERY = "(min-width: 1200px)";
const MB = 1024 * 1024;

/** GiB with one decimal, labelled GB as Windows does. */
const gb = (mb: number) => (mb / 1024).toFixed(1);

/**
 * "This computer" (T-039, owner mockup brain/work/tickets/open/T-038-039-shots): graphics memory
 * and RAM free right now, and what the picked local model needs. Rendered by App at the top of
 * the context panel. Polls `system_memory` every 2 s, only while the window is visible and the
 * panel is shown (it's hidden below 1200px), so it costs nothing otherwise. Since T-053 it is a
 * Disclosure row: closed, it still names the model, its need and whether it fits; a model that
 * may not fit opens the row by itself.
 */
export function ThisComputerCard({ local }: { local: LocalModel }) {
  const { memory, failed } = useMemoryWhileShown();
  const need = useModelNeed(local);
  // Read here, not in LoadSwitch, so the closed row can show it too (T-053).
  const loadState = useLoadedState(local);
  const ollamaPhase = useOllamaPhase(local.source === "ollama" ? local.model : "");
  const gpuTotal = memory?.gpus.reduce((s, g) => s + g.totalMb, 0) ?? 0;
  const gpuFree = memory?.gpus.reduce((s, g) => s + g.freeMb, 0) ?? 0;
  const gpuNames = memory?.gpus.map((g) => g.name).join(" + ");
  const fit = memory ? fitOf(need, memory.gpus.length > 0 ? gpuFree : null, memory.ramFreeMb) : null;
  const summary = [
    local.model,
    fit && `${gb(fit.needMb)} GB`,
    fit && (fit.room === null ? "fit unknown" : fit.tight ? "may not fit" : "fits"),
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <Disclosure
      id="panel.this-computer"
      title="This computer"
      icon="cpu"
      stacked
      summary={fit?.tight ? <span className="text-warning">{summary}</span> : summary}
      status={<LoadStatus local={local} state={loadState} ollamaPhase={ollamaPhase} />}
      attention={fit?.tight ?? false}
    >
      <div className="flex items-center justify-end">
        <LoadSwitch local={local} state={loadState} ollamaPhase={ollamaPhase} />
      </div>
      {memory && (
        <NeedLine
          model={local.model}
          need={need}
          gpuFreeMb={memory.gpus.length > 0 ? gpuFree : null}
          ramFreeMb={memory.ramFreeMb}
        />
      )}
      <div className="h-px bg-line" aria-hidden="true" />
      <p className="text-[12px] text-text-tertiary">
        {memory === null
          ? failed
            ? "Couldn't read this computer's memory. Retrying."
            : "Reading memory…"
          : [
              gpuNames && `${gpuNames} · ${gb(gpuTotal)} GB graphics memory`,
              memory.ramTotalMb > 0 && `${gb(memory.ramTotalMb)} GB RAM`,
            ]
              .filter(Boolean)
              .join(" · ")}
      </p>
      {memory && (
        <>
          <p className="text-[12px] text-text-muted">Free right now</p>
          {memory.gpus.length > 0 ? (
            <FreeRow label="Graphics memory" freeMb={gpuFree} totalMb={gpuTotal} />
          ) : (
            <p className="text-[12px] text-text-secondary">{memory.gpuNote}</p>
          )}
          {memory.ramTotalMb > 0 && <FreeRow label="RAM" freeMb={memory.ramFreeMb} totalMb={memory.ramTotalMb} />}
          <p className="text-[11px] text-text-muted">Updates every 2 s while shown</p>
        </>
      )}
    </Disclosure>
  );
}

const clock = (ms: number) => {
  const sec = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(sec / 60)}:${String(sec % 60).padStart(2, "0")}`;
};

/**
 * The picked model's Load switch on the card's title row (T-041, owner mockup 2026-12-11),
 * always with its state in words beside it: grey "Not loaded", accent blue "Loading m:ss" (or
 * "Unloading") while it changes, green "Loaded". Ollama loads and unloads here (`localLoad`, so a load Send started shows too);
 * Strata opens its Load form on and stops on off, and leaves a model started in the Strata app
 * alone. Reads the state every 2 s while shown.
 */
type LoadState = ReturnType<typeof useLoadedState>;
type OllamaPhase = ReturnType<typeof useOllamaPhase>;

/** The load state on the closed row's title line (T-053): a dot and a word, matching the
 * switch's words. Nothing until the first reading. */
function LoadStatus({ local, state, ollamaPhase }: { local: LocalModel; state: LoadState; ollamaPhase: OllamaPhase }) {
  const run = state.strataRun;
  const busy =
    local.source === "ollama"
      ? ollamaPhase?.kind
      : run && ["preparing", "starting", "stopping"].includes(run.state)
        ? run.state === "stopping"
          ? "unloading"
          : "loading"
        : undefined;
  if (busy) return <StatusDot status="running" label={busy === "loading" ? "Loading" : "Unloading"} />;
  if (state.loaded === null) return null;
  return state.loaded ? <StatusDot status="done" label="Loaded" /> : <StatusDot status="idle" label="Not loaded" />;
}

function LoadSwitch({ local, state, ollamaPhase }: { local: LocalModel; state: LoadState; ollamaPhase: OllamaPhase }) {
  const toast = useToast();
  const strataRun = state.strataRun;
  const [unloading, setUnloading] = useState<{ key: string; since: number } | null>(null);
  const togglingKeyRef = useRef<string | null>(null);
  const aliveRef = useRef(true);
  useEffect(() => {
    aliveRef.current = true;
    return () => {
      aliveRef.current = false;
    };
  }, []);
  const localKey = `${local.source}:${local.model}`;
  const localKeyRef = useRef(localKey);
  localKeyRef.current = localKey;
  const busy =
    unloading?.key === localKey
      ? { kind: "unloading" as const, since: unloading.since }
      : local.source === "ollama"
        ? ollamaPhase
        : strataRun && ["preparing", "starting", "stopping"].includes(strataRun.state)
          ? { kind: strataRun.state === "stopping" ? "unloading" : "loading", since: strataRun.startedMs }
          : null;
  const [now, setNow] = useState(() => Date.now());
  const ticking = busy !== null;
  useEffect(() => {
    if (!ticking) return;
    setNow(Date.now());
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, [ticking]);

  if (state.loaded === null && !busy) return null;
  const loaded = busy ? busy.kind === "loading" : state.loaded === true;
  const external = local.source === "strata" && strataRun?.state === "ready" && !strataRun.byHub;
  const toggle = (on: boolean) => {
    if (!on) {
      if (local.source === "ollama") {
        setOllamaLoaded(local.model, false)
          .then(state.recheck)
          .catch((e: unknown) => toast.show({ tone: "danger", message: e instanceof Error ? e.message : String(e) }));
      } else {
        strataApi
          .strataStop(local.model)
          .catch((e: unknown) => toast.show({ tone: "danger", message: e instanceof Error ? e.message : String(e) }));
      }
      return;
    }
    if (togglingKeyRef.current === localKey) return;
    togglingKeyRef.current = localKey;
    setUnloading({ key: localKey, since: Date.now() });
    const target = local;
    const targetKey = localKey;
    void unloadOtherLocalModels(target)
      .then(
        () => null,
        (e: unknown) => (e instanceof Error ? e.message : String(e)),
      )
      .then((unloadError) => {
        if (togglingKeyRef.current === targetKey) togglingKeyRef.current = null;
        // A Strata model still stopping: say so and don't load a second model beside it.
        if (unloadError) {
          if (aliveRef.current) {
            toast.show({ tone: "danger", message: unloadError });
            setUnloading((u) => (u?.key === targetKey ? null : u));
          }
          return;
        }
        if (aliveRef.current && localKeyRef.current !== targetKey) {
          toast.show({ tone: "danger", message: `${target.model} wasn't loaded: the picked model changed.` });
        }
        if (aliveRef.current && localKeyRef.current === targetKey) {
          if (target.source === "ollama") {
            setOllamaLoaded(target.model, true)
              .then(state.recheck)
              .catch((e: unknown) =>
                toast.show({ tone: "danger", message: e instanceof Error ? e.message : String(e) }),
              );
          } else {
            openStrataLoad(target.model);
          }
        }
        if (aliveRef.current) {
          setUnloading((u) => (u?.key === targetKey ? null : u));
        }
      });
  };
  return (
    <>
      {/* Always a word beside the switch, so "Not loaded" says there's a step before chatting.
        The panel is about 225 px inside: no spinner (the blue switch shows it's busy), and an
        unload, about a second, shows no timer; truncates rather than wrap the title. */}
      <span
        className={`min-w-0 truncate text-[12px] whitespace-nowrap tabular-nums ${
          busy ? "text-accent" : loaded ? "text-success" : "text-text-muted"
        }`}
      >
        {busy
          ? busy.kind === "loading"
            ? `Loading ${clock(now - busy.since)}`
            : "Unloading…"
          : external
            ? "Started in Strata"
            : loaded
              ? "Loaded"
              : "Not loaded"}
      </span>
      <Toggle
        status
        busy={busy !== null}
        checked={loaded}
        disabled={external}
        onChange={toggle}
        aria-label={`${loaded ? "Unload" : "Load"} ${local.model}`}
        title={external ? "Started in Strata. The hub won't stop it." : `${loaded ? "Unload" : "Load"} ${local.model}`}
      />
    </>
  );
}

/** Whether the model is in memory now: Ollama's `/api/ps`, or Strata's runs (ready, or the
 * run in progress). `loaded` is null until the first answer and when Ollama doesn't answer. */
function useLoadedState({ source, model }: LocalModel): {
  loaded: boolean | null;
  strataRun: StrataRun | null;
  recheck: () => void;
} {
  const [loaded, setLoaded] = useState<{ key: string; value: boolean | null } | null>(null);
  const [run, setRunFor] = useState<{ key: string; value: StrataRun | null } | null>(null);
  const [tick, setTick] = useState(0);
  const key = `${source}:${model}`;
  useEffect(() => {
    let alive = true;
    const setRun = (value: StrataRun | null) => setRunFor({ key, value });
    const ask = () => {
      if (document.visibilityState !== "visible") return;
      if (source === "ollama") {
        // A failed poll keeps the last answer, so the switch doesn't flicker away.
        api
          .ollamaLoaded(model)
          .then((value) => alive && value !== null && setLoaded({ key, value }))
          .catch(() => undefined);
      } else {
        strataApi
          .strataRuns()
          .then((runs) => {
            if (!alive) return;
            const r = runs.find((x) => x.id === model) ?? null;
            setRun(r);
            setLoaded({ key, value: r?.state === "ready" });
          })
          .catch(() => undefined);
      }
    };
    ask();
    const t = setInterval(ask, POLL_MS);
    window.addEventListener(STRATA_CHANGED_EVENT, ask);
    const off =
      source === "strata"
        ? strataApi.onStrataRun((r) => {
            if (!alive || r.id !== model) return;
            setRun(r.state === "stopped" ? null : r);
            setLoaded({ key, value: r.state === "ready" });
          })
        : null;
    return () => {
      alive = false;
      clearInterval(t);
      window.removeEventListener(STRATA_CHANGED_EVENT, ask);
      void off?.then((u) => u());
    };
  }, [key, source, model, tick]);
  return {
    loaded: loaded?.key === key ? loaded.value : null,
    strataRun: source === "strata" && run?.key === key ? run.value : null,
    recheck: () => setTick((n) => n + 1),
  };
}

function FreeRow({ label, freeMb, totalMb }: { label: string; freeMb: number; totalMb: number }) {
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-baseline justify-between gap-3">
        <span className="text-[13px] whitespace-nowrap text-text-secondary">{label}</span>
        <span className="flex items-baseline gap-1.5 whitespace-nowrap">
          <span className="text-title text-text tabular-nums">{gb(freeMb)} GB</span>
          <span className="text-[12px] text-text-muted tabular-nums">of {gb(totalMb)}</span>
        </span>
      </div>
      <Meter value={Math.max(0, totalMb - freeMb)} max={totalMb} ariaLabel={`${label} in use`} />
    </div>
  );
}

/** The picked model's need against what's free: `room` is null without a graphics memory
 * reading. Shared by NeedLine and the closed row's summary. */
function fitOf(
  need: ModelNeed | null | "loading",
  gpuFreeMb: number | null,
  ramFreeMb: number,
): { needMb: number; room: number | null; tight: boolean } | null {
  if (need === "loading" || need === null) return null;
  const needMb = need.bytes / MB;
  const room = need.scope === "graphics" ? gpuFreeMb : (gpuFreeMb ?? 0) + ramFreeMb;
  return { needMb, room, tight: room !== null && needMb > room };
}

/** The sentence under the bars. Where the need may not fit, the figure turns warning and the
 * sentence says so in words. */
function NeedLine({
  model,
  need,
  gpuFreeMb,
  ramFreeMb,
}: {
  model: string;
  need: ModelNeed | null | "loading";
  gpuFreeMb: number | null;
  ramFreeMb: number;
}) {
  const name = <span className="font-mono text-[12px] text-text-secondary">{model}</span>;
  if (need === "loading") return <p className="text-[12px] text-text-muted">Checking what {name} needs…</p>;
  if (need === null) return <p className="text-[12px] text-text-muted">Couldn't tell how much memory {name} needs.</p>;
  const { needMb, room, tight } = fitOf(need, gpuFreeMb, ramFreeMb)!;
  const figure = <span className={tight ? "text-warning" : "text-text"}>{gb(needMb)} GB</span>;
  // Ollama's figure is the model file alone; the conversation's memory comes on top.
  return (
    <p className="text-[12px] leading-relaxed text-text-tertiary">
      {name} needs about {figure} of{" "}
      {need.scope === "graphics" ? "graphics memory for its weights" : "graphics memory and RAM together"}.{" "}
      {room === null
        ? "Without a graphics memory reading, the hub can't tell if it fits."
        : tight
          ? need.scope === "graphics"
            ? "It may not fit while other apps use the GPU."
            : "It may not fit with what's free now."
          : "It fits in what's free now."}
    </p>
  );
}

/** Polls the memory reading every 2 s while the window is visible and the panel is shown.
 * `failed` is the last poll's outcome, so a reading that never arrives says so. */
function useMemoryWhileShown(): { memory: MemorySnapshot | null; failed: boolean } {
  const [memory, setMemory] = useState<MemorySnapshot | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const panel = window.matchMedia(PANEL_QUERY);
    let timer: ReturnType<typeof setInterval> | null = null;
    let inFlight = false;
    let alive = true;
    const poll = () => {
      if (inFlight) return;
      inFlight = true;
      api
        .systemMemory()
        .then((m) => {
          if (!alive) return;
          setMemory(m);
          setFailed(false);
        })
        .catch(() => alive && setFailed(true))
        .finally(() => (inFlight = false));
    };
    const update = () => {
      const shown = document.visibilityState === "visible" && panel.matches;
      if (shown && timer === null) {
        poll();
        timer = setInterval(poll, POLL_MS);
      } else if (!shown && timer !== null) {
        clearInterval(timer);
        timer = null;
      }
    };
    update();
    document.addEventListener("visibilitychange", update);
    panel.addEventListener("change", update);
    return () => {
      alive = false;
      if (timer !== null) clearInterval(timer);
      document.removeEventListener("visibilitychange", update);
      panel.removeEventListener("change", update);
    };
  }, []);
  return { memory, failed };
}

/** What the model needs, read once per model (a Strata read starts its CLI). An unknown
 * answer is asked again every RETRY_MS while the card is up, since Ollama or Strata may only
 * have been slow. */
function useModelNeed({ source, model }: LocalModel): ModelNeed | null | "loading" {
  const [need, setNeed] = useState<{ key: string; value: ModelNeed | null } | null>(null);
  const key = `${source}:${model}`;
  useEffect(() => {
    let alive = true;
    let retry: ReturnType<typeof setTimeout> | null = null;
    const ask = () => {
      api
        .modelMemoryNeed(source, model)
        .catch(() => null)
        .then((value) => {
          if (!alive) return;
          setNeed({ key, value });
          if (value === null) retry = setTimeout(ask, RETRY_MS);
        });
    };
    ask();
    return () => {
      alive = false;
      if (retry !== null) clearTimeout(retry);
    };
  }, [key, source, model]);
  return need?.key === key ? need.value : "loading";
}

/**
 * The local model behind an open chat, from its sidebar tag ("qwen3:8b via Ollama"), or null
 * when it runs elsewhere. Called by App.
 */
export function localModelOf(via: string | undefined): LocalModel | null {
  if (!via) return null;
  const at = via.lastIndexOf(" via ");
  if (at <= 0) return null;
  const label = via.slice(at + 5).toLowerCase();
  const source = ON_THIS_PC.find((id) => id === label);
  return source ? { source, model: via.slice(0, at) } : null;
}
