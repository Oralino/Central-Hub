// In-memory stand-in for the T-193 / T-195 API providers commands in `npm run dev` without Tauri.
// Exposes realistic catalog entries, keys, stepped model lists, Central API ranking and live
// `api-providers-changed` notifications so the page, Central API tab and model menu stay in sync.
import type { LocalSource } from "../chats/api";
import type {
  ApiProvidersSnapshot,
  ApiQuotaSnapshot,
  ApiRankingSnapshot,
  ApiRoutingMode,
  AutoItemInput,
  AutoItemView,
  CatalogProvider,
  Compression,
  CompressionLevel,
  EntryView,
  KeyView,
  OwnLimit,
  ProviderModel,
  ProviderState,
  QuotaBudget,
  QuotaBudgetRow,
  QuotaEntryView,
  QuotaKeyView,
  QuotaLimit,
  QuotaModelView,
  RankingRow,
} from "./api";
import { canRankingRowAnswer, formatContextWindow } from "./display";

const pause = <T>(v: T, ms = 110) => new Promise<T>((r) => setTimeout(() => r(v), ms));
const pauseReject = (msg: string, ms = 220) => new Promise<never>((_, rej) => setTimeout(() => rej(msg), ms));
const now = Date.now();
const min = 60_000;

const CATALOG: CatalogProvider[] = [
  // Connected in the initial sample
  {
    id: "google",
    name: "Google AI Studio",
    keyUrl: "https://aistudio.google.com/apikey",
    docsUrl: "https://ai.google.dev/gemini-api/docs",
    keyless: false,
    freeTier: true,
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    fields: [],
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    keyUrl: "https://openrouter.ai/settings/keys",
    docsUrl: "https://openrouter.ai/docs",
    keyless: false,
    freeTier: true,
    baseUrl: "https://openrouter.ai/api/v1",
    fields: [],
  },
  {
    id: "cloudflare",
    name: "Cloudflare",
    keyUrl: "https://dash.cloudflare.com/profile/api-tokens",
    docsUrl: "https://developers.cloudflare.com/workers-ai",
    keyless: false,
    freeTier: true,
    baseUrl: "https://api.cloudflare.com/client/v4/accounts/{account_id}/ai/v1",
    fields: ["account_id"],
  },
  {
    id: "cerebras",
    name: "Cerebras",
    keyUrl: "https://cloud.cerebras.ai/platform",
    docsUrl: "https://inference-docs.cerebras.ai",
    keyless: false,
    freeTier: true,
    baseUrl: "https://api.cerebras.ai/v1",
    fields: [],
  },
  {
    id: "nvidia",
    name: "NVIDIA NIM",
    keyUrl: "https://build.nvidia.com/settings/api-keys",
    docsUrl: "https://docs.api.nvidia.com/nim",
    keyless: false,
    freeTier: true,
    baseUrl: "https://integrate.api.nvidia.com/v1",
    fields: [],
  },
  {
    id: "zai",
    name: "Z.ai",
    keyUrl: "https://z.ai/manage-apikey/apikey-list",
    docsUrl: "https://docs.z.ai",
    keyless: false,
    freeTier: true,
    baseUrl: "https://api.z.ai/api/paas/v4",
    fields: [],
  },
  // Free tier (unadded)
  {
    id: "groq",
    name: "Groq",
    keyUrl: "https://console.groq.com/keys",
    docsUrl: "https://console.groq.com/docs",
    keyless: false,
    freeTier: true,
    baseUrl: "https://api.groq.com/openai/v1",
    fields: [],
  },
  {
    id: "sambanova",
    name: "SambaNova",
    keyUrl: "https://cloud.sambanova.ai/apis",
    docsUrl: "https://docs.sambanova.ai",
    keyless: false,
    freeTier: true,
    baseUrl: "https://api.sambanova.ai/v1",
    fields: [],
  },
  {
    id: "github",
    name: "GitHub Models",
    keyUrl: "https://github.com/settings/tokens",
    docsUrl: "https://docs.github.com/en/github-models",
    keyless: false,
    freeTier: true,
    baseUrl: "https://models.github.ai/inference",
    fields: [],
  },
  {
    id: "huggingface",
    name: "Hugging Face",
    keyUrl: "https://huggingface.co/settings/tokens",
    docsUrl: "https://huggingface.co/docs/inference-providers",
    keyless: false,
    freeTier: true,
    baseUrl: "https://router.huggingface.co/v1",
    fields: [],
  },
  {
    id: "mistral",
    name: "Mistral",
    keyUrl: "https://console.mistral.ai/api-keys",
    docsUrl: "https://docs.mistral.ai",
    keyless: false,
    freeTier: true,
    baseUrl: "https://api.mistral.ai/v1",
    fields: [],
  },
  {
    id: "cohere",
    name: "Cohere",
    keyUrl: "https://dashboard.cohere.com/api-keys",
    docsUrl: "https://docs.cohere.com",
    keyless: false,
    freeTier: true,
    baseUrl: "https://api.cohere.ai/compatibility/v1",
    fields: [],
  },
  {
    id: "modelscope",
    name: "ModelScope",
    keyUrl: "https://modelscope.cn/my/myaccesstoken",
    docsUrl: "https://modelscope.cn/docs",
    keyless: false,
    freeTier: true,
    baseUrl: "https://api-inference.modelscope.cn/v1",
    fields: [],
  },
  {
    id: "chutes",
    name: "Chutes",
    keyUrl: "https://chutes.ai/app/api",
    docsUrl: "https://chutes.ai/docs",
    keyless: false,
    freeTier: true,
    baseUrl: "https://llm.chutes.ai/v1",
    fields: [],
  },
  {
    id: "pollinations",
    name: "Pollinations",
    keyUrl: "https://pollinations.ai",
    docsUrl: "https://pollinations.ai",
    keyless: true,
    freeTier: true,
    baseUrl: "https://text.pollinations.ai/openai",
    fields: [],
  },
  {
    id: "giteeai",
    name: "Gitee AI",
    keyUrl: "https://ai.gitee.com/dashboard/settings/tokens",
    docsUrl: "https://ai.gitee.com/docs",
    keyless: false,
    freeTier: true,
    baseUrl: "https://ai.gitee.com/v1",
    fields: [],
  },
  // More providers (unadded)
  {
    id: "deepseek",
    name: "DeepSeek",
    keyUrl: "https://platform.deepseek.com/api_keys",
    docsUrl: "https://api-docs.deepseek.com",
    keyless: false,
    freeTier: false,
    baseUrl: "https://api.deepseek.com/v1",
    fields: [],
  },
  {
    id: "together",
    name: "Together AI",
    keyUrl: "https://api.together.xyz/settings/api-keys",
    docsUrl: "https://docs.together.ai",
    keyless: false,
    freeTier: false,
    baseUrl: "https://api.together.xyz/v1",
    fields: [],
  },
  {
    id: "fireworks",
    name: "Fireworks AI",
    keyUrl: "https://fireworks.ai/account/api-keys",
    docsUrl: "https://docs.fireworks.ai",
    keyless: false,
    freeTier: false,
    baseUrl: "https://api.fireworks.ai/inference/v1",
    fields: [],
  },
  {
    id: "perplexity",
    name: "Perplexity",
    keyUrl: "https://www.perplexity.ai/settings/api",
    docsUrl: "https://docs.perplexity.ai",
    keyless: false,
    freeTier: false,
    baseUrl: "https://api.perplexity.ai",
    fields: [],
  },
  {
    id: "xai",
    name: "xAI",
    keyUrl: "https://console.x.ai",
    docsUrl: "https://docs.x.ai",
    keyless: false,
    freeTier: false,
    baseUrl: "https://api.x.ai/v1",
    fields: [],
  },
  {
    id: "deepinfra",
    name: "DeepInfra",
    keyUrl: "https://deepinfra.com/dash/api_keys",
    docsUrl: "https://deepinfra.com/docs",
    keyless: false,
    freeTier: false,
    baseUrl: "https://api.deepinfra.com/v1/openai",
    fields: [],
  },
  {
    id: "novita",
    name: "Novita AI",
    keyUrl: "https://novita.ai/settings/key-management",
    docsUrl: "https://novita.ai/docs",
    keyless: false,
    freeTier: false,
    baseUrl: "https://api.novita.ai/v3/openai",
    fields: [],
  },
  {
    id: "nebius",
    name: "Nebius",
    keyUrl: "https://studio.nebius.com/settings/api-keys",
    docsUrl: "https://docs.nebius.com",
    keyless: false,
    freeTier: false,
    baseUrl: "https://api.studio.nebius.com/v1",
    fields: [],
  },
  {
    id: "moonshot",
    name: "Moonshot AI",
    keyUrl: "https://platform.moonshot.ai/console/api-keys",
    docsUrl: "https://platform.moonshot.ai/docs",
    keyless: false,
    freeTier: false,
    baseUrl: "https://api.moonshot.ai/v1",
    fields: [],
  },
  {
    id: "siliconflow",
    name: "SiliconFlow",
    keyUrl: "https://cloud.siliconflow.com/account/ak",
    docsUrl: "https://docs.siliconflow.com",
    keyless: false,
    freeTier: false,
    baseUrl: "https://api.siliconflow.com/v1",
    fields: [],
  },
  {
    id: "qwen",
    name: "Alibaba Cloud",
    keyUrl: "https://dashscope.console.aliyun.com/apiKey",
    docsUrl: "https://www.alibabacloud.com/help/en/model-studio",
    keyless: false,
    freeTier: false,
    baseUrl: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
    fields: [],
  },
  {
    id: "hyperbolic",
    name: "Hyperbolic",
    keyUrl: "https://app.hyperbolic.xyz/settings",
    docsUrl: "https://docs.hyperbolic.xyz",
    keyless: false,
    freeTier: false,
    baseUrl: "https://api.hyperbolic.xyz/v1",
    fields: [],
  },
];

