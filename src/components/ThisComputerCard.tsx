import { useEffect, useId, useRef, useState } from "react";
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
import { Button, Icon, Meter, PanelBlock, StatusDot, useToast } from "../ui";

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
const MB = 1024 * 1024;

/** GiB with one decimal, labelled GB as Windows does. */
const gb = (mb: number) => (mb / 1024).toFixed(1);

/**
 * "This computer" (T-039): graphics memory and RAM free right now, what the picked local model needs,
 * and its Load or Unload button. A block of Overview's Now box in a chat (`named` puts "This computer"
 * in its title) and of its own box on Home. Polls `system_memory` every 2 s, only while it is on screen
 * and the window is visible, so it costs nothing otherwise. `compact` (Home) is one row (model, state,
 * short load button) that opens to the memory lines.
 */
export function ThisComputerCard({
  local,
  named = false,
  compact = false,
}: {
  local: LocalModel;
  named?: boolean;
  compact?: boolean;
}) {
  const { memory, failed } = useMemoryWhileShown();
  const need = useModelNeed(local);
  const loadState = useLoadedState(local);
  const ollamaPhase = useOllamaPhase(local.source === "ollama" ? local.model : "");
  const gpuTotal = memory?.gpus.reduce((s, g) => s + g.totalMb, 0) ?? 0;
  const gpuFree = memory?.gpus.reduce((s, g) => s + g.freeMb, 0) ?? 0;
  const [open, setOpen] = useState(false);
  const detailsId = useId();
  const details =
    memory === null ? (
      <p className="text-[12px] text-text-tertiary">
        {failed ? "Couldn't read this computer's memory. Retrying." : "Reading memory…"}
      </p>
    ) : (
      <>
        {/* Whether it fits is a question only until it is loaded: then the free memory is without it. */}
        {loadState.loaded !== true && (
          <NeedLine
            model={local.model}
            need={need}
            gpuFreeMb={memory.gpus.length > 0 ? gpuFree : null}
            ramFreeMb={memory.ramFreeMb}
          />
        )}
        {memory.gpus.length > 0 ? (
          <UsageRow label="Graphics memory" freeMb={gpuFree} totalMb={gpuTotal} />
        ) : (
          <p className="text-[12px] text-text-secondary">{memory.gpuNote}</p>
        )}
        {memory.ramTotalMb > 0 && <UsageRow label="RAM" freeMb={memory.ramFreeMb} totalMb={memory.ramTotalMb} />}
      </>
    );
  const status = <LoadStatus local={local} state={loadState} ollamaPhase={ollamaPhase} />;
  if (compact) {
    // Once loaded or changing, the free memory already counts the model, so the question is past.
    const mayNotFit =
      memory !== null &&
      loadState.loaded !== true &&
      !busyKind(local, loadState, ollamaPhase) &&
      fitOf(need, memory.gpus.length > 0 ? gpuFree : null, memory.ramFreeMb)?.tight === true;
    return (
      <PanelBlock>
        <div className="flex items-center gap-2">
          <button
            type="button"
            aria-expanded={open}
            aria-controls={open ? detailsId : undefined}
            onClick={() => setOpen(!open)}
            className="-ml-2 flex min-h-8.5 min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-md px-2 text-left outline-none hover:bg-surface-sunk focus-visible:shadow-focus"
          >
            <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-text" title={local.model}>
              {local.model}
            </span>
            {mayNotFit ? (
              <span className="flex shrink-0 items-center gap-1 text-[11px] text-warning">
                <Icon name="alert" size={12} />
                May not fit
              </span>
            ) : (
              <span className="flex shrink-0 text-[11px] text-text-muted">{status}</span>
            )}
            <Icon
              name="chev-r"
              size={12}
              className={`shrink-0 text-text-muted transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
            />
          </button>
          <LoadSwitch local={local} state={loadState} ollamaPhase={ollamaPhase} compact />
        </div>
        {open && (
          <div id={detailsId} className="flex flex-col gap-2">
            {details}
          </div>
        )}
      </PanelBlock>
    );
  }
  return (
    <PanelBlock
      title={
        <>
          {named && "This computer · "}
          <span className="font-mono">{local.model}</span>
        </>
      }
      trail={status}
    >
      {details}
      <LoadSwitch local={local} state={loadState} ollamaPhase={ollamaPhase} />
    </PanelBlock>
  );
}

const clock = (ms: number) => {
  const sec = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(sec / 60)}:${String(sec % 60).padStart(2, "0")}`;
};

type LoadState = ReturnType<typeof useLoadedState>;
type OllamaPhase = ReturnType<typeof useOllamaPhase>;

/** Which way the model is changing now, if it is: Ollama's phase, or Strata's run in progress.
 * For LoadStatus and Home's compact row. */
function busyKind(local: LocalModel, state: LoadState, ollamaPhase: OllamaPhase): "loading" | "unloading" | undefined {
  if (local.source === "ollama") return ollamaPhase?.kind;
  const run = state.strataRun;
  if (!run || !["preparing", "starting", "stopping"].includes(run.state)) return undefined;
  return run.state === "stopping" ? "unloading" : "loading";
}

/** The load state at the end of the title: green when loaded, blue while it changes, hollow when not
 * loaded, always with its word. Nothing until the first reading. */
function LoadStatus({ local, state, ollamaPhase }: { local: LocalModel; state: LoadState; ollamaPhase: OllamaPhase }) {
  const busy = busyKind(local, state, ollamaPhase);
  if (!busy && state.loaded === null) return null;
  const [status, word] = busy
    ? (["running", busy === "loading" ? "Loading" : "Unloading"] as const)
    : state.loaded
      ? (["done", "Loaded"] as const)
      : (["idle", "Not loaded"] as const);
  return <StatusDot status={status} label={word} />;
}

/**
 * The picked model's Load / Unload button at the bottom of the open row (T-041; a button since
 * T-053, owner mockup): "Loading m:ss" or "Unloading…" while it changes. Ollama loads and unloads
 * here (`localLoad`, so a load Send started shows too); Strata opens its Load form and stops on
 * unload, and leaves a model started in the Strata app alone. `compact` is the short button beside
 * Home's row.
 */
function LoadSwitch({
  local,
  state,
  ollamaPhase,
  compact = false,
}: {
  local: LocalModel;
  state: LoadState;
  ollamaPhase: OllamaPhase;
  compact?: boolean;
}) {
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
  const text = busy
    ? busy.kind === "loading"
      ? `Loading ${clock(now - busy.since)}`
      : "Unloading…"
    : external
      ? compact
        ? "In Strata"
        : "Started in Strata"
      : `${loaded ? "Unload" : "Load"}${compact ? "" : " model"}`;
  return (
    <Button
      size="sm"
      variant="secondary"
      busy={busy !== null}
      disabled={busy !== null || external}
      title={external ? "Started in Strata. The hub won't stop it." : `${loaded ? "Unload" : "Load"} ${local.model}`}
      // The short words don't say which model, so the name is added for a screen reader.
      aria-label={compact ? `${text} (${local.model})` : undefined}
      className={compact ? "shrink-0 tabular-nums" : "mt-1 w-full justify-center"}
      onClick={() => toggle(!loaded)}
    >
      {text}
    </Button>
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

/** One memory bar in the open row: "Graphics memory 6.1 / 12.0 GB" (in use / total) over a Meter. */
function UsageRow({ label, freeMb, totalMb }: { label: string; freeMb: number; totalMb: number }) {
  const usedMb = Math.max(0, totalMb - freeMb);
  return (
    <div className="flex flex-col gap-1">
      <span className="text-[12px] text-text-muted tabular-nums">
        {label} {gb(usedMb)} / {gb(totalMb)} GB
      </span>
      <Meter value={usedMb} max={totalMb} ariaLabel={`${label} in use`} />
    </div>
  );
}

/** The picked model's need against what's free: `room` is null without a graphics memory
 * reading. */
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

/** Polls the memory reading every 2 s while the window is visible.
 * `failed` is the last poll's outcome, so a reading that never arrives says so. */
function useMemoryWhileShown(): { memory: MemorySnapshot | null; failed: boolean } {
  const [memory, setMemory] = useState<MemorySnapshot | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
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
      const shown = document.visibilityState === "visible";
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
    return () => {
      alive = false;
      if (timer !== null) clearInterval(timer);
      document.removeEventListener("visibilitychange", update);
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
