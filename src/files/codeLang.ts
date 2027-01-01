// What the code blocks of a reply need before any colour is drawn (T-220): which language a fence
// names, and the lines of a diff. Pure text code with no imports, so `npm test` runs it with plain
// Node. Used by CodeText.tsx; the highlighter itself is the lazy chunk highlight.ts.

/** Fence names that differ from the file extension `languageFor` (artifacts/codemirror.ts) knows. */
const EXT_BY_LANG = new Map(
  Object.entries({
    typescript: "ts",
    // Plain "javascript" often holds JSX, and the JSX parser reads plain JavaScript the same way.
    javascript: "jsx",
    js: "jsx",
    node: "jsx",
    rust: "rs",
    python: "py",
    python3: "py",
    json5: "json",
    scss: "css",
    less: "css",
    xml: "html",
    svg: "html",
    vue: "html",
    svelte: "html",
    powershell: "ps1",
    pwsh: "ps1",
    shell: "sh",
    zsh: "sh",
    golang: "go",
    csharp: "cs",
    "c#": "cs",
    "c++": "cpp",
    postgresql: "sql",
    postgres: "sql",
    mysql: "sql",
    sqlite: "sql",
  }),
);

/** The file extension that stands for a fence's language, "" for none. Takes ```ts, ```typescript and
 * names with more after them, such as ```ts:src/app.ts or ```rust,ignore. */
export function langExt(lang: string): string {
  const name = /^[^\s:,{]*/.exec(lang.trim().toLowerCase())![0];
  return EXT_BY_LANG.get(name) ?? name;
}

export const isDiffLang = (lang: string) => ["diff", "patch"].includes(langExt(lang));

export type DiffKind = "add" | "del" | "meta" | "same";

/** The lines of a diff, each with what it is. A file header is a "---" line followed by a "+++" line;
 * alone, such a line is a removed or added line whose own text starts with "--" or "++". */
export function diffLines(code: string): { kind: DiffKind; text: string }[] {
  const lines = code.split("\n");
  const header = (i: number) => /^--- /.test(lines[i] ?? "") && /^\+\+\+ /.test(lines[i + 1] ?? "");
  return lines.map((text, i) => {
    if (header(i) || header(i - 1) || /^(@@|diff --git |index [0-9a-f]+\.\.)/.test(text)) return { kind: "meta", text };
    return { kind: text[0] === "+" ? "add" : text[0] === "-" ? "del" : "same", text };
  });
}
