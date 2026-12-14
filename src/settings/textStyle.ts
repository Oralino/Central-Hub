// Applies Appearance > Text (T-089) to the page as CSS variables on <html>. Chat, side panel and code
// read them (styles.css: .hub-chat-text, .hub-side-text, .hub-chat-column, .hub-leading, --font-mono),
// so they scale together. A value left at its default removes the variable, so nothing changes.
import { chatTextColors } from "./chatColor";
export { MAX_CHAT_BRIGHTNESS, MIN_CHAT_BRIGHTNESS, TEXT_TINTS, isHexColor } from "./chatColor";
import { DEFAULT_TEXT, type ChatWidth, type LineSpacing, type TextSettings } from "./api";

/** The design size: chat text at this size is scale 1. */
export const BASE_TEXT_SIZE = 15;
export const MIN_TEXT_SIZE = 12;
export const MAX_TEXT_SIZE = 20;

const SERIF_STACK = 'Newsreader, Georgia, "Times New Roman", serif';
/** Dyslexia-friendly faces if installed (none is bundled), then wide, plain faces such as Verdana. */
const DYSLEXIA_STACK =
  'OpenDyslexic, "OpenDyslexic3", Lexend, "Atkinson Hyperlegible", Verdana, "Comic Sans MS", sans-serif';
const GEIST_STACK = '"Geist Variable", Geist, "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif';
const GEIST_MONO_STACK = '"Geist Mono Variable", "Geist Mono", "Cascadia Mono", Consolas, monospace';

export const LEADING: Record<LineSpacing, number> = { tight: 1.45, normal: 1.65, roomy: 1.9 };
/** Column width in px; `full` has no limit. */
export const WIDTH: Record<ChatWidth, string> = {
  narrow: "640px",
  comfortable: "760px",
  wide: "960px",
  full: "100%",
};

/** "System font" keyword prefix. */
export const SYSTEM_PREFIX = "system:";

function quote(name: string): string {
  return `"${name.replace(/["\\]/g, "")}"`;
}

/** The CSS font-family for a chat font keyword; null for the default, which keeps the app's own. */
export function chatFontStack(value: string): string | null {
  if (value === "default") return null;
  if (value === "geist") return GEIST_STACK;
  if (value === "serif") return SERIF_STACK;
  if (value === "dyslexia") return DYSLEXIA_STACK;
  if (value.startsWith(SYSTEM_PREFIX)) return `${quote(value.slice(SYSTEM_PREFIX.length))}, sans-serif`;
  return null;
}

/** The CSS font-family for a code font keyword; null for Geist Mono, the app's own. */
export function codeFontStack(value: string): string | null {
  if (value.startsWith(SYSTEM_PREFIX)) return `${quote(value.slice(SYSTEM_PREFIX.length))}, ${GEIST_MONO_STACK}`;
  return null;
}

/** Display name of a font keyword. */
export function fontLabel(value: string, kind: "chat" | "code"): string {
  if (value.startsWith(SYSTEM_PREFIX)) return value.slice(SYSTEM_PREFIX.length);
  if (value === "geist") return "Geist";
  if (value === "geist-mono") return "Geist Mono";
  if (value === "serif") return "Serif";
  if (value === "dyslexia") return "Dyslexia-friendly";
  return kind === "chat" ? "Default" : "Geist Mono";
}

export function isDefaultText(t: TextSettings): boolean {
  return (
    t.size === DEFAULT_TEXT.size &&
    t.chatFont === DEFAULT_TEXT.chatFont &&
    t.codeFont === DEFAULT_TEXT.codeFont &&
    t.lineSpacing === DEFAULT_TEXT.lineSpacing &&
    t.chatWidth === DEFAULT_TEXT.chatWidth &&
    t.chatColor === DEFAULT_TEXT.chatColor &&
    t.chatBrightness === DEFAULT_TEXT.chatBrightness
  );
}

function set(root: HTMLElement, name: string, value: string | null) {
  if (value === null) root.style.removeProperty(name);
  else root.style.setProperty(name, value);
}

export function applyTextSettings(t: TextSettings, root: HTMLElement = document.documentElement): void {
  const size = Math.min(MAX_TEXT_SIZE, Math.max(MIN_TEXT_SIZE, t.size));
  set(root, "--hub-text-scale", size === BASE_TEXT_SIZE ? null : String(size / BASE_TEXT_SIZE));
  set(root, "--hub-chat-font", chatFontStack(t.chatFont));
  set(root, "--hub-code-font", codeFontStack(t.codeFont));
  set(root, "--hub-leading", t.lineSpacing === "normal" ? null : String(LEADING[t.lineSpacing]));
  set(root, "--hub-chat-width", t.chatWidth === "comfortable" ? null : WIDTH[t.chatWidth]);
  const fg = chatTextColors(t.chatColor, t.chatBrightness);
  ["", "-2", "-3", "-4"].forEach((suffix, i) => set(root, `--hub-chat-fg${suffix}`, fg ? fg[i] : null));
  if (fg) root.setAttribute("data-chat-fg", "");
  else root.removeAttribute("data-chat-fg");
}
