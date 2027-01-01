// Colours the code of a reply with the file viewer's parsers and colour rules (T-220). Only
// CodeText.tsx loads it, with a dynamic import, so a chat without code never loads the parsers.
import { Language, LanguageSupport } from "@codemirror/language";
import { highlightCode, tagHighlighter } from "@lezer/highlight";
import { languageFor, SYNTAX_TAGS, type SyntaxColor } from "../artifacts/codemirror.ts";

/** A run of code and the classes that colour it ("" for plain). */
export type Piece = readonly [text: string, className: string];

const CLASS: Record<SyntaxColor, string> = {
  keyword: "text-syntax-keyword",
  string: "text-syntax-string",
  number: "text-syntax-number",
  type: "text-syntax-type",
  function: "text-syntax-function",
  comment: "text-syntax-comment italic",
};

const highlighter = tagHighlighter(
  (Object.keys(CLASS) as SyntaxColor[]).map((color) => ({ tag: SYNTAX_TAGS[color], class: CLASS[color] })),
);

/** The code cut into coloured runs; joined, they are exactly `code`. Null for a language with no parser. */
export async function highlight(code: string, ext: string): Promise<Piece[] | null> {
  const info = languageFor(`file.${ext}`);
  if (!info) return null;
  const loaded = await info.load();
  const language = loaded instanceof LanguageSupport ? loaded.language : loaded;
  if (!(language instanceof Language)) return null;
  const pieces: [string, string][] = [];
  const put = (text: string, className: string) => {
    const last = pieces[pieces.length - 1];
    if (last && last[1] === className) last[0] += text;
    else pieces.push([text, className]);
  };
  highlightCode(code, language.parser.parse(code), highlighter, put, () => put("\n", ""));
  return pieces;
}