function makeOpenRouterModels(): ProviderModel[] {
  const featured: ProviderModel[] = [
    { id: "qwen/qwen3-coder:free", contextWindow: 256_000, tools: true, free: true, enabled: true },
    { id: "deepseek/deepseek-r1:free", contextWindow: 128_000, tools: false, free: true, enabled: true },
    { id: "meta-llama/llama-4-maverick:free", contextWindow: 256_000, tools: true, free: true, enabled: true },
    { id: "google/gemma-4-27b-it:free", contextWindow: 128_000, tools: false, free: true, enabled: true },
    { id: "mistralai/devstral-small:free", contextWindow: 128_000, tools: true, free: true, enabled: true },
  ];
  const extras: ProviderModel[] = Array.from({ length: 65 }, (_, i) => ({
    id: `openrouter/model-${String(i + 1).padStart(2, "0")}`,
    contextWindow: i % 3 === 0 ? 128_000 : 64_000,
    tools: i % 2 === 0,
    enabled: i < 9,
  }));
  return [...featured, ...extras];
}

const mockModels = new Map<string, ProviderModel[]>([
  [
    "google",
    [
      { id: "gemini-3.5-flash", contextWindow: 1_000_000, tools: true, enabled: true },
      { id: "gemini-3.1-flash-lite", contextWindow: 1_000_000, tools: true, enabled: true },
      { id: "gemma-4-27b-it", contextWindow: 128_000, tools: false, enabled: true },
      { id: "gemini-2.5-flash", contextWindow: 1_000_000, tools: true, enabled: false },
    ],
  ],
  ["openrouter", makeOpenRouterModels()],
  [
    "cloudflare",
    [
      { id: "@cf/openai/gpt-oss-120b", contextWindow: 128_000, tools: true, enabled: true },
      { id: "@cf/meta/llama-4-scout-17b", contextWindow: 128_000, tools: true, enabled: true },
      { id: "@cf/qwen/qwen3-32b", contextWindow: 64_000, tools: true, enabled: true },
    ],
  ],
  [
    "cerebras",
    [
      { id: "qwen-3.5-480b", contextWindow: 128_000, tools: true, enabled: true },
      { id: "llama-4-scout-17b", contextWindow: 128_000, tools: true, enabled: true },
    ],
  ],
  [
    "nvidia",
    [
      { id: "nemotron-3-super-120b", contextWindow: 128_000, tools: true, enabled: true },
      { id: "deepseek-ai/deepseek-v3", contextWindow: 128_000, tools: true, enabled: true },
    ],
  ],
  [
    "zai",
    [
      { id: "glm-4.7-flash", contextWindow: 128_000, tools: true, enabled: true },
      { id: "glm-4.5-air", contextWindow: 128_000, tools: true, enabled: false },
    ],
  ],
  [
    "pollinations",
    [
      { id: "openai-fast", contextWindow: 128_000, tools: true, enabled: true },
      { id: "mistral-small", contextWindow: 64_000, tools: true, enabled: true },
    ],
  ],
]);

