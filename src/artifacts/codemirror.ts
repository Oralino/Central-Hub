// CodeMirror setup for the code artifact (T-064): hub theme from design tokens, syntax
// colours from the `syntax-*` tokens, and language support loaded per file extension. Only lazy
// chunks import this module (the artifact viewers and files/highlight.ts), so none of it loads
// until a file is opened or a reply shows code.
import { HighlightStyle, StreamLanguage, syntaxHighlighting, type LanguageSupport } from "@codemirror/language";
import { Decoration, EditorView, type DecorationSet } from "@codemirror/view";
import { RangeSetBuilder, StateEffect, StateField, type Extension } from "@codemirror/state";
import { tags as t } from "@lezer/highlight";

export const hubTheme = EditorView.theme({
  "&": {
    height: "100%",
    fontSize: "12.5px",
    backgroundColor: "var(--surface-sunk)",
    color: "var(--text-secondary)",
  },
  ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: "1.65" },
  ".cm-content": { caretColor: "var(--accent)", padding: "8px 0" },
  ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--accent)" },
  "&.cm-focused": { outline: "none" },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": {
    backgroundColor: "var(--accent-tint) !important",
  },
  ".cm-activeLine": { backgroundColor: "var(--surface-card)" },
  ".cm-gutters": {
    backgroundColor: "var(--surface-sunk)",
    color: "var(--text-muted)",
    border: "none",
    borderRight: "1px solid var(--line)",
  },
  ".cm-activeLineGutter": { backgroundColor: "var(--surface-card)", color: "var(--text-secondary)" },
  ".cm-lineNumbers .cm-gutterElement": { padding: "0 10px 0 14px", minWidth: "44px" },
  ".cm-foldGutter .cm-gutterElement": { color: "var(--text-muted)", padding: "0 4px" },
  ".cm-searchMatch": { backgroundColor: "var(--warning-tint)", outline: "1px solid var(--warning)" },
  ".cm-searchMatch.cm-searchMatch-selected": {
    backgroundColor: "var(--accent-tint)",
    outline: "1px solid var(--accent)",
  },
  ".cm-selectionMatch": { backgroundColor: "var(--surface-raised)" },
  ".cm-matchingBracket": { backgroundColor: "var(--surface-raised)", outline: "1px solid var(--line-strong)" },
  ".cm-foldPlaceholder": {
    backgroundColor: "var(--surface-raised)",
    border: "1px solid var(--line-strong)",
    color: "var(--text-muted)",
  },
  ".cm-panels": { backgroundColor: "var(--surface-card)", color: "var(--text)", borderColor: "var(--line)" },
  ".cm-panels.cm-panels-top": { borderBottom: "1px solid var(--line)" },
  // The find bar: two lines (find, then replace), each on one centre line, with room for the close button.
  ".cm-panel.cm-search": {
    position: "relative",
    padding: "6px 36px 4px 12px",
    fontFamily: "var(--font-sans)",
    fontSize: "12px",
  },
  ".cm-panel.cm-search .cm-textfield, .cm-panel.cm-search .cm-button, .cm-panel.cm-search label": {
    margin: "0 6px 4px 0",
    height: "26px",
    verticalAlign: "middle",
  },
  ".cm-panel.cm-search label": { display: "inline-flex", alignItems: "center", gap: "5px", fontSize: "12px" },
  ".cm-panel.cm-search input[type=checkbox]": { margin: "0" },
  ".cm-panel.cm-search [name=close]": {
    top: "6px",
    right: "10px",
    width: "22px",
    height: "22px",
    fontSize: "16px",
    lineHeight: "1",
    color: "var(--text-tertiary)",
  },
  ".cm-panel.cm-search input, .cm-panel.cm-search button": {
    fontFamily: "var(--font-sans)",
    fontSize: "12px",
    borderRadius: "var(--radius-sm)",
  },
  ".cm-textfield": {
    backgroundColor: "var(--surface-sunk)",
    border: "1px solid var(--line-strong)",
    color: "var(--text)",
    padding: "2px 6px",
  },
  ".cm-button": {
    backgroundImage: "none",
    backgroundColor: "var(--surface-raised)",
    border: "1px solid var(--line-strong)",
    color: "var(--text)",
  },
  ".cm-tooltip": {
    backgroundColor: "var(--surface-overlay)",
    border: "1px solid var(--line-strong)",
    color: "var(--text)",
  },
  // Change bars from the diff against HEAD.
  ".cm-change-gutter": { width: "4px" },
  ".cm-change-gutter .cm-gutterElement": { padding: "0" },
  ".cm-change-add": { backgroundColor: "var(--success)", width: "3px", height: "100%" },
  ".cm-change-mod": { backgroundColor: "var(--warning)", width: "3px", height: "100%" },
  ".cm-change-del": {
    borderLeft: "3px solid var(--danger)",
    height: "50%",
    transform: "translateY(100%)",
  },
});

