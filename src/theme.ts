// Follows the Windows light/dark setting by toggling the `dark` class on <html>,
// with support for a manual override ("system" | "light" | "dark") from Settings.
export type ThemePreference = "system" | "light" | "dark";

let preference: ThemePreference = "system";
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