let mockEntries: EntryView[] = [
  {
    id: "google",
    name: "Google AI Studio",
    enabled: true,
    fields: {},
    keyless: false,
    keys: [
      {
        id: "k-gem-1",
        label: "Personal",
        masked: "••••3pdA",
        enabled: true,
        state: "working",
        detail: null,
        checkedAt: now - 4 * min,
        retryAt: null,
      },
      {
        id: "k-gem-2",
        label: "Second project",
        masked: "••••k9Zt",
        enabled: true,
        state: "limited",
        detail: "Limit reached",
        checkedAt: now - 4 * min,
        retryAt: now + 71 * min,
      },
    ],
    state: "working",
    detail: null,
    modelCount: 4,
    modelsOn: 3,
    checkedAt: now - 4 * min,
    retryAt: null,
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    enabled: true,
    fields: {},
    keyless: false,
    keys: [
      {
        id: "k-or-1",
        label: "Default",
        masked: "••••8f1Q",
        enabled: true,
        state: "working",
        detail: null,
        checkedAt: now - 4 * min,
        retryAt: null,
      },
    ],
    state: "working",
    detail: null,
    modelCount: 70,
    modelsOn: 14,
    checkedAt: now - 4 * min,
    retryAt: null,
  },
  {
    id: "cloudflare",
    name: "Cloudflare",
    enabled: true,
    fields: { account_id: "cf84a19d2b0c4e12" },
    keyless: false,
    keys: [
      {
        id: "k-cf-1",
        label: "Workers AI",
        masked: "••••1c7M",
        enabled: true,
        state: "working",
        detail: null,
        checkedAt: now - 4 * min,
        retryAt: null,
      },
    ],
    state: "working",
    detail: null,
    modelCount: 3,
    modelsOn: 3,
    checkedAt: now - 4 * min,
    retryAt: null,
  },
  {
    id: "cerebras",
    name: "Cerebras",
    enabled: true,
    fields: {},
    keyless: false,
    keys: [
      {
        id: "k-cer-1",
        label: "Default",
        masked: "••••9a2X",
        enabled: true,
        state: "failed",
        detail: "Key refused",
        checkedAt: now - 4 * min,
        retryAt: null,
      },
    ],
    state: "failed",
    detail: "Key refused",
    modelCount: 2,
    modelsOn: 2,
    checkedAt: now - 4 * min,
    retryAt: null,
  },
  {
    id: "nvidia",
    name: "NVIDIA NIM",
    enabled: true,
    fields: {},
    keyless: false,
    keys: [
      {
        id: "k-nv-1",
        label: "Default",
        masked: "••••5b0W",
        enabled: true,
        state: "limited",
        detail: "Limit reached",
        checkedAt: now - 4 * min,
        retryAt: now + 18 * min,
      },
    ],
    state: "limited",
    detail: "Limit reached",
    modelCount: 2,
    modelsOn: 2,
    checkedAt: now - 4 * min,
    retryAt: now + 18 * min,
  },
  {
    id: "zai",
    name: "Z.ai",
    enabled: false,
    fields: {},
    keyless: false,
    keys: [
      {
        id: "k-zai-1",
        label: "Default",
        masked: "••••7d4R",
        enabled: true,
        state: "off",
        detail: null,
        checkedAt: now - 30 * min,
        retryAt: null,
      },
    ],
    state: "off",
    detail: null,
    modelCount: 2,
    modelsOn: 1,
    checkedAt: now - 30 * min,
    retryAt: null,
  },
  {
    id: "pollinations",
    name: "Pollinations",
    enabled: true,
    fields: {},
    keyless: true,
    keys: [],
    state: "working",
    detail: null,
    modelCount: 2,
    modelsOn: 2,
    checkedAt: now - 4 * min,
    retryAt: null,
  },
];

let mockAuto: AutoItemInput[] = [
  { entryId: "cerebras", model: "qwen-3.5-480b", enabled: true },
  { entryId: "google", model: "gemini-3.5-flash", enabled: true },
  { entryId: "cloudflare", model: "@cf/openai/gpt-oss-120b", enabled: true },
  { entryId: "nvidia", model: "nemotron-3-super-120b", enabled: true },
  { entryId: "openrouter", model: "qwen/qwen3-coder:free", enabled: true },
];

let mockRoutingMode: ApiRoutingMode = "best";

/** Sample quality, reliability, speed and quotaLeft shares for devMock ranking rows. */
const MOCK_METRICS: Record<
  string,
  { quality: number | null; reliability: number | null; speed: number | null; quotaLeft: number | null }