/** Which parts of code get which `syntax-*` colour: the editors here and the chat's code blocks
 * (files/highlight.ts) share it, so code looks the same in both. */
export const SYNTAX_TAGS = {
  keyword: [t.keyword, t.controlKeyword, t.moduleKeyword, t.operatorKeyword, t.modifier],
  string: [t.string, t.special(t.string), t.regexp, t.character],
  number: [t.number, t.bool, t.null, t.atom, t.constant(t.name)],
  type: [t.typeName, t.className, t.namespace, t.standard(t.typeName)],
  function: [
    t.function(t.variableName),
    t.function(t.propertyName),
    t.macroName,
    t.definition(t.function(t.variableName)),
    // Built-in names: shell commands such as npm and git.
    t.standard(t.variableName),
  ],
  comment: [t.comment, t.lineComment, t.blockComment, t.docComment],
};
export type SyntaxColor = keyof typeof SYNTAX_TAGS;

export const hubHighlight = syntaxHighlighting(
  HighlightStyle.define([
    { tag: SYNTAX_TAGS.keyword, color: "var(--syntax-keyword)" },
    { tag: SYNTAX_TAGS.string, color: "var(--syntax-string)" },
    { tag: SYNTAX_TAGS.number, color: "var(--syntax-number)" },
    { tag: SYNTAX_TAGS.type, color: "var(--syntax-type)" },
    { tag: SYNTAX_TAGS.function, color: "var(--syntax-function)" },
    { tag: SYNTAX_TAGS.comment, color: "var(--syntax-comment)", fontStyle: "italic" },
    { tag: [t.propertyName, t.attributeName], color: "var(--text)" },
    { tag: [t.variableName, t.definition(t.variableName)], color: "var(--text)" },
    { tag: [t.heading], color: "var(--text)", fontWeight: "600" },
    { tag: [t.link, t.url], color: "var(--link)", textDecoration: "underline" },
    { tag: [t.meta, t.processingInstruction], color: "var(--text-tertiary)" },
    { tag: t.invalid, color: "var(--danger)" },
  ]),
);

export interface LanguageInfo {
  name: string;
  load: () => Promise<Extension | LanguageSupport>;
}

