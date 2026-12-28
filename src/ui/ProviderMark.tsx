// ProviderMark (COMPONENTS.md "ProviderMark"): the provider's official logo on a neutral tile.
// Logos come from brain/design/brand/providers/ (Lobe Icons, MIT); never recolour or redraw them.
// Providers without a bundled logo render an initial letter on the same neutral tile.
import type { ReactNode } from "react";

const SVGS = import.meta.glob("../assets/providers/*.svg", { eager: true, query: "?url", import: "default" }) as Record<
  string,
  string
>;

const svg = (file: string) => SVGS[`../assets/providers/${file}.svg`] ?? "";
const dual = (base: string, name: string): Logo => ({
  dark: svg(`${base}-on-dark`),
  light: svg(`${base}-on-light`),
  name,
});
const color = (base: string, name: string): Logo => {
  const url = svg(base);
  return { dark: url, light: url, name };
};

// Accepts the app's ProviderKind ids, catalog provider ids and design names, so callers pass what they have.
export type Provider =
  | "claudeCode"
  | "claude"
  | "anthropicApi"
  | "antigravity"
  | "ollama"
  | "codex"
  | "openAi"
  | "strata"
  | "freellm"
  | "freeLlmApi"
  | "hub"
  | "router"
  | "google"
  | "openrouter"
  | "cloudflare"
  | "cerebras"
  | "nvidia"
  | "zai"
  | "groq"
  | "sambanova"
  | "deepseek"
  | "mistral"
  | "together"
  | "fireworks"
  | "perplexity"
  | "xai"
  | "cohere"
  | "huggingface"
  | "github"
  | "qwen"
  | "kimi"
  | "moonshot"
  | "minimax"
  | "siliconflow"
  | "novita"
  | "nebius"
  | "deepinfra"
  | "hyperbolic"
  | "zhipu"
  | "stepfun"
  | "yi"
  | "volcengine"
  | "azure"
  | "vertexai"
  | "bedrock"
  | "vercel"
  | "poe"
  | "upstage"
  | "modelscope"
  | "aihubmix"
  | "baseten"
  | "friendli"
  | "featherless"
  | "lambda"
  | "reka"
  | "hunyuan"
  | "baidu"
  | "ppio"
  | "giteeai";

type Logo = { dark: string; light: string; name: string };

const LOGO: Record<Provider, Logo> = {
  claudeCode: color("claude-code", "Claude Code"),
  claude: color("claude", "Claude"),
  anthropicApi: dual("anthropic", "Anthropic API"),
  antigravity: color("antigravity", "Antigravity"),
  ollama: dual("ollama", "Ollama"),
  codex: dual("codex", "Codex"),
  openAi: dual("codex", "OpenAI"),
  strata: color("strata", "Strata"),
  freellm: color("freellm", "FreeLLM"),
  freeLlmApi: color("freellm", "FreeLLM"),
  hub: dual("hub", "Hub"),
  router: dual("hub", "Central API"),
  google: color("google", "Google AI Studio"),
  openrouter: dual("openrouter", "OpenRouter"),
  cloudflare: color("cloudflare", "Cloudflare"),
  cerebras: dual("cerebras", "Cerebras"),
  nvidia: color("nvidia", "NVIDIA NIM"),
  zai: dual("zai", "Z.ai"),
  groq: dual("groq", "Groq"),
  sambanova: color("sambanova", "SambaNova"),
  deepseek: color("deepseek", "DeepSeek"),
  mistral: color("mistral", "Mistral"),
  together: color("together", "Together AI"),
  fireworks: color("fireworks", "Fireworks AI"),
  perplexity: color("perplexity", "Perplexity"),
  xai: dual("xai", "xAI"),
  cohere: color("cohere", "Cohere"),
  huggingface: color("huggingface", "Hugging Face"),
  github: dual("github", "GitHub Models"),
  qwen: color("qwen", "Alibaba Cloud"),
  kimi: dual("kimi", "Kimi"),
  moonshot: dual("moonshot", "Moonshot AI"),
  minimax: color("minimax", "MiniMax"),
  siliconflow: color("siliconflow", "SiliconFlow"),
  novita: color("novita", "Novita AI"),
  nebius: dual("nebius", "Nebius"),
  deepinfra: color("deepinfra", "DeepInfra"),
  hyperbolic: color("hyperbolic", "Hyperbolic"),
  zhipu: color("zhipu", "Zhipu AI"),
  stepfun: color("stepfun", "StepFun"),
  yi: dual("yi", "01.AI"),
  volcengine: color("volcengine", "Volcengine"),
  azure: color("azure", "Azure OpenAI"),
  vertexai: color("vertexai", "Vertex AI"),
  bedrock: color("bedrock", "Amazon Bedrock"),
  vercel: dual("vercel", "Vercel AI Gateway"),
  poe: dual("poe", "Poe"),
  upstage: color("upstage", "Upstage"),
  modelscope: color("modelscope", "ModelScope"),
  aihubmix: color("aihubmix", "AIHubMix"),
  baseten: dual("baseten", "Baseten"),
  friendli: dual("friendli", "FriendliAI"),
  featherless: color("featherless", "Featherless AI"),
  lambda: dual("lambda", "Lambda"),
  reka: dual("reka", "Reka"),
  hunyuan: color("hunyuan", "Tencent Hunyuan"),
  baidu: color("baidu", "Baidu Qianfan"),
  ppio: color("ppio", "PPIO"),
  giteeai: dual("giteeai", "Gitee AI"),
};