> = {
  "google/gemini-3.5-flash": { quality: 0.9, reliability: 0.8, speed: 0.5, quotaLeft: 0.72 },
  "cloudflare/@cf/openai/gpt-oss-120b": { quality: 0.6, reliability: 0.98, speed: 0.95, quotaLeft: 0.8 },
  "openrouter/qwen/qwen3-coder:free": { quality: 0.74, reliability: null, speed: null, quotaLeft: 0.9 },
  "google/gemini-3.1-flash-lite": { quality: 0.95, reliability: 0.95, speed: 0.6, quotaLeft: 0.05 },
  "google/gemma-4-27b-it": { quality: null, reliability: 0.9, speed: 0.7, quotaLeft: null },
  "nvidia/nemotron-3-super-120b": { quality: 0.82, reliability: 0.91, speed: 0.66, quotaLeft: null },
  "cerebras/qwen-3.5-480b": { quality: 0.8, reliability: 0.7, speed: 0.88, quotaLeft: null },
  "openrouter/deepseek/deepseek-r1:free": { quality: 0.81, reliability: 0.84, speed: 0.42, quotaLeft: 0.65 },
  "openrouter/meta-llama/llama-4-maverick:free": { quality: 0.72, reliability: 0.88, speed: 0.62, quotaLeft: 0.65 },
  "cloudflare/@cf/meta/llama-4-scout-17b": { quality: 0.54, reliability: 0.96, speed: 0.92, quotaLeft: 0.8 },
  "pollinations/openai-fast": { quality: 0.52, reliability: 0.85, speed: 0.76, quotaLeft: null },
};

/** Computes T-195 ranking rows for the active mode (Best or Fastest) from live mock entries/models. */
function buildMockRankingRows(mode: "best" | "fastest"): RankingRow[] {
  const [wQ, wR, wS] = mode === "fastest" ? [0.15, 0.25, 0.6] : [0.5, 0.3, 0.2];
  const rows: RankingRow[] = [];
  for (const rawEntry of mockEntries) {
    const entry = recomputeEntry(rawEntry);
    if (!entry.enabled || entry.state === "off") continue;
    const enabledModels = (mockModels.get(entry.id) ?? []).filter((m) => m.enabled);
    for (let i = 0; i < enabledModels.length; i++) {
      const m = enabledModels[i];
      const key = `${entry.id}/${m.id}`;
      const preset = MOCK_METRICS[key] ?? {
        quality: i % 5 === 0 ? null : Math.max(0.32, 0.68 - i * 0.03),
        reliability: i % 4 === 0 ? null : Math.max(0.6, 0.9 - (i % 5) * 0.05),
        speed: i % 4 === 0 ? null : Math.max(0.45, 0.82 - (i % 6) * 0.06),
        quotaLeft: null,
      };
      const q = preset.quality ?? 0.35;
      const r = preset.reliability ?? 0.5;
      const s = preset.speed ?? 0.5;
      const quotaFactor =
        preset.quotaLeft !== null && preset.quotaLeft < 0.2 ? 0.5 + 0.5 * (Math.max(0, preset.quotaLeft) / 0.2) : 1;
      const score = (wQ * q + wR * r + wS * s) * quotaFactor;
      rows.push({
        entryId: entry.id,
        entryName: entry.name,
        model: m.id,
        quality: preset.quality,
        reliability: preset.reliability,
        speed: preset.speed,
        quotaLeft: preset.quotaLeft,
        score,
        state: entry.state,
        detail: entry.detail,
        retryAt: entry.retryAt,
        next: false,
      });
    }
  }
  rows.sort((a, b) => {
    const aOk = canRankingRowAnswer(a) ? 0 : 1;
    const bOk = canRankingRowAnswer(b) ? 0 : 1;
    if (aOk !== bOk) return aOk - bOk;
    return b.score - a.score;
  });
  const firstAnswerable = rows.find(canRankingRowAnswer);
  if (firstAnswerable) firstAnswerable.next = true;
  return rows;
}

const listeners = new Set<() => void>();
const notify = () => listeners.forEach((fn) => fn());
let keySeq = 10;

function recomputeEntry(entry: EntryView): EntryView {
  const models = mockModels.get(entry.id) ?? [];
  const modelsOn = models.filter((m) => m.enabled).length;
  if (!entry.enabled) {
    return { ...entry, state: "off", detail: null, retryAt: null, modelCount: models.length, modelsOn };
  }
  if (entry.keyless) {
    return { ...entry, state: "working", detail: null, retryAt: null, modelCount: models.length, modelsOn };
  }
  const active = entry.keys.filter((k) => k.enabled);
  let state: ProviderState = "off";
  let detail: string | null = null;
  let retryAt: number | null = null;
  if (active.some((k) => k.state === "working")) {
    state = "working";
  } else if (active.some((k) => k.state === "limited")) {
    state = "limited";
    const first = active.find((k) => k.state === "limited");
    detail = first?.detail ?? "Limit reached";
    retryAt = first?.retryAt ?? null;
  } else if (active.some((k) => k.state === "failed")) {
    state = "failed";
    detail = active.find((k) => k.state === "failed")?.detail ?? "Key refused";
  } else if (active.some((k) => k.state === "unchecked")) {
    state = "unchecked";
  }
  return { ...entry, state, detail, retryAt, modelCount: models.length, modelsOn };
}

function buildAutoViews(): AutoItemView[] {
  let pickedNext = false;
  return mockAuto.map((item) => {
    const entry = mockEntries.find((e) => e.id === item.entryId);
    if (!item.enabled || !entry || !entry.enabled) {
      return { ...item, state: "off", detail: null, next: false, retryAt: null };
    }
    const next = !pickedNext && (entry.state === "working" || entry.state === "unchecked");
    if (next) pickedNext = true;
    return {
      ...item,
      state: entry.state,
      detail: entry.detail,
      next,
      retryAt: entry.retryAt,
    };
  });
}

function clone<T>(v: T): T {
  return JSON.parse(JSON.stringify(v)) as T;
}

function maskKey(raw: string): string {
  const last4 = raw.trim().slice(-4) || "0000";
  return `••••${last4}`;
}

function defaultModelsFor(id: string): ProviderModel[] {
  const existing = mockModels.get(id);
  if (existing) return existing;
  const created: ProviderModel[] = [
    { id: `${id}-flagship`, contextWindow: 128_000, tools: true, enabled: true },
    { id: `${id}-fast`, contextWindow: 128_000, tools: true, enabled: true },
    { id: `${id}-lite`, contextWindow: 32_000, tools: false, enabled: false },
  ];
  mockModels.set(id, created);
  return created;
}