/** Language name and loader by file name; null for plain text. */
export function languageFor(path: string): LanguageInfo | null {
  const name = path.split("/").pop()?.toLowerCase() ?? "";
  const ext = name.includes(".") ? name.split(".").pop()! : name;
  switch (ext) {
    case "ts":
    case "mts":
    case "cts":
      return {
        name: "TypeScript",
        load: () => import("@codemirror/lang-javascript").then((m) => m.javascript({ typescript: true })),
      };
    case "tsx":
      return {
        name: "TypeScript JSX",
        load: () => import("@codemirror/lang-javascript").then((m) => m.javascript({ typescript: true, jsx: true })),
      };
    case "js":
    case "mjs":
    case "cjs":
      return { name: "JavaScript", load: () => import("@codemirror/lang-javascript").then((m) => m.javascript()) };
    case "jsx":
      return {
        name: "JavaScript JSX",
        load: () => import("@codemirror/lang-javascript").then((m) => m.javascript({ jsx: true })),
      };
    case "rs":
      return { name: "Rust", load: () => import("@codemirror/lang-rust").then((m) => m.rust()) };
    case "py":
      return { name: "Python", load: () => import("@codemirror/lang-python").then((m) => m.python()) };
    case "json":
    case "jsonc":
      return { name: "JSON", load: () => import("@codemirror/lang-json").then((m) => m.json()) };
    case "css":
      return { name: "CSS", load: () => import("@codemirror/lang-css").then((m) => m.css()) };
    case "html":
    case "htm":
      return { name: "HTML", load: () => import("@codemirror/lang-html").then((m) => m.html()) };
    case "md":
    case "markdown":
      return { name: "Markdown", load: () => import("@codemirror/lang-markdown").then((m) => m.markdown()) };
    case "yml":
    case "yaml":
      return { name: "YAML", load: () => import("@codemirror/lang-yaml").then((m) => m.yaml()) };
    case "toml":
      return {
        name: "TOML",
        load: () => import("@codemirror/legacy-modes/mode/toml").then((m) => StreamLanguage.define(m.toml)),
      };
    case "ps1":
    case "psm1":
      return {
        name: "PowerShell",
        load: () => import("@codemirror/legacy-modes/mode/powershell").then((m) => StreamLanguage.define(m.powerShell)),
      };
    case "sh":
    case "bash":
      return {
        name: "Shell",
        load: () => import("@codemirror/legacy-modes/mode/shell").then((m) => StreamLanguage.define(m.shell)),
      };
    case "go":
      return {
        name: "Go",
        load: () => import("@codemirror/legacy-modes/mode/go").then((m) => StreamLanguage.define(m.go)),
      };
    case "cs":
      return {
        name: "C#",
        load: () => import("@codemirror/legacy-modes/mode/clike").then((m) => StreamLanguage.define(m.csharp)),
      };
    case "java":
      return {
        name: "Java",
        load: () => import("@codemirror/legacy-modes/mode/clike").then((m) => StreamLanguage.define(m.java)),
      };
    case "c":
    case "h":
    case "cpp":
    case "hpp":
    case "cc":
      return {
        name: "C++",
        load: () => import("@codemirror/legacy-modes/mode/clike").then((m) => StreamLanguage.define(m.cpp)),
      };
    case "sql":
      return {
        name: "SQL",
        load: () => import("@codemirror/legacy-modes/mode/sql").then((m) => StreamLanguage.define(m.standardSQL)),
      };
    default:
      return null;
  }
}

// Lines that changed since the previous version are tinted (live component T-066, diagram T-068).
export const setChanged = StateEffect.define<number[]>();
export const changedField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    for (const e of tr.effects)
      if (e.is(setChanged)) {
        const b = new RangeSetBuilder<Decoration>();
        for (const n of e.value)
          if (n >= 1 && n <= tr.state.doc.lines) b.add(tr.state.doc.line(n).from, tr.state.doc.line(n).from, CHANGED);
        return b.finish();
      }
    return value.map(tr.changes);
  },
  provide: (f) => EditorView.decorations.from(f),
});
const CHANGED = Decoration.line({ class: "cm-hub-changed" });
export const changedTheme = EditorView.theme({ ".cm-hub-changed": { backgroundColor: "var(--success-tint)" } });

export function changedLines(before: string | undefined, after: string): number[] {
  if (before === undefined) return [];
  const old = new Map<string, number>();
  for (const l of before.split("\n")) old.set(l, (old.get(l) ?? 0) + 1);
  const out: number[] = [];
  after.split("\n").forEach((l, i) => {
    const n = old.get(l) ?? 0;
    if (n > 0) old.set(l, n - 1);
    else out.push(i + 1);
  });
  return out;
}
