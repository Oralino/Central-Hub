// Pure rules of the phone's tools screens: where a touch lands on the PC's page, and what the extra
// terminal keys send. Used by BrowserScreen and ToolsScreen; kept import-free so node can test it.

export type TermKey = "Esc" | "Tab" | "Up" | "Down" | "Left" | "Right" | "|" | "/" | "-" | "~";

/** A point on the shown picture, in the page's own CSS pixels, kept inside the page. */
export function scaleTouch(
  clientX: number,
  clientY: number,
  shown: { left: number; top: number; width: number; height: number },
  page: { width: number; height: number },
): { x: number; y: number } {
  const at = (offset: number, size: number, full: number) =>
    size > 0 ? Math.min(Math.max(0, full - 1), Math.max(0, Math.round((offset * full) / size))) : 0;
  return {
    x: at(clientX - shown.left, shown.width, page.width),
    y: at(clientY - shown.top, shown.height, page.height),
  };
}

/** The address the PC opens for a page: a web address as it is, a file as its full path. The PC refuses a
 * path outside the chat's folder, and a bare `v1.2/page.html` would read as a website there (T-226). */
export function pageAddress(root: string, url: string): string {
  const whole = /^([a-z][a-z\d+.-]*:\/\/|([a-z]:)?[\\/])/i;
  if (!root || whole.test(url)) return url;
  return `${root.replace(/[\\/]+$/, "")}\\${url.replace(/^\.[\\/]/, "")}`;
}

/** What Ctrl plus one typed character sends; a character without a control code is sent as it is. */
export function applyCtrl(char: string): string {
  if (char.length !== 1) return char;
  if (/[a-z@[\\\]^_]/i.test(char)) return String.fromCharCode(char.toUpperCase().charCodeAt(0) & 0x1f);
  const other: Record<string, string> = { " ": "\x00", "?": "\x7f", "/": "\x1f", "-": "\x1f", "~": "\x1e" };
  return other[char] ?? char;
}

const ARROWS: Partial<Record<TermKey, string>> = { Up: "A", Down: "B", Right: "C", Left: "D" };

/** The bytes of a key on the bar. Full-screen programs ask for the other arrow form (`appCursor`). */
export function keySequence(key: TermKey, { ctrl = false, appCursor = false } = {}): string {
  const arrow = ARROWS[key];
  if (arrow) return ctrl ? `\x1b[1;5${arrow}` : `\x1b${appCursor ? "O" : "["}${arrow}`;
  if (key === "Esc") return "\x1b";
  if (key === "Tab") return "\t";
  return ctrl ? applyCtrl(key) : key;
}
