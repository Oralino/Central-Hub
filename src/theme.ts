// Toggles the `dark` and `warm` classes on <html>. Dark is the default (DESIGN.md v2); Settings
// can switch to light, to following the Windows setting ("system"), or to warm dark (T-028),
// which is `dark` plus `warm`: the .dark.warm tokens in styles.css override the black ones.
// Charcoal (T-029, the Claude desktop dark palette) works the same way with `charcoal`.
// A custom theme (T-030) applies the palette of its base; its background is ThemeBackground.tsx.
export type BuiltInTheme = "system" | "light" | "dark" | "warm" | "charcoal";
export type ThemePreference = BuiltInTheme | "custom";

/** Dark themes that add their own class on top of `dark`. */
const DARK_VARIANTS = ["warm", "charcoal"] as const;

let preference: BuiltInTheme = "dark";
let listenerAttached = false;

function syncTheme(): void {
  const prefersDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
  const variant = DARK_VARIANTS.find((v) => v === preference);
  const dark = !!variant || preference === "dark" || (preference === "system" && prefersDark);
  document.documentElement.classList.toggle("dark", dark);
  for (const v of DARK_VARIANTS) document.documentElement.classList.toggle(v, v === variant);
}

/** Sets the palette classes on <html>. For "custom", `customBase` is the active theme's base. */
export function applyTheme(mode: ThemePreference, customBase: BuiltInTheme = "dark"): void {
  preference = mode === "custom" ? customBase : mode;
  syncTheme();
}

export function followSystemTheme(): void {
  syncTheme();
  if (listenerAttached) return;
  listenerAttached = true;
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", syncTheme);
}
