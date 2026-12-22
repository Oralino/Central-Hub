// Browser preview (npm run dev): the owner's one installed model, a load that takes 8 s.
import type { SavedLoad, StrataAsk, StrataLoadOptions, StrataModel, StrataRun } from "./api";

const models: StrataModel[] = [
  {
    id: "qwen4-35b-a3b-ud-iq4_xs",
    family: "qwen4-35b-a3b",
    familyTitle: "Qwen Qwen4-35B-A3B",
    model: "UD-IQ4_XS",
    needVramGb: 15.9,
    needRamGb: 20.1,
    fitGb: 32,
    images: true,
    loop: true,
  },
];
const runs = new Map<string, StrataRun>();
const listeners = new Set<(run: StrataRun) => void>();
const emit = (run: StrataRun) => {
  runs.set(run.id, run);
  listeners.forEach((l) => l(run));
};

const saved: Record<string, SavedLoad> = {};
export const strataAsks = () => Promise.resolve<StrataAsk[]>([]);
export const strataAskDecline = (request: string) => Promise.resolve(void request);
export const onStrataAsks = (cb: (asks: StrataAsk[]) => void) => {
  void cb;
  return Promise.resolve(() => {});
};
export const strataSavedLoads = () => Promise.resolve({ ...saved });
export const strataSaveLoad = (s: SavedLoad) => {
  saved[s.options.id] = s;
  return Promise.resolve();
};
export const strataModels = () => Promise.resolve(models);
export const strataRuns = () => Promise.resolve([...runs.values()]);
export const strataLoad = (o: StrataLoadOptions) => {
  const startedMs = Date.now();
  emit({ id: o.id, state: "preparing", startedMs, byHub: true, error: null });
  setTimeout(() => emit({ id: o.id, state: "starting", startedMs, byHub: true, error: null }), 1500);
  setTimeout(() => emit({ id: o.id, state: "ready", startedMs, byHub: true, error: null }), 8000);
  return Promise.resolve();
};
export const strataStop = (id: string) => {
  const run = runs.get(id);
  if (run) emit({ ...run, state: "stopped" });
  return Promise.resolve();
};
export const onStrataRun = (cb: (run: StrataRun) => void) => {
  listeners.add(cb);
  return Promise.resolve(() => void listeners.delete(cb));
};
