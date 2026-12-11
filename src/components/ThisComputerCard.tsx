import { useEffect, useState } from "react";
import type { LocalSourceId } from "../chats/api";
import type { MemorySnapshot, ModelNeed } from "../system/api";
import { api } from "../system/client";
import { Card, Meter } from "../ui";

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
 * panel is shown (it's hidden below 1200px), so it costs nothing otherwise.
 */
export function ThisComputerCard({ local }: { local: LocalModel }) {
  const { memory, failed } = useMemoryWhileShown();
  const need = useModelNeed(local);
  const gpuTotal = memory?.gpus.reduce((s, g) => s + g.totalMb, 0) ?? 0;
  const gpuFree = memory?.gpus.reduce((s, g) => s + g.freeMb, 0) ?? 0;
  const gpuNames = memory?.gpus.map((g) => g.name).join(" + ");
  return (
    <Card role="region" className="flex flex-col gap-3 p-4" aria-label="This computer">
      <div className="flex flex-col gap-1">
        <h2 className="text-title text-text">This computer</h2>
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
      </div>
      {memory && (
        <>
          <p className="text-[12px] text-text-muted">Free right now</p>
          {memory.gpus.length > 0 ? (
            <FreeRow label="Graphics memory" freeMb={gpuFree} totalMb={gpuTotal} />
          ) : (
            <p className="text-[12px] text-text-secondary">{memory.gpuNote}</p>
          )}
          {memory.ramTotalMb > 0 && <FreeRow label="RAM" freeMb={memory.ramFreeMb} totalMb={memory.ramTotalMb} />}
          <div className="h-px bg-line" aria-hidden="true" />
          <NeedLine
            model={local.model}
            need={need}
            gpuFreeMb={memory.gpus.length > 0 ? gpuFree : null}
            ramFreeMb={memory.ramFreeMb}
          />
          <p className="text-[11px] text-text-muted">Updates every 2 s while shown</p>
        </>
      )}
    </Card>
  );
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
  const needMb = need.bytes / MB;
  const room = need.scope === "graphics" ? gpuFreeMb : (gpuFreeMb ?? 0) + ramFreeMb;
  const tight = room !== null && needMb > room;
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
