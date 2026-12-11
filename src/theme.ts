// Toggles the `dark` class on <html>. Dark is the default (DESIGN.md v2); Settings can switch
// to light or to following the Windows setting ("system").
export type ThemePreference = "system" | "light" | "dark";

let preference: ThemePreference = "dark";
let listenerAttached = false;

function syncTheme(): void {
  const prefersDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
  const dark = preference === "dark" || (preference === "system" && prefersDark);
  document.documentElement.classList.toggle("dark", dark);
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
