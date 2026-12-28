// MascotAvatar (T-081): an agent shown as a small round animated pixel creature. A provider
// tinted circle holds the creature; its mood says the state (building, reviewing, done, asleep).
// The hat and hammer may leave the circle past the top. The status dot beside it in each row
// stays the source of truth for the state. Providers without a creature fall back to their
// ProviderMark on a neutral circle. The sprite strips in src/assets/mascots/ are original artwork.
import type { CSSProperties } from "react";
import { parseRouterModel } from "../providers/display";
import { Icon } from "./icons";
import { ProviderMark, providerName, toProvider } from "./ProviderMark";
import type { Status } from "./StatusDot";

export type Creature =
  | "claude"
  | "claude-opus"
  | "claude-sonnet"
  | "claude-haiku"
  | "gemini"
  | "ollama"
  | "codex"
  | "strata"
  | "freellm"
  | "terminal";
type Mood = "work" | "wait" | "happy" | "sleep";

/** Frame size (px) of each creature's sprite strip; every strip has twelve frames. */
const SIZE: Record<Creature, [number, number]> = {
  claude: [70, 44],
  "claude-opus": [70, 53],
  "claude-sonnet": [70, 45],
  "claude-haiku": [70, 46],
  gemini: [68, 51],
  ollama: [58, 58],
  codex: [70, 49],
  strata: [66, 49],
  freellm: [70, 49],
  terminal: [38, 38],
};

/** How much a sprite is scaled inside the circle (creatures are drawn large, the terminal is not). */
const SCALE: Partial<Record<Creature, number>> = { terminal: 1 };

const TINT: Record<Creature, string> = {
  claude: "var(--provider-claude)",
  "claude-opus": "var(--provider-claude)",
  "claude-sonnet": "var(--provider-claude)",
  "claude-haiku": "var(--provider-claude)",
  gemini: "var(--provider-antigravity)",
  ollama: "var(--provider-ollama)",
  codex: "var(--provider-codex)",
  strata: "var(--provider-strata)",
  freellm: "var(--provider-freellm)",
  terminal: "var(--text-muted)",
};

const SHEETS = import.meta.glob("../assets/mascots/*.png", { eager: true, query: "?url", import: "default" }) as Record<
  string,
  string
>;
const sheet = (creature: Creature, mood: Mood) =>
  SHEETS[`../assets/mascots/${creature}-${mood}.png`] ?? SHEETS[`../assets/mascots/${creature}-work.png`];

const MOOD: Record<Status, Mood> = {
  running: "work",
  review: "wait",
  done: "happy",
  idle: "sleep",
  queued: "sleep",
  failed: "wait",
  blocked: "wait",
};

/** Which creature stands for an agent: Claude Code by model tier, Antigravity the star, Ollama the llama. */
export function creatureFor(provider: string, model = ""): Creature | null {
  if (provider === "router") return null;
  const p = toProvider(provider);
  const m = model.toLowerCase();
  if (p === "antigravity" || (p === null && m.includes("gemini"))) return "gemini";
  if (p === "ollama") return "ollama";
  if (p === "codex" || p === "openAi") return "codex";
  if (p === "strata") return "strata";
  if (p === "freellm" || p === "freeLlmApi") return "freellm";
  if (p === "claudeCode" || p === "claude" || p === "anthropicApi" || (p === null && m.includes("claude"))) {
    if (m.includes("opus")) return "claude-opus";
    if (m.includes("sonnet")) return "claude-sonnet";
    if (m.includes("haiku")) return "claude-haiku";
    return "claude";
  }
  return null;
}

export function MascotAvatar({
  creature,
  provider,
  model,
  status,
  label,
}: {
  creature: Creature | null;
  /** Used for the logo fallback when there is no creature. */
  provider?: string;
  /** Model id used to pick the sub-provider mark when `provider` is `"router"`. */
  model?: string;
  /** Picks the mood: running works, review and failed wait, done is happy, idle and queued sleep. */
  status: Status;
  /** Accessible name, e.g. "Claude Code, running". */
  label: string;
}) {
  if (!creature) {
    const routerEntry = provider === "router" && model ? parseRouterModel(model).entryId : null;
    const mark = routerEntry ?? (provider ? toProvider(provider) : null);
    return (
      <span
        role="img"
        aria-label={label}
        className="flex size-9 shrink-0 items-center justify-center rounded-full bg-surface-raised ring-1 ring-line ring-inset"
      >
        {mark ? (
          <ProviderMark provider={mark} name={routerEntry ? providerName(routerEntry) : undefined} />
        ) : provider === "router" ? (
          <ProviderMark provider="router" name="Central API" />
        ) : (
          <Icon name="robot" size={16} className="text-text-muted" />
        )}
      </span>
    );
  }
  const [w, h] = SIZE[creature];
  const style = {
    "--w": w,
    "--h": h,
    "--tint": TINT[creature],
    "--s": SCALE[creature] ?? 0.5,
    "--img": `url(${sheet(creature, MOOD[status])})`,
  } as CSSProperties;
  const sprite = { backgroundImage: "var(--img)" };
  return (
    <span role="img" aria-label={label} style={style} className="mascot-avatar relative size-9 shrink-0 rounded-full">
      <span className="absolute inset-0 overflow-hidden rounded-full">
        <span className="mascot-sprite" style={sprite} />
      </span>
      <span className="mascot-top absolute inset-0">
        <span className="mascot-sprite" style={sprite} />
      </span>
    </span>
  );
}
