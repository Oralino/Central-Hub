// The load settings of a Strata model, one line each (T-160). Rendered by the Roster's member form and
// by StrataLoadDialog, so both always offer the same choices; the caller keeps and saves the value.
import { useEffect, useState, type ReactNode } from "react";
import { api as systemApi } from "../system/client";
import type { MemorySnapshot } from "../system/api";
import { Toggle, inputClass } from "../ui";
import type { SavedLoad, StrataContext, StrataDrafting, StrataLoadOptions, StrataModel } from "./api";

const CONTEXTS: StrataContext[] = ["32k", "64k", "128k", "256k"];
const DRAFTING: Record<StrataDrafting, string> = {
  auto: "Auto (recommended)",
  mtp: "MTP",
  dflash2: "DFlash2",
  dfly: "DFly",
  off: "Off",
};

/** This PC's free memory, read once when the caller mounts; null until then or when it can't be read. */
export function useFreeMemory(): MemorySnapshot | null {
  const [memory, setMemory] = useState<MemorySnapshot | null>(null);
  useEffect(() => {
    let alive = true;
    systemApi
      .systemMemory()
      .then((m) => alive && setMemory(m))
      .catch(() => undefined);
    return () => void (alive = false);
  }, []);
  return memory;
}

/** A setting's name and a few words about it, with its control at the end of the line. */
export function LoadRow({ name, hint, children }: { name: string; hint: string; children: ReactNode }) {
  return (
    <div className="flex min-h-11 items-center justify-between gap-3 border-t border-line py-1.5">
      <div className="min-w-0">
        <div className="text-[12px] text-text">{name}</div>
        <div className="text-[11px] text-text-muted">{hint}</div>
      </div>
      {children}
    </div>
  );
}

export function LoadRows({
  model,
  value,
  onChange,
  inDialog = false,
}: {
  model: StrataModel;
  value: SavedLoad;
  onChange: (next: SavedLoad) => void;
  /** One column, with "by itself" last: there the question is this load, not the next ones. */
  inDialog?: boolean;
}) {
  const { options } = value;
  const set = (change: Partial<StrataLoadOptions>) => onChange({ ...value, options: { ...options, ...change } });
  const auto = (
    <LoadRow
      name={inDialog ? "Load by itself from now on" : "Load by itself"}
      hint={inDialog ? "Agents then don't ask you" : "Off: Central asks you each time"}
    >
      <Toggle checked={value.auto} aria-label="Load by itself" onChange={(on) => onChange({ ...value, auto: on })} />
    </LoadRow>
  );
  return (
    <div className={inDialog ? "flex flex-col" : "grid grid-cols-[repeat(auto-fit,minmax(16rem,1fr))] gap-x-8"}>
      {!inDialog && auto}
      <LoadRow name="Context" hint="How much it can keep in mind">
        <div className="w-44 shrink-0">
          <select
            aria-label="Context"
            value={options.context}
            onChange={(e) => set({ context: e.target.value as StrataContext })}
            className={inputClass({ size: "sm" })}
          >
            {CONTEXTS.map((c) => (
              <option key={c} value={c}>
                {c.toUpperCase()}
              </option>
            ))}
          </select>
        </div>
      </LoadRow>
      <LoadRow name="Leave room for my work" hint="Off: full performance">
        <Toggle
          checked={options.leaveRoom}
          aria-label="Leave room for my work"
          onChange={(leaveRoom) => set({ leaveRoom })}
        />
      </LoadRow>
      <LoadRow name="Drafting" hint="Guesses ahead to answer faster">
        <div className="w-44 shrink-0">
          <select
            aria-label="Drafting"
            value={options.drafting}
            onChange={(e) => set({ drafting: e.target.value as StrataDrafting })}
            className={inputClass({ size: "sm" })}
          >
            {(Object.keys(DRAFTING) as StrataDrafting[]).map((d) => (
              <option key={d} value={d}>
                {DRAFTING[d]}
              </option>
            ))}
          </select>
        </div>
      </LoadRow>
      {model.loop && (
        <LoadRow name="Loop twice" hint="Slower, better answers with less thinking">
          <Toggle checked={options.loop} aria-label="Loop twice" onChange={(loop) => set({ loop })} />
        </LoadRow>
      )}
      {model.images && (
        <LoadRow name="Read pictures" hint="Lets it look at images">
          <Toggle checked={options.vision} aria-label="Read pictures" onChange={(vision) => set({ vision })} />
        </LoadRow>
      )}
      {inDialog && auto}
    </div>
  );
}
