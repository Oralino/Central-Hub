// The chat width and text size maths (T-089, T-218), kept free of imports so node tests can load it.
import type { ChatWidth } from "./api";

/** The design size: chat text at this size is scale 1. */
export const BASE_TEXT_SIZE = 15;
/** Font size of a reply at scale 1, in px (`text-[16px]` in the transcript). */
export const REPLY_FONT_PX = 16;

/** Column width on screen in px; null (Full) has no limit. */
export const WIDTH_PX: Record<ChatWidth, number | null> = { narrow: 640, comfortable: 760, wide: 960, full: null };

/** The value of `--hub-chat-width`. Always a length, because styles.css divides it by the text scale and
 * adds to it for the message box; Full is wider than any window, so the area itself is the limit. */
export function chatWidthCss(width: ChatWidth): string {
  return `${WIDTH_PX[width] ?? 99999}px`;
}

/** About how many characters fit on a full-width reply line, for the Settings preview; null for Full.
 * `charPx` is the font's average character width at `REPLY_FONT_PX`. */
export function charsPerLine(width: ChatWidth, size: number, charPx: number): number | null {
  const px = WIDTH_PX[width];
  if (px === null || charPx <= 0) return null;
  return Math.round(px / (charPx * (size / BASE_TEXT_SIZE)));
}
