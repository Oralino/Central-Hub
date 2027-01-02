// The name and chart colour of a provider on the Usage tab. Used by TokensSection and PlanLimits.
import { providerName, toProvider } from "../ui";
import type { BillingKind } from "./api";

/** The provider's name; Claude Code on an API key is told apart from Claude Code on its plan. */
export function usageProviderName(raw: string, billing?: BillingKind): string {
  const p = toProvider(raw);
  if (p === "claudeCode" && billing === "apiBilled") return "Claude Code API";
  if (p === "openAi") return "OpenAI API";
  return p ? providerName(p) : raw;
}

/** The provider's chart colour, the same for all its models and chats. */
export function providerBar(raw: string): string {
  switch (toProvider(raw)) {
    case "claudeCode":
    case "claude":
    case "anthropicApi":
      return "bg-provider-claude";
    case "antigravity":
      return "bg-provider-antigravity";
    case "ollama":
      return "bg-provider-ollama";
    case "grok":
    case "grokApi":
      return "bg-provider-grok";
    case "strata":
      return "bg-provider-strata";
    case "freellm":
      return "bg-provider-freellm";
    default:
      return "bg-provider-codex";
  }
}
