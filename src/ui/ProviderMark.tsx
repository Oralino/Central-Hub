// ProviderMark (COMPONENTS.md "ProviderMark"): the provider's official logo on a neutral tile.
// Logos come from brain/design/brand/providers/ (Lobe Icons, MIT); never recolour or redraw them.
import type { ReactNode } from "react";
import anthropicDark from "../assets/providers/anthropic-on-dark.svg";
import anthropicLight from "../assets/providers/anthropic-on-light.svg";
import antigravity from "../assets/providers/antigravity.svg";
import claudeCode from "../assets/providers/claude-code.svg";
import claude from "../assets/providers/claude.svg";
import codexDark from "../assets/providers/codex-on-dark.svg";
import codexLight from "../assets/providers/codex-on-light.svg";
import grokDark from "../assets/providers/grok-on-dark.svg";
import grokLight from "../assets/providers/grok-on-light.svg";
import hubDark from "../assets/providers/hub-on-dark.svg";
import hubLight from "../assets/providers/hub-on-light.svg";
import ollamaDark from "../assets/providers/ollama-on-dark.svg";
import ollamaLight from "../assets/providers/ollama-on-light.svg";
import strata from "../assets/providers/strata.svg";
import { providerName, toProvider, type Provider } from "../lib/providers";

type Logo = { dark: string; light: string };

const LOGO: Record<Provider, Logo> = {
  claudeCode: { dark: claudeCode, light: claudeCode },
  claude: { dark: claude, light: claude },
  anthropicApi: { dark: anthropicDark, light: anthropicLight },
  antigravity: { dark: antigravity, light: antigravity },
  ollama: { dark: ollamaDark, light: ollamaLight },
  codex: { dark: codexDark, light: codexLight },
  openAi: { dark: codexDark, light: codexLight },
  grok: { dark: grokDark, light: grokLight },
  grokApi: { dark: grokDark, light: grokLight },
  strata: { dark: strata, light: strata },
  // Central API: the router the owner connected, so Central's own mark (T-205).
  freellm: { dark: hubDark, light: hubLight },
  freeLlmApi: { dark: hubDark, light: hubLight },
  hub: { dark: hubDark, light: hubLight },
};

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
  if (!named) return <LogoImage logo={logo} size={12} alt="" />;
  return (
    <span className="shrink-0" title={providerName(provider)}>
      <LogoImage logo={logo} size={14} alt={providerName(provider)} />
    </span>
  );
}

export function ProviderMark({
  provider,
  size = "md",
  showName = false,
}: {
  provider: Provider;
  size?: "sm" | "md" | "lg";
  showName?: boolean;
}) {
  const logo = LOGO[provider];
  if (!logo) return null;
  const box = size === "lg" ? "size-9 rounded-md" : size === "sm" ? "size-5 rounded-xs" : "size-6 rounded-sm";
  const img = size === "lg" ? 20 : size === "sm" ? 12 : 14;
  const tile = (
    <span
      className={`inline-flex shrink-0 items-center justify-center border border-line bg-surface-raised ${box}`}
      title={showName ? undefined : providerName(provider)}
    >
      <LogoImage logo={logo} size={img} alt={showName ? "" : providerName(provider)} />
    </span>
  );
  if (!showName) return tile;
  return (
    <span className="inline-flex min-w-0 items-center gap-2">
      {tile}
      <span className="truncate text-text">{providerName(provider)}</span>
    </span>
  );
}

// ProviderChip: the logo and a label on a neutral chip, for rows and headers. The label can carry
// billing ("Anthropic API $"); the chip itself is never tinted with the provider colour.
export function ProviderChip({ provider, children }: { provider: string; children: ReactNode }) {
  const p = toProvider(provider);
  const logo = p ? LOGO[p] : null;
  return (
    <span className="inline-flex h-6 max-w-full shrink-0 items-center gap-1.5 rounded-sm border border-line bg-surface-raised px-1.5 text-[12px] whitespace-nowrap text-text-secondary">
      {logo && <LogoImage logo={logo} size={12} alt="" />}
      <span className="truncate">{children}</span>
    </span>
  );
}