const ALIAS: Record<string, Provider> = {
  claudecode: "claudeCode",
  hub: "hub",
  router: "router",
  centralapi: "router",
  apiproviders: "router",
  claude: "claude",
  anthropicapi: "anthropicApi",
  anthropic: "anthropicApi",
  antigravity: "antigravity",
  agy: "antigravity",
  ollama: "ollama",
  strata: "strata",
  freellmapi: "freellm",
  freellm: "freellm",
  gateway: "freellm",
  openai: "openAi",
  openaiapi: "openAi",
  codex: "codex",
  codexcli: "codex",
  google: "google",
  googleaistudio: "google",
  aistudio: "google",
  gemini: "google",
  openrouter: "openrouter",
  cloudflare: "cloudflare",
  cloudflareworkersai: "cloudflare",
  workersai: "cloudflare",
  cerebras: "cerebras",
  nvidia: "nvidia",
  nvidianim: "nvidia",
  nim: "nvidia",
  zai: "zai",
  groq: "groq",
  sambanova: "sambanova",
  deepseek: "deepseek",
  mistral: "mistral",
  mistralai: "mistral",
  together: "together",
  togetherai: "together",
  fireworks: "fireworks",
  fireworksai: "fireworks",
  perplexity: "perplexity",
  pplx: "perplexity",
  xai: "xai",
  grok: "xai",
  cohere: "cohere",
  huggingface: "huggingface",
  hf: "huggingface",
  github: "github",
  githubmodels: "github",
  qwen: "qwen",
  dashscope: "qwen",
  alibaba: "qwen",
  alibabacloud: "qwen",
  kimi: "kimi",
  moonshot: "moonshot",
  moonshotai: "moonshot",
  minimax: "minimax",
  siliconflow: "siliconflow",
  siliconcloud: "siliconflow",
  novita: "novita",
  novitaai: "novita",
  nebius: "nebius",
  nebiusai: "nebius",
  deepinfra: "deepinfra",
  hyperbolic: "hyperbolic",
  zhipu: "zhipu",
  zhipuai: "zhipu",
  bigmodel: "zhipu",
  glm: "zhipu",
  stepfun: "stepfun",
  yi: "yi",
  "01ai": "yi",
  volcengine: "volcengine",
  doubao: "volcengine",
  ark: "volcengine",
  azure: "azure",
  azureopenai: "azure",
  vertex: "vertexai",
  vertexai: "vertexai",
  bedrock: "bedrock",
  awsbedrock: "bedrock",
  amazonbedrock: "bedrock",
  vercel: "vercel",
  vercelaigateway: "vercel",
  poe: "poe",
  upstage: "upstage",
  modelscope: "modelscope",
  aihubmix: "aihubmix",
  baseten: "baseten",
  friendli: "friendli",
  friendliai: "friendli",
  featherless: "featherless",
  featherlessai: "featherless",
  lambda: "lambda",
  lambdalabs: "lambda",
  reka: "reka",
  rekaai: "reka",
  hunyuan: "hunyuan",
  tencent: "hunyuan",
  baidu: "baidu",
  qianfan: "baidu",
  wenxin: "baidu",
  ppio: "ppio",
  giteeai: "giteeai",
  gitee: "giteeai",
};

