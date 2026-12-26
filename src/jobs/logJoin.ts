// How streamed text pieces become one log line (T-181). Used by useJobFeed.

/** Adds a piece to the open line's text. `raw` keeps trailing whitespace for the next piece,
 * `text` is what the line shows, and a newline in the piece closes the line (`open` false). */
export function joinLog(raw: string, piece: string): { raw: string; text: string; open: boolean } {
  const joined = raw + piece;
  return { raw: joined, text: joined.replace(/\s+$/, ""), open: !piece.includes("\n") };
}