/** Builds the `router` LocalSource for `src/chats/devMock.ts` from the live mock state. */
export function mockRouterSource(): LocalSource {
  const activeEntries = mockEntries.filter((e) => e.enabled && e.state !== "off");
  const models: LocalSource["models"] = [];
  const modelDetails: Record<string, string> = {};

  if (activeEntries.length > 0) {
    models.push({ id: "auto", label: "Central API", efforts: [] });
    modelDetails.auto = { best: "Auto: best model", fastest: "Auto: fastest model", order: "Auto: my order" }[
      mockRoutingMode
    ];
  }

  for (const entry of activeEntries) {
    const list = (mockModels.get(entry.id) ?? []).filter((m) => m.enabled);
    for (const m of list) {
      const fullId = `${entry.id}/${m.id}`;
      models.push({
        id: fullId,
        label: m.id,
        efforts: [],
        group: { id: entry.id, name: entry.name },
      });
      const ctx = formatContextWindow(m.contextWindow);
      if (ctx) modelDetails[fullId] = ctx;
    }
  }

  return {
    id: "router",
    label: "Central API",
    hint: "api",
    models,
    note: models.length === 0 ? "No API providers connected." : null,
    engines: ["claudeCode", "plain"],
    toolsNote: null,
    modelDetails,
  };
}

export const apiProviders = (): Promise<ApiProvidersSnapshot> =>
  pause(clone({ catalog: CATALOG, entries: mockEntries.map(recomputeEntry), auto: buildAutoViews() }));

export const connectApiProvider = (
  id: string,
  fields: Record<string, string>,
  key: string | null,
): Promise<EntryView> => {
  const cat = CATALOG.find((c) => c.id === id);
  if (!cat) return Promise.reject(`Unknown provider "${id}".`);
  for (const f of cat.fields) {
    if (!fields[f]?.trim()) return Promise.reject(`Enter a value for ${f}.`);
  }
  if (!cat.keyless) {
    const raw = key?.trim() ?? "";
    if (raw.length < 4 || raw.toLowerCase().includes("bad")) {
      return pauseReject(`${cat.name} refused that key (401). Check it and try again.`, 220);
    }
  }
  const models = defaultModelsFor(id);
  const checkedAt = Date.now();
  const keys: KeyView[] = cat.keyless
    ? []
    : [
        {
          id: `k-${++keySeq}`,
          label: "Default",
          masked: maskKey(key ?? ""),
          enabled: true,
          state: "working",
          detail: null,
          checkedAt,
          retryAt: null,
        },
      ];
  const entry = recomputeEntry({
    id: cat.id,
    name: cat.name,
    enabled: true,
    fields: { ...fields },
    keyless: cat.keyless,
    keys,
    state: "working",
    detail: null,
    modelCount: models.length,
    modelsOn: models.filter((m) => m.enabled).length,
    checkedAt,
    retryAt: null,
  });
  mockEntries = [...mockEntries.filter((e) => e.id !== id), entry];
  const firstOn = models.find((m) => m.enabled && m.tools) ?? models.find((m) => m.enabled);
  if (firstOn && !mockAuto.some((a) => a.entryId === id && a.model === firstOn.id)) {
    mockAuto = [...mockAuto, { entryId: id, model: firstOn.id, enabled: true }];
  }
  notify();
  return pause(clone(entry), 240);
};

export const setApiProviderEnabled = (id: string, enabled: boolean): Promise<EntryView> => {
  const idx = mockEntries.findIndex((e) => e.id === id);
  if (idx < 0) return Promise.reject(`Provider "${id}" is not connected.`);
  const updated = recomputeEntry({ ...mockEntries[idx], enabled });
  mockEntries[idx] = updated;
  notify();
  return pause(clone(updated));
};

export const removeApiProvider = (id: string): Promise<void> => {
  mockEntries = mockEntries.filter((e) => e.id !== id);
  mockAuto = mockAuto.filter((a) => a.entryId !== id);
  notify();
  return pause(undefined);
};

export const addApiKey = (id: string, label: string | null, key: string): Promise<EntryView> => {
  const idx = mockEntries.findIndex((e) => e.id === id);
  if (idx < 0) return Promise.reject(`Provider "${id}" is not connected.`);
  const raw = key.trim();
  if (raw.length < 4 || raw.toLowerCase().includes("bad")) {
    return pauseReject(`${mockEntries[idx].name} refused that key (401). Check it and try again.`, 220);
  }
  const nextKey: KeyView = {
    id: `k-${++keySeq}`,
    label: label?.trim() || `Key ${mockEntries[idx].keys.length + 1}`,
    masked: maskKey(raw),
    enabled: true,
    state: "working",
    detail: null,
    checkedAt: Date.now(),
    retryAt: null,
  };
  const updated = recomputeEntry({ ...mockEntries[idx], keys: [...mockEntries[idx].keys, nextKey] });
  mockEntries[idx] = updated;
  notify();
  return pause(clone(updated), 200);
};

export const updateApiKey = (id: string, keyId: string, label: string, enabled: boolean): Promise<EntryView> => {
  const idx = mockEntries.findIndex((e) => e.id === id);
  if (idx < 0) return Promise.reject(`Provider "${id}" is not connected.`);
  const keys = mockEntries[idx].keys.map((k) =>
    k.id === keyId
      ? {
          ...k,
          label: label.trim() || k.label,
          enabled,
          state: enabled ? (k.state === "off" ? "working" : k.state) : ("off" as const),
        }
      : k,
  );
  const updated = recomputeEntry({ ...mockEntries[idx], keys });
  mockEntries[idx] = updated;
  notify();
  return pause(clone(updated));
};

export const removeApiKey = (id: string, keyId: string): Promise<EntryView> => {
  const idx = mockEntries.findIndex((e) => e.id === id);
  if (idx < 0) return Promise.reject(`Provider "${id}" is not connected.`);
  const keys = mockEntries[idx].keys.filter((k) => k.id !== keyId);
  const updated = recomputeEntry({ ...mockEntries[idx], keys });
  mockEntries[idx] = updated;
  notify();
  return pause(clone(updated));
};