export function providerName(p: Provider | string): string {
  const key = p in LOGO ? (p as Provider) : toProvider(p);
  return key ? LOGO[key].name : p;
}

/** First displayable letter for providers without a bundled SVG logo. */
function initialOf(text: string): string {
  const match = /[A-Za-z0-9]/.exec(text.trim());
  return match ? match[0].toUpperCase() : "?";
}

// The logo image; a logo with a light-theme variant renders both and lets the theme pick one.
function LogoImage({ logo, size, alt }: { logo: Logo; size: number; alt: string }) {
  if (logo.dark === logo.light) return <img src={logo.dark} width={size} height={size} alt={alt} />;
  return (
    <>
      <img src={logo.light} width={size} height={size} alt={alt} className="dark:hidden" />
      <img src={logo.dark} width={size} height={size} alt={alt} className="hidden dark:block" />
    </>
  );
}

/** The bare logo: decorative in a control that already names the provider (a Segmented option), or `named`
 * where the logo is all that says it (a task's card in Jobs). */
export function ProviderLogo({ provider, named = false }: { provider: Provider; named?: boolean }) {
  const logo = LOGO[provider];
  if (!logo) return null;
  if (!named) return <LogoImage logo={logo} size={12} alt="" />;
  return (
    <span className="shrink-0" title={logo.name}>
      <LogoImage logo={logo} size={14} alt={logo.name} />
    </span>
  );
}

/**
 * Neutral tile holding the provider's official logo (Lobe Icons) or an initial letter for providers
 * without a bundled SVG. Used across navigation, model menus, roster rows and API provider lists.
 */
export function ProviderMark({
  provider,
  name,
  size = "md",
  showName = false,
}: {
  provider: Provider | string;
  /** Display name used for the fallback letter, tooltip and alt text when the catalog names it. */
  name?: string;
  size?: "sm" | "md" | "lg";
  showName?: boolean;
}) {
  const key = provider in LOGO ? (provider as Provider) : toProvider(provider);
  const logo = key ? LOGO[key] : null;
  const label = name ?? logo?.name ?? provider;
  const box = size === "lg" ? "size-9 rounded-md" : size === "sm" ? "size-5 rounded-xs" : "size-6 rounded-sm";
  const img = size === "lg" ? 20 : size === "sm" ? 12 : 14;
  const letterSize = size === "lg" ? "text-base" : size === "sm" ? "text-label" : "text-xs";
  const tile = (
    <span
      className={`inline-flex shrink-0 items-center justify-center border border-line bg-surface-raised ${box}`}
      title={showName ? undefined : label}
    >
      {logo ? (
        <LogoImage logo={logo} size={img} alt={showName ? "" : label} />
      ) : (
        <span
          aria-hidden={showName || undefined}
          role={showName ? undefined : "img"}
          aria-label={showName ? undefined : label}
          className={`leading-none font-semibold text-text select-none ${letterSize}`}
        >
          {initialOf(label)}
        </span>
      )}
    </span>
  );
  if (!showName) return tile;
  return (
    <span className="inline-flex min-w-0 items-center gap-2">
      {tile}
      <span className="truncate text-text">{label}</span>
    </span>
  );
}

/** Maps provider strings (ProviderKind ids, catalog ids, CLI names) to a bundled logo key. */
export function toProvider(raw: string): Provider | null {
  const key = raw
    .trim()
    .toLowerCase()
    .replace(/[\s_.-]+/g, "");
  return ALIAS[key] ?? null;
}

// ProviderChip: the logo and a label on a neutral chip, for rows and headers. The label can carry
// billing ("Anthropic API $"); the chip itself is never tinted with the provider colour.
export function ProviderChip({ provider, children }: { provider: string; children: ReactNode }) {
  const p = toProvider(provider);
  const logo = p ? LOGO[p] : null;
  return (
    <span className="inline-flex h-6 max-w-full shrink-0 items-center gap-1.5 rounded-sm border border-line bg-surface-raised px-1.5 text-xs whitespace-nowrap text-text-secondary">
      {logo && <LogoImage logo={logo} size={12} alt="" />}
      <span className="truncate">{children}</span>
    </span>
  );
}
