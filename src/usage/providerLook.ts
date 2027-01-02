// A provider's name on the Usage tab. Used by TokensSection and PlanLimits.
import { providerName, toProvider } from "../lib/providers";
import type { BillingKind } from "./api";

/** The provider's name; Claude Code on an API key is told apart from Claude Code on its plan. */
export function usageProviderName(raw: string, billing?: BillingKind): string {
  const p = toProvider(raw);
  if (p === "claudeCode" && billing === "apiBilled") return "Claude Code API";
  return p ? providerName(p) : raw;
}

export { providerBar } from "../lib/providers";
