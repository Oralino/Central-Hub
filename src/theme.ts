// Toggles the `dark` and `warm` classes on <html>. Dark is the default (DESIGN.md v2); Settings
// can switch to light, to following the Windows setting ("system"), or to warm dark (T-028),
// which is `dark` plus `warm`: the .dark.warm tokens in styles.css override the black ones.
export type ThemePreference = "system" | "light" | "dark" | "warm";

let preference: ThemePreference = "dark";
let listenerAttached = false;

function syncTheme(): void {
  const prefersDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
  const warm = preference === "warm";
  const dark = warm || preference === "dark" || (preference === "system" && prefersDark);
  document.documentElement.classList.toggle("dark", dark);
  document.documentElement.classList.toggle("warm", warm);
}

export function applyTheme(mode: ThemePreference): void {
  preference = mode;
  syncTheme();
}

export function followSystemTheme(): void {
  syncTheme();
  if (listenerAttached) return;
  listenerAttached = true;
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", syncTheme);
}