export const orderApiKeys = (id: string, keyIds: string[]): Promise<EntryView> => {
  const idx = mockEntries.findIndex((e) => e.id === id);
  if (idx < 0) return Promise.reject(`Provider "${id}" is not connected.`);
  const byId = new Map(mockEntries[idx].keys.map((k) => [k.id, k]));
  const ordered = keyIds.map((kid) => byId.get(kid)).filter((k): k is KeyView => Boolean(k));
  const rest = mockEntries[idx].keys.filter((k) => !keyIds.includes(k.id));
  const updated = recomputeEntry({ ...mockEntries[idx], keys: [...ordered, ...rest] });
  mockEntries[idx] = updated;
  notify();
  return pause(clone(updated));
};

export const checkApiProvider = (id: string): Promise<EntryView> => {
  const idx = mockEntries.findIndex((e) => e.id === id);
  if (idx < 0) return Promise.reject(`Provider "${id}" is not connected.`);
  const checkedAt = Date.now();
  const keys = mockEntries[idx].keys.map((k) => (k.enabled ? { ...k, checkedAt } : k));
  const updated = recomputeEntry({ ...mockEntries[idx], checkedAt, keys });
  mockEntries[idx] = updated;
  notify();
  return pause(clone(updated), 260);
};

export const apiProviderModels = (id: string): Promise<ProviderModel[]> => pause(clone(defaultModelsFor(id)));

export const setApiModels = (id: string, models: string[], enabled: boolean): Promise<EntryView> => {
  const idx = mockEntries.findIndex((e) => e.id === id);
  if (idx < 0) return Promise.reject(`Provider "${id}" is not connected.`);
  const set = new Set(models);
  const list = defaultModelsFor(id).map((m) => (set.has(m.id) ? { ...m, enabled } : m));
  mockModels.set(id, list);
  const updated = recomputeEntry(mockEntries[idx]);
  mockEntries[idx] = updated;
  notify();
  return pause(clone(updated));
};

export const setApiAuto = (items: AutoItemInput[]): Promise<void> => {
  mockAuto = clone(items);
  notify();
  return pause(undefined);
};

export const apiRanking = (): Promise<ApiRankingSnapshot> => {
  const qualityAt = now - 3 * HOUR_MS;
  if (mockRoutingMode === "order") {
    return pause(clone({ mode: "order" as const, rows: [], qualityAt }));
  }
  return pause(clone({ mode: mockRoutingMode, rows: buildMockRankingRows(mockRoutingMode), qualityAt }));
};

export const setApiRouting = (mode: ApiRoutingMode): Promise<ApiRankingSnapshot> => {
  mockRoutingMode = mode;
  notify();
  return apiRanking();
};

export const onApiProvidersChanged = (handler: () => void) => {
  listeners.add(handler);
  return Promise.resolve(() => void listeners.delete(handler));
};

let mockCompression: Compression = { level: "standard", savedChars: 1_240_000, sentChars: 2_020_000 };
export const apiCompression = (): Promise<Compression> => pause(clone(mockCompression));
export const setApiCompression = (level: CompressionLevel): Promise<Compression> => {
  mockCompression = { ...mockCompression, level };
  return pause(clone(mockCompression));
};

const HOUR_MS = 60 * 60 * 1000;
const DAY_MS = 24 * HOUR_MS;

const mockOwnLimits = new Map<string, OwnLimit[]>([["cloudflare", [{ model: null, requests: 50, tokens: null }]]]);

function applyOwnerLimit(current: QuotaLimit | null, used: number, ownValue: number | null): QuotaLimit | null {
  if (ownValue === null) return current;
  return { used, limit: ownValue, period: "day", source: "owner" };
}

