// Contract between the API providers UI and the Rust `routing` module (T-193).
// Mirrors src-tauri/src/routing/commands.rs. Keys never come back from Rust (only masked last 4).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type ProviderState = "working" | "limited" | "failed" | "unchecked" | "off";

export interface CatalogProvider {
  id: string;
  name: string;
  keyUrl: string;
  docsUrl: string;
  keyless: boolean;
  freeTier: boolean;
  baseUrl: string;
  /** Extra non-secret values the address template needs, e.g. `["account_id"]`. */
  fields: string[];
}

export interface KeyView {
  id: string;
  label: string;
  masked: string;
  enabled: boolean;
  state: ProviderState;
  detail: string | null;
  checkedAt: number | null;
  retryAt: number | null;
}

export interface EntryView {
  id: string;
  name: string;
  enabled: boolean;
  fields: Record<string, string>;
  keyless: boolean;
  keys: KeyView[];
  state: ProviderState;
  detail: string | null;
  modelCount: number;
  modelsOn: number;
  checkedAt: number | null;
  retryAt: number | null;
}

export interface AutoItemView {
  entryId: string;
  model: string;
  enabled: boolean;
  state: ProviderState;
  detail: string | null;
  /** True for the row Central API would pick right now. */
  next: boolean;
  retryAt: number | null;
}

export interface AutoItemInput {
  entryId: string;
  model: string;
  enabled: boolean;
}

export interface ApiProvidersSnapshot {
  catalog: CatalogProvider[];
  entries: EntryView[];
  auto: AutoItemView[];
}

export interface ProviderModel {
  id: string;
  contextWindow: number | null;
  tools: boolean | null;
  /** The provider marks it free. */
  free?: boolean;
  enabled: boolean;
}

export const apiProviders = () => invoke<ApiProvidersSnapshot>("api_providers");

export const connectApiProvider = (id: string, fields: Record<string, string>, key: string | null) =>
  invoke<EntryView>("connect_api_provider", { id, fields, key });

export const setApiProviderEnabled = (id: string, enabled: boolean) =>
  invoke<EntryView>("set_api_provider_enabled", { id, enabled });

export const removeApiProvider = (id: string) => invoke<void>("remove_api_provider", { id });

export const addApiKey = (id: string, label: string | null, key: string) =>
  invoke<EntryView>("add_api_key", { id, label, key });

export const updateApiKey = (id: string, keyId: string, label: string, enabled: boolean) =>
  invoke<EntryView>("update_api_key", { id, keyId, label, enabled });

export const removeApiKey = (id: string, keyId: string) => invoke<EntryView>("remove_api_key", { id, keyId });

export const orderApiKeys = (id: string, keyIds: string[]) => invoke<EntryView>("order_api_keys", { id, keyIds });

export const checkApiProvider = (id: string) => invoke<EntryView>("check_api_provider", { id });

export const apiProviderModels = (id: string) => invoke<ProviderModel[]>("api_provider_models", { id });

export const setApiModels = (id: string, models: string[], enabled: boolean) =>
  invoke<EntryView>("set_api_models", { id, models, enabled });

export const setApiAuto = (items: AutoItemInput[]) => invoke<void>("set_api_auto", { items });

/** How Central API chooses a model: ranked by Best or Fastest score, or the owner's manual order. */
export type ApiRoutingMode = "best" | "fastest" | "order";

/** One model row returned by `api_ranking` (T-195). Shares are 0 to 1, or null when unknown/unmeasured. */
export interface RankingRow {
  entryId: string;
  entryName: string;
  model: string;
  quality: number | null;
  reliability: number | null;
  speed: number | null;
  quotaLeft: number | null;
  score: number;
  state: ProviderState;
  detail: string | null;
  retryAt: number | null;
  next: boolean;
}

export interface ApiRankingSnapshot {
  mode: ApiRoutingMode;
  rows: RankingRow[];
  qualityAt: number | null;
}

export const apiRanking = () => invoke<ApiRankingSnapshot>("api_ranking");
export const setApiRouting = (mode: ApiRoutingMode) => invoke<ApiRankingSnapshot>("set_api_routing", { mode });

/** How much command output the router takes out before a request is sent. */
export type CompressionLevel = "off" | "standard" | "strong";
export interface Compression {
  level: CompressionLevel;
  savedChars: number;
  /** What was sent, after compression. */
  sentChars: number;
}
export const apiCompression = () => invoke<Compression>("api_compression");
export const setApiCompression = (level: CompressionLevel) => invoke<Compression>("set_api_compression", { level });

export type QuotaPeriod = "day" | "month";
export type QuotaSource = "provider" | "owner";

export interface QuotaLimit {
  used: number;
  limit: number;
  period: QuotaPeriod;
  source: QuotaSource;
}

export interface OwnLimit {
  model: string | null;
  requests: number | null;
  tokens: number | null;
}

export interface QuotaModelView {
  model: string;
  requests: number;
  tokens: number;
  requestLimit: QuotaLimit | null;
  tokenLimit: QuotaLimit | null;
  resetsAt: number | null;
  blockedUntil: number | null;
}

export interface QuotaKeyView {
  id: string;
  label: string;
  masked: string | null;
  requestLimit: QuotaLimit | null;
  tokenLimit: QuotaLimit | null;
  models: QuotaModelView[];
}

export interface QuotaEntryView {
  id: string;
  name: string;
  requests: number;
  tokens: number;
  requestLimit: QuotaLimit | null;
  tokenLimit: QuotaLimit | null;
  perModel: boolean;
  resetsAt: number | null;
  keys: QuotaKeyView[];
  ownLimits: OwnLimit[];
}

/** Tokens (or requests) used and left. */
export interface QuotaShare {
  used: number;
  left: number;
}

/** One limit with its tokens. Mirrors `BudgetRow` in routing/quota/budget.rs. */
export interface QuotaBudgetRow {
  entryId: string;
  entryName: string;
  /** One model, OpenRouter's free models together, or every model of the key. */
  covers: { model: string } | "freeModels" | "key";
  today: QuotaShare;
  month: QuotaShare;
  /** Told by the provider, set by the owner, from the provider's page, or estimated from requests. */
  /** What a whole month gives, used or not. */
  fullMonth: number;
  basis: "provider" | "owner" | "published" | "estimate";
  requests: QuotaShare | null;
  /** Used up until then. */
  backAt: number | null;
}

export interface QuotaBudget {
  rows: QuotaBudgetRow[];
  /** The providers of the models in `unknown`. */
  unknownBy: { entryId: string; entryName: string; models: number }[];
  /** Switched-on models without a known limit. */
  unknown: number;
  notInPlan: number;
  /** When the limits from the providers' pages were checked, as a date. */
  checked: string;
}

export interface ApiQuotaSnapshot {
  entries: QuotaEntryView[];
  budget: QuotaBudget;
}

export const apiQuota = (sinceMs: number) => invoke<ApiQuotaSnapshot>("api_quota", { sinceMs });
export const setApiLimits = (id: string, limits: OwnLimit[]) => invoke<void>("set_api_limits", { id, limits });

/** Subscribes to live provider, key and Central API updates from the Rust core. */
export const onApiProvidersChanged = (handler: () => void): Promise<UnlistenFn> =>
  listen("api-providers-changed", () => handler());

/** Errors from Tauri commands arrive as plain strings written for the owner. */
export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong. Try again.";
}
