// The chat text colour and brightness maths (T-089), kept free of imports so node tests can load it.

export const MIN_CHAT_BRIGHTNESS = 60;
export const MAX_CHAT_BRIGHTNESS = 120;

/** Tints a chat text colour can take: each is mixed into the theme's own text colour, so it
 * reads in light and dark themes alike. `swatch` is only the dot shown in the picker. */
export const TEXT_TINTS: { id: string; label: string; tint: string | null; swatch: string }[] = [
  { id: "default", label: "Default", tint: null, swatch: "" },
  { id: "warm", label: "Warm", tint: "#e0a36a", swatch: "#e0a36a" },
  { id: "cool", label: "Cool", tint: "#7fa6c9", swatch: "#7fa6c9" },
  { id: "green", label: "Green", tint: "#8cc79a", swatch: "#8cc79a" },
  { id: "rose", label: "Rose", tint: "#e07aa0", swatch: "#e07aa0" },
];

const HEX = /^#[0-9a-fA-F]{6}$/;
export const isHexColor = (v: string) => HEX.test(v);

const TEXT_TOKENS = ["--text", "--text-secondary", "--text-tertiary", "--text-muted"];
/** How much of a custom colour is kept for text, secondary, tertiary and muted lines. */
const LEVELS = [100, 78, 62, 48];

/**
 * The four CSS colours for the chat text (text, secondary, tertiary, muted), or null to leave the theme's
 * own colours alone. A tint is mixed into each of the theme's own text colours; a custom colour is faded
 * toward the background for the quieter levels. Brightness below 100 fades toward the background (the
 * quieter levels only half as much, so labels stay readable); above 100 it moves toward the theme's
 * strongest colour (`--contrast-pole`: black in light themes, white in dark ones).
 */
export function chatTextColors(color: string, brightness: number): string[] | null {
  const tint = TEXT_TINTS.find((t) => t.id === color)?.tint ?? null;
  const b = Math.min(MAX_CHAT_BRIGHTNESS, Math.max(MIN_CHAT_BRIGHTNESS, Math.round(brightness)));
  if (!isHexColor(color) && !tint && b === 100) return null;
  return TEXT_TOKENS.map((token, i) => {
    const level = isHexColor(color)
      ? i === 0
        ? color
        : `color-mix(in srgb, ${color} ${LEVELS[i]}%, var(--bg))`
      : tint
        ? `color-mix(in srgb, ${tint} 30%, var(${token}))`
        : `var(${token})`;
    if (b < 100) {
      const keep = i === 0 ? b : 100 - (100 - b) / 2;
      return `color-mix(in srgb, ${level} ${Math.round(keep)}%, var(--bg))`;
    }
    if (b > 100) return `color-mix(in srgb, var(--contrast-pole) ${(b - 100) * 3}%, ${level})`;
    return level;
  });
}
