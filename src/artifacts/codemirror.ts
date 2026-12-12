// CodeMirror setup for the code artifact (T-064): hub theme from design tokens, syntax
// colours from the `syntax-*` tokens, and language support loaded per file extension. This
// module is only imported by CodeArtifact, itself a lazy chunk, so none of it loads until a
// file is opened.
import { HighlightStyle, StreamLanguage, syntaxHighlighting, type LanguageSupport } from "@codemirror/language";
import { EditorView } from "@codemirror/view";
import type { Extension } from "@codemirror/state";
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
  ".cm-panel.cm-search": { padding: "6px 10px", fontFamily: "var(--font-sans)", fontSize: "12px" },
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

export const hubHighlight = syntaxHighlighting(
  HighlightStyle.define([
    {
      tag: [t.keyword, t.controlKeyword, t.moduleKeyword, t.operatorKeyword, t.modifier],
      color: "var(--syntax-keyword)",
    },
    { tag: [t.string, t.special(t.string), t.regexp, t.character], color: "var(--syntax-string)" },
    { tag: [t.number, t.bool, t.null, t.atom, t.constant(t.name)], color: "var(--syntax-number)" },
    { tag: [t.typeName, t.className, t.namespace, t.standard(t.typeName)], color: "var(--syntax-type)" },
    {
      tag: [
        t.function(t.variableName),
        t.function(t.propertyName),
        t.macroName,
        t.definition(t.function(t.variableName)),
      ],
      color: "var(--syntax-function)",
    },
    {
      tag: [t.comment, t.lineComment, t.blockComment, t.docComment],
      color: "var(--syntax-comment)",
      fontStyle: "italic",
    },
    { tag: [t.propertyName, t.attributeName], color: "var(--text)" },
    { tag: [t.variableName, t.definition(t.variableName)], color: "var(--text)" },
    { tag: [t.heading], color: "var(--text)", fontWeight: "600" },
    { tag: [t.link, t.url], color: "var(--syntax-function)", textDecoration: "underline" },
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