/** Builds one mock QuotaEntryView per added provider, covering all UI edge cases in `npm run dev`. */
function buildMockQuotaEntry(entry: EntryView, scale: number, currentNow: number): QuotaEntryView {
  const ownLimits = clone(mockOwnLimits.get(entry.id) ?? []);
  const allOwn = ownLimits.find((l) => l.model === null) ?? null;
  const modelOwn = (model: string) => ownLimits.find((l) => l.model === model) ?? null;
  const resetSoon = currentNow + 4 * HOUR_MS;
  const resetLater = currentNow + 9 * HOUR_MS;
  const resetNextWeek = currentNow + 5 * DAY_MS;

  if (entry.id === "google") {
    const modelsK1: QuotaModelView[] = [
      {
        model: "gemini-3.6-flash",
        requests: 20 * scale,
        tokens: 96_000 * scale,
        requestLimit: applyOwnerLimit(
          { used: 20, limit: 20, period: "day", source: "provider" },
          20,
          modelOwn("gemini-3.6-flash")?.requests ?? null,
        ),
        tokenLimit: applyOwnerLimit(null, 96_000, modelOwn("gemini-3.6-flash")?.tokens ?? null),
        resetsAt: resetSoon,
        blockedUntil: resetSoon,
      },
      {
        model: "gemini-3.5-flash-lite",
        requests: 128 * scale,
        tokens: 314_000 * scale,
        requestLimit: applyOwnerLimit(
          { used: 128, limit: 500, period: "day", source: "provider" },
          128,
          modelOwn("gemini-3.5-flash-lite")?.requests ?? null,
        ),
        tokenLimit: applyOwnerLimit(null, 314_000, modelOwn("gemini-3.5-flash-lite")?.tokens ?? null),
        resetsAt: resetSoon,
        blockedUntil: null,
      },
      {
        model: "gemini-3.5-pro",
        requests: 0,
        tokens: 0,
        requestLimit: { used: 0, limit: 0, period: "day", source: "provider" },
        tokenLimit: null,
        resetsAt: null,
        blockedUntil: null,
      },
    ];
    const modelsK2: QuotaModelView[] = [
      {
        model: "gemini-3.5-flash",
        requests: 12 * scale,
        tokens: 30_000 * scale,
        requestLimit: applyOwnerLimit(null, 12, modelOwn("gemini-3.5-flash")?.requests ?? null),
        tokenLimit: applyOwnerLimit(null, 30_000, modelOwn("gemini-3.5-flash")?.tokens ?? null),
        resetsAt: resetSoon,
        blockedUntil: null,
      },
    ];
    const keys: QuotaKeyView[] = entry.keys.map((k, idx) => ({
      id: k.id,
      label: k.label,
      masked: k.masked,
      requestLimit: applyOwnerLimit(null, idx === 0 ? 148 : 12, allOwn?.requests ?? null),
      tokenLimit: applyOwnerLimit(null, idx === 0 ? 410_000 : 30_000, allOwn?.tokens ?? null),
      models: idx === 0 ? modelsK1 : idx === 1 ? modelsK2 : [],
    }));
    const reqs = keys.reduce((s, k) => s + k.models.reduce((ms, m) => ms + m.requests, 0), 0);
    const toks = keys.reduce((s, k) => s + k.models.reduce((ms, m) => ms + m.tokens, 0), 0);
    return {
      id: entry.id,
      name: entry.name,
      requests: reqs,
      tokens: toks,
      requestLimit: applyOwnerLimit(null, 160, allOwn?.requests ?? null),
      tokenLimit: applyOwnerLimit(null, 440_000, allOwn?.tokens ?? null),
      perModel: true,
      resetsAt: resetSoon,
      keys,
      ownLimits,
    };
  }

  if (entry.id === "openrouter") {
    const reqLim = applyOwnerLimit(
      { used: 92, limit: 1_000, period: "day", source: "provider" },
      92,
      allOwn?.requests ?? null,
    );
    const tokLim = applyOwnerLimit(
      { used: 172_000, limit: 200_000, period: "day", source: "provider" },
      172_000,
      allOwn?.tokens ?? null,
    );
    const keys: QuotaKeyView[] = entry.keys.map((k, idx) => ({
      id: k.id,
      label: k.label,
      masked: k.masked,
      requestLimit: idx === 0 ? reqLim : null,
      tokenLimit: idx === 0 ? tokLim : null,
      models:
        idx === 0
          ? [
              {
                model: "qwen/qwen3-coder:free",
                requests: 64 * scale,
                tokens: 124_000 * scale,
                requestLimit: applyOwnerLimit(null, 64, modelOwn("qwen/qwen3-coder:free")?.requests ?? null),
                tokenLimit: applyOwnerLimit(null, 124_000, modelOwn("qwen/qwen3-coder:free")?.tokens ?? null),
                resetsAt: resetSoon,
                blockedUntil: null,
              },
              {
                model: "deepseek/deepseek-r1:free",
                requests: 28 * scale,
                tokens: 48_000 * scale,
                requestLimit: applyOwnerLimit(null, 28, modelOwn("deepseek/deepseek-r1:free")?.requests ?? null),
                tokenLimit: applyOwnerLimit(null, 48_000, modelOwn("deepseek/deepseek-r1:free")?.tokens ?? null),
                resetsAt: resetSoon,
                blockedUntil: null,
              },
            ]
          : [],
    }));
    return {
      id: entry.id,
      name: entry.name,
      requests: 92 * scale,
      tokens: 172_000 * scale,
      requestLimit: reqLim,
      tokenLimit: tokLim,
      perModel: false,
      resetsAt: resetSoon,
      keys,
      ownLimits,
    };
  }

  if (entry.id === "cloudflare") {
    const reqLim = applyOwnerLimit(null, 20, allOwn?.requests ?? null);
    const tokLim = applyOwnerLimit(
      { used: 290_000, limit: 1_500_000, period: "month", source: "provider" },
      290_000,
      allOwn?.tokens ?? null,
    );
    const keys: QuotaKeyView[] = entry.keys.map((k, idx) => ({
      id: k.id,
      label: k.label,
      masked: k.masked,
      requestLimit: idx === 0 ? reqLim : null,
      tokenLimit: idx === 0 ? tokLim : null,
      models:
        idx === 0
          ? [
              {
                model: "@cf/openai/gpt-oss-120b",
                requests: 20 * scale,
                tokens: 290_000 * scale,
                requestLimit: applyOwnerLimit(null, 20, modelOwn("@cf/openai/gpt-oss-120b")?.requests ?? null),
                tokenLimit: applyOwnerLimit(null, 290_000, modelOwn("@cf/openai/gpt-oss-120b")?.tokens ?? null),
                resetsAt: resetNextWeek,
                blockedUntil: null,
              },
            ]
          : [],
    }));
    return {
      id: entry.id,
      name: entry.name,
      requests: 20 * scale,
      tokens: 290_000 * scale,
      requestLimit: reqLim,
      tokenLimit: tokLim,
      perModel: false,
      resetsAt: resetNextWeek,
      keys,
      ownLimits,
    };
  }

  if (entry.id === "cerebras") {
    const reqLim = applyOwnerLimit(
      { used: 148, limit: 2_400, period: "day", source: "provider" },
      148,
      allOwn?.requests ?? null,
    );
    const tokLim = applyOwnerLimit(
      { used: 1_050_000, limit: 1_000_000, period: "day", source: "provider" },
      1_050_000,
      allOwn?.tokens ?? null,
    );
    const keys: QuotaKeyView[] = entry.keys.map((k, idx) => ({
      id: k.id,
      label: k.label,
      masked: k.masked,
      requestLimit: idx === 0 ? reqLim : null,
      tokenLimit: idx === 0 ? tokLim : null,
      models:
        idx === 0
          ? [
              {
                model: "qwen-3.5-480b",
                requests: 148 * scale,
                tokens: 1_050_000 * scale,
                requestLimit: applyOwnerLimit(null, 148, modelOwn("qwen-3.5-480b")?.requests ?? null),
                tokenLimit: applyOwnerLimit(null, 1_050_000, modelOwn("qwen-3.5-480b")?.tokens ?? null),
                resetsAt: resetLater,
                blockedUntil: null,
              },
            ]
          : [],
    }));
    return {
      id: entry.id,
      name: entry.name,
      requests: 148 * scale,
      tokens: 1_050_000 * scale,
      requestLimit: reqLim,
      tokenLimit: tokLim,
      perModel: false,
      resetsAt: resetLater,
      keys,
      ownLimits,
    };
  }

  if (entry.id === "nvidia") {
    const reqLim = applyOwnerLimit(null, 9, allOwn?.requests ?? null);
    const tokLim = applyOwnerLimit(null, 18_000, allOwn?.tokens ?? null);
    const keys: QuotaKeyView[] = entry.keys.map((k, idx) => ({
      id: k.id,
      label: k.label,
      masked: k.masked,
      requestLimit: idx === 0 ? reqLim : null,
      tokenLimit: idx === 0 ? tokLim : null,
      models:
        idx === 0
          ? [
              {
                model: "nemotron-3-super-120b",
                requests: 9 * scale,
                tokens: 18_000 * scale,
                requestLimit: applyOwnerLimit(null, 9, modelOwn("nemotron-3-super-120b")?.requests ?? null),
                tokenLimit: applyOwnerLimit(null, 18_000, modelOwn("nemotron-3-super-120b")?.tokens ?? null),
                resetsAt: null,
                blockedUntil: null,
              },
            ]
          : [],
    }));
    return {
      id: entry.id,
      name: entry.name,
      requests: 9 * scale,
      tokens: 18_000 * scale,
      requestLimit: reqLim,
      tokenLimit: tokLim,
      perModel: false,
      resetsAt: null,
      keys,
      ownLimits,
    };
  }

  if (entry.keyless) {
    const reqs = 14 * scale;
    const toks = 34_000 * scale;
    const reqLim = applyOwnerLimit(null, 14, allOwn?.requests ?? null);
    const tokLim = applyOwnerLimit(null, 34_000, allOwn?.tokens ?? null);
    return {
      id: entry.id,
      name: entry.name,
      requests: reqs,
      tokens: toks,
      requestLimit: reqLim,
      tokenLimit: tokLim,
      perModel: false,
      resetsAt: null,
      keys: [
        {
          id: "keyless",
          label: "",
          masked: null,
          requestLimit: reqLim,
          tokenLimit: tokLim,
          models: [
            {
              model: "openai-fast",
              requests: reqs,
              tokens: toks,
              requestLimit: applyOwnerLimit(null, 14, modelOwn("openai-fast")?.requests ?? null),
              tokenLimit: applyOwnerLimit(null, 34_000, modelOwn("openai-fast")?.tokens ?? null),
              resetsAt: null,
              blockedUntil: null,
            },
          ],
        },
      ],
      ownLimits,
    };
  }

  // Remaining added providers (e.g. Z.ai off today, or newly connected): 0 today, small activity in 30 days.
  const reqs = scale > 1 ? 6 * scale : 0;
  const toks = scale > 1 ? 14_000 * scale : 0;
  const reqLim = applyOwnerLimit(null, 0, allOwn?.requests ?? null);
  const tokLim = applyOwnerLimit(null, 0, allOwn?.tokens ?? null);
  const firstModel = (mockModels.get(entry.id) ?? [])[0]?.id;
  return {
    id: entry.id,
    name: entry.name,
    requests: reqs,
    tokens: toks,
    requestLimit: reqLim,
    tokenLimit: tokLim,
    perModel: false,
    resetsAt: null,
    keys: entry.keys.map((k, idx) => ({
      id: k.id,
      label: k.label,
      masked: k.masked,
      requestLimit: idx === 0 ? reqLim : null,
      tokenLimit: idx === 0 ? tokLim : null,
      models:
        idx === 0 && reqs > 0 && firstModel
          ? [
              {
                model: firstModel,
                requests: reqs,
                tokens: toks,
                requestLimit: null,
                tokenLimit: null,
                resetsAt: null,
                blockedUntil: null,
              },
            ]
          : [],
    })),
    ownLimits,
  };
}

