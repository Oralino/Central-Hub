// URL classifiers for the embedded Gemini web view (T-210). Kept pure so `tests/geminiweb/`
// tests them without a DOM or Tauri runtime.

/** True when Google sent the webview to its sign-in flow on `accounts.google.com`. */
export function isGeminiLogin(url: string): boolean {
  try {
    const parsed = new URL(url);
    return parsed.protocol === "https:" && parsed.hostname === "accounts.google.com";
  } catch {
    return false;
  }
}

/** True when Google explicitly refused embedded sign-in ("This browser or app may not be secure"). */
export function isGoogleSignInRejected(url: string): boolean {
  try {
    const parsed = new URL(url);
    if (parsed.protocol !== "https:" || parsed.hostname !== "accounts.google.com") return false;
    return /\/(v\d+\/)?(signin\/rejected|deniedsigninrejected)(\/|$)/i.test(parsed.pathname);
  } catch {
    return false;
  }
}

/** Short address shown in the toolbar pill (strips `https://` and query/hash noise). */
export function displayGeminiUrl(url: string): string {
  if (!url) return "gemini.google.com/app";
  try {
    const parsed = new URL(url);
    if (parsed.protocol !== "https:") return "gemini.google.com/app";
    const path = parsed.pathname === "/" ? "" : parsed.pathname;
    return `${parsed.hostname}${path}`;
  } catch {
    return "gemini.google.com/app";
  }
}
