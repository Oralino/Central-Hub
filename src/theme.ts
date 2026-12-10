// Follows the Windows light/dark setting by toggling the `dark` class on <html>.
// Called once from main.tsx; WebView2 reports the OS theme through prefers-color-scheme,
// so no Rust round trip is needed. A manual override in Settings comes later.
export function followSystemTheme(): void {
  const query = window.matchMedia("(prefers-color-scheme: dark)");
  const apply = () => document.documentElement.classList.toggle("dark", query.matches);
  apply();
  query.addEventListener("change", apply);
}
