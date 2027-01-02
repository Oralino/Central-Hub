// Every provider's name, colours and billing, and the one reading of the ids the core sends (T-231).
// No JSX, so pure modules and their tests can use it; the logos are in ui/ProviderMark.tsx, which
// passes this on through ui/index.ts. The core's own table is `ProviderKind` in store/model.rs.

// Accepts the app's ProviderKind ids plus the design names, so callers pass what they have.
export type Provider =
  | "claudeCode"
  | "claude"
  | "anthropicApi"
  | "antigravity"
  | "ollama"
  | "codex"
  | "openAi"
  | "grok"
  | "grokApi"
  | "strata"
  | "freellm"
  | "freeLlmApi"
  | "hub";

interface Look {
  name: string;
  /** Text and chart colour classes, whole so Tailwind finds them. */
  text: string;
  bar: string;
  /** Costs money per use, on a key of the owner's. */
  billed?: true;
}

const CLAUDE = { text: "text-provider-claude", bar: "bg-provider-claude" };
const CODEX = { text: "text-provider-codex", bar: "bg-provider-codex" };
const GROK = { text: "text-provider-grok", bar: "bg-provider-grok" };
const CENTRAL_API = { name: "Central API", text: "text-provider-freellm", bar: "bg-provider-freellm" };

const LOOK: Record<Provider, Look> = {
  claudeCode: { name: "Claude Code", ...CLAUDE },
  claude: { name: "Claude", ...CLAUDE },
  anthropicApi: { name: "Anthropic API", ...CLAUDE, billed: true },
  antigravity: { name: "Antigravity", text: "text-provider-antigravity", bar: "bg-provider-antigravity" },
  ollama: { name: "Ollama", text: "text-provider-ollama", bar: "bg-provider-ollama" },
  codex: { name: "Codex", ...CODEX },
  openAi: { name: "OpenAI API", ...CODEX, billed: true },
  grok: { name: "Grok", ...GROK },
  grokApi: { name: "Grok API", ...GROK, billed: true },
  strata: { name: "Strata", text: "text-provider-strata", bar: "bg-provider-strata" },
  freellm: CENTRAL_API,
  freeLlmApi: CENTRAL_API,
  hub: { name: "Hub", ...CODEX },
};

export const providerName = (p: Provider): string => LOOK[p]?.name ?? p;
export const isBilled = (p: Provider): boolean => LOOK[p]?.billed ?? false;

/** Maps the provider strings the core sends (ProviderKind ids, CLI names) to a provider. */
export function toProvider(raw: string): Provider | null {
  const key = raw
    .trim()
    .toLowerCase()
    .replace(/[\s_-]+/g, "");
  switch (key) {
    case "claudecode":
      return "claudeCode";
    case "anthropicapi":
    case "anthropic":
      return "anthropicApi";
    case "antigravity":
    case "agy":
      return "antigravity";
    case "freellmapi":
    case "freellm":
    case "gateway":
      return "freellm";
    case "openai":
    case "openaiapi":
      return "openAi";
    case "grokapi":
    case "xai":
      return "grokApi";
    case "codex":
    case "codexcli":
      return "codex";
    case "claude":
    case "grok":
    case "hub":
    case "ollama":
    case "strata":
      return key;
    default:
      return null;
  }
}

/** The provider's name, with a `$` when it is paid per use; an unknown id as it came. */
export function billedName(raw: string): string {
  const p = toProvider(raw);
  if (!p) return raw || "Provider";
  return isBilled(p) ? `${providerName(p)} $` : providerName(p);
}

const look = (raw: string): Look => LOOK[toProvider(raw) ?? "codex"];
/** The provider's text colour class. */
export const providerText = (raw: string): string => look(raw).text;
/** The provider's chart colour class, the same for all its models and chats. */
export const providerBar = (raw: string): string => look(raw).bar;
