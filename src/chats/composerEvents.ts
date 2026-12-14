// A window event that puts text into the chat's message box (T-089): the Quote button of a
// reply uses it, and other features can too. ChatView listens and adds the text to its draft.
export const INSERT_INTO_COMPOSER = "hub:insert-into-composer";

export interface InsertIntoComposer {
  text: string;
}

export function insertIntoComposer(text: string) {
  window.dispatchEvent(new CustomEvent<InsertIntoComposer>(INSERT_INTO_COMPOSER, { detail: { text } }));
}

/** `text` as a Markdown quote: every line behind "> ", with a blank line after for the reply. */
export function asQuote(text: string): string {
  return (
    text
      .trim()
      .split(/\r?\n/)
      .map((l) => (l.trim() === "" ? ">" : `> ${l}`))
      .join("\n") + "\n\n"
  );
}