/** One row of each kind: told, published, estimated, shared and used up. */
function mockBudget(currentNow: number): QuotaBudget {
  const row = (
    entryId: string,
    entryName: string,
    covers: QuotaBudgetRow["covers"],
    basis: QuotaBudgetRow["basis"],
    used: number,
    left: number,
    requests: QuotaBudgetRow["requests"] = null,
  ): QuotaBudgetRow => ({
    entryId,
    entryName,
    covers,
    basis,
    today: { used, left },
    month: { used: used * 9, left: left + 12 * (used + left) },
    fullMonth: 30 * (used + left),
    requests,
    backAt: left === 0 ? currentNow + 5 * HOUR_MS : null,
  });
  return {
    rows: [
      row("cerebras", "Cerebras", { model: "qwen-3.5-480b" }, "provider", 410_000, 590_000),
      row("groq", "Groq", { model: "openai/gpt-oss-120b" }, "published", 7_600, 192_400, { used: 3, left: 97 }),
      row("openrouter", "OpenRouter", "freeModels", "estimate", 2_700, 44_100, { used: 1, left: 49 }),
      row("google", "Google AI Studio", { model: "gemini-3.5-flash" }, "estimate", 184_000, 0, { used: 20, left: 0 }),
    ],
    unknown: 31,
    unknownBy: [{ entryId: "google", entryName: "Google AI Studio", models: 14 }],
    notInPlan: 3,
    checked: "2026-12-28",
  };
}

export const apiQuota = (sinceMs: number): Promise<ApiQuotaSnapshot> => {
  const currentNow = Date.now();
  const isMultiDay = currentNow - sinceMs > 2 * DAY_MS;
  const scale = isMultiDay ? 12 : 1;
  const entries = mockEntries.map((e) => buildMockQuotaEntry(e, scale, currentNow));
  return pause(clone({ entries, budget: mockBudget(currentNow) }));
};

export const setApiLimits = (id: string, limits: OwnLimit[]): Promise<void> => {
  if (!mockEntries.some((e) => e.id === id)) return Promise.reject(`Provider "${id}" is not connected.`);
  mockOwnLimits.set(id, clone(limits));
  notify();
  return pause(undefined);
};
