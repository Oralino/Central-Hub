// Browser preview (npm run dev): RAM readings like a busy PC: the hub, two job workers, a mock
// chat reply while one runs, and Ollama with a model loaded. Samples every 2 s here (5 s real).
import { devRunningReplies } from "../chats/devMock";
import type { RamNow, RamOverview, RamSample, Tracked } from "./api";

const TICK_MS = 2000;
const TOTAL = 32_610;
let t = 0;
const wave = (base: number, amp: number, k: number, i: number) =>
  Math.round(base + amp * Math.sin(i / k) + amp * 0.4 * Math.sin(i / (k * 0.37)));

/** Ended chat replies stay listed a minute, like the real sampler. */
const chats = new Map<string, Tracked & { endedAt: number | null }>();

function sampleAt(i: number, tMs: number): RamSample {
  const claude = i < 140 ? 0 : wave(250, 40, 5, i);
  const agy = i < 360 ? 0 : wave(320, 30, 4, i);
  const ollama = i < 240 ? 0 : i < 250 ? 540 * (i - 239) : 5400 + wave(0, 40, 9, i);
  return {
    tMs,
    appMb: wave(138, 6, 7, i),
    agentsMb: { ...(claude ? { claudeCode: claude } : {}), ...(agy ? { antigravity: agy } : {}) },
    localMb: ollama ? { ollama } : {},
    freeMb: TOTAL - 13_400 - ollama - claude - agy,
  };
}

function current(): RamNow {
  const i = 720 + t;
  const base = sampleAt(i, Date.now());
  const nowMs = Date.now();
  for (const [runId, run] of devRunningReplies) {
    const mb = wave(270, 30, 2, i + runId.length);
    const old = chats.get(runId);
    chats.set(runId, {
      kind: "chat",
      chatId: run.chatId,
      runId,
      label: run.tool === "antigravity" ? "Antigravity" : "Claude Code",
      provider: run.tool === "antigravity" ? "antigravity" : "claude",
      mb,
      peakMb: Math.max(old?.peakMb ?? 0, mb + 60),
      running: true,
      endedAt: null,
    });
  }
  for (const [runId, c] of chats) {
    if (devRunningReplies.has(runId)) continue;
    c.endedAt ??= nowMs;
    Object.assign(c, { mb: 0, running: false });
    if (nowMs - c.endedAt > 60_000) chats.delete(runId);
  }
  const chatMb = [...chats.values()].reduce((s, c) => s + c.mb, 0);
  const agents: Tracked[] = [
    {
      kind: "agent",
      jobId: "job-042",
      agentId: "a1",
      label: "Backend #1",
      provider: "claudeCode",
      mb: base.agentsMb.claudeCode ?? 0,
      peakMb: 351,
      running: true,
    },
    {
      kind: "agent",
      jobId: "job-042",
      agentId: "orchestrator",
      label: "Assistant",
      provider: "claudeCode",
      mb: wave(196, 12, 6, i),
      peakMb: 224,
      running: true,
    },
  ];
  const agentsMb: Record<string, number> = {};
  for (const a of [...agents, ...chats.values()]) agentsMb[a.provider] = (agentsMb[a.provider] ?? 0) + a.mb;
  return {
    sample: { ...base, agentsMb, freeMb: base.freeMb - chatMb },
    appPeakMb: 168,
    appBudgetMb: 200,
    tracked: [...agents, ...[...chats.values()].map(({ endedAt: _, ...c }) => c)],
    local: [{ provider: "ollama", models: ["qwen3:14b"], mb: base.localMb.ollama ?? 0 }],
    ramTotalMb: TOTAL,
    supported: true,
  };
}

export const ramOverview = (): Promise<RamOverview> => {
  const end = Date.now();
  const history = Array.from({ length: 720 }, (_, k) => sampleAt(k, end - (720 - k) * 5000));
  return Promise.resolve({ now: current(), history });
};

export const onRamSample = (handler: (now: RamNow) => void): Promise<() => void> => {
  const id = setInterval(() => {
    t += 1;
    handler(current());
  }, TICK_MS);
  return Promise.resolve(() => clearInterval(id));
};
