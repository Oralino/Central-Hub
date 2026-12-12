// The live component sandbox's runtime (T-066). Bundled on its own (scripts/sandbox-plugin.ts)
// into one script that the hub posts to the sandbox page, which has no network and no access
// to the hub. It compiles the component's files with Sucrase, links them with a small
// `require`, and renders the chosen export with the given props. Only React and the
// component's own files can be imported; anything else is reported as an error.
import * as React from "react";
import * as ReactDOM from "react-dom";
import * as ReactDOMClient from "react-dom/client";
import * as JsxRuntime from "react/jsx-runtime";
import { transform } from "sucrase";

interface RenderMessage {
  type: "hub-render";
  /** Root-relative path -> source. */
  files: Record<string, string>;
  entry: string;
  /** Stylesheets loaded before the entry (the project's Tailwind CSS). */
  styles?: string[];
  exportName: string | null;
  props: Record<string, unknown>;
  /** Tailwind's browser build, when the project uses Tailwind (sent once). */
  tailwind?: string;
}

const hub = window.parent;
const post = (msg: Record<string, unknown>) => hub.postMessage(msg, "*");

const BUILTINS: Record<string, unknown> = {
  react: React,
  "react-dom": ReactDOM,
  "react-dom/client": ReactDOMClient,
  "react/jsx-runtime": JsxRuntime,
  "react/jsx-dev-runtime": JsxRuntime,
};
const EXTS = ["", ".tsx", ".ts", ".jsx", ".js", ".css", "/index.tsx", "/index.ts", "/index.jsx", "/index.js"];

function join(from: string, spec: string): string {
  const parts = from.split("/").slice(0, -1);
  for (const seg of spec.split("/")) {
    if (seg === "..") parts.pop();
    else if (seg !== "." && seg !== "") parts.push(seg);
  }
  return parts.join("/");
}

function errorText(e: unknown): string {
  return e instanceof Error ? `${e.name}: ${e.message}` : String(e);
}

let root: ReactDOMClient.Root | null = null;
let tailwindLoaded = false;

// Errors and console messages from the component go to the hub.
for (const level of ["log", "warn", "error"] as const) {
  const orig = console[level].bind(console);
  console[level] = (...args: unknown[]) => {
    post({ type: "hub-console", level, text: args.map((a) => (typeof a === "string" ? a : errorText(a))).join(" ") });
    orig(...args);
  };
}
addEventListener("error", (e) => post({ type: "hub-error", message: e.error ? errorText(e.error) : e.message }));
addEventListener("unhandledrejection", (e) => post({ type: "hub-error", message: errorText(e.reason) }));

class Boundary extends React.Component<{ children: React.ReactNode }, { error: unknown }> {
  state = { error: null as unknown };
  static getDerivedStateFromError(error: unknown) {
    return { error };
  }
  componentDidCatch(error: unknown) {
    post({ type: "hub-error", message: errorText(error) });
  }
  render() {
    return this.state.error ? null : this.props.children;
  }
}

function render(msg: RenderMessage) {
  const start = performance.now();
  if (msg.tailwind && !tailwindLoaded) {
    tailwindLoaded = true;
    (0, eval)(msg.tailwind);
  }
  document.querySelectorAll("style[data-hub]").forEach((s) => s.remove());
  const cache = new Map<string, { exports: Record<string, unknown> }>();

  const load = (path: string): Record<string, unknown> => {
    const hit = cache.get(path);
    if (hit) return hit.exports;
    const source = msg.files[path];
    if (source === undefined) throw new Error(`${path} couldn't be read.`);
    const mod = { exports: {} as Record<string, unknown> };
    cache.set(path, mod);
    if (path.endsWith(".css")) {
      const style = document.createElement("style");
      style.dataset.hub = "";
      // Tailwind's browser build compiles `text/tailwindcss` styles (theme, @apply).
      if (tailwindLoaded) style.type = "text/tailwindcss";
      style.textContent = source;
      document.head.appendChild(style);
      return mod.exports;
    }
    const code = transform(source, {
      transforms: ["typescript", "jsx", "imports"],
      jsxRuntime: "automatic",
      production: true,
      filePath: path,
    }).code;
    const require = (spec: string) => {
      if (spec in BUILTINS) return BUILTINS[spec];
      if (!spec.startsWith("."))
        throw new Error(`"${spec}" isn't available in the sandbox (only React and the project's own files are).`);
      const base = join(path, spec);
      const found = EXTS.map((e) => base + e).find((p) => p in msg.files);
      if (!found) throw new Error(`${spec} (imported by ${path}) couldn't be found.`);
      return load(found);
    };
    new Function("require", "module", "exports", code)(require, mod, mod.exports);
    return mod.exports;
  };

  try {
    for (const css of msg.styles ?? []) load(css);
    const exports = load(msg.entry);
    const components = Object.keys(exports).filter(
      (k) =>
        k !== "previews" &&
        (typeof exports[k] === "function" ||
          (typeof exports[k] === "object" && exports[k] !== null && "$$typeof" in (exports[k] as object))),
    );
    const previews =
      exports.previews && typeof exports.previews === "object" ? JSON.parse(JSON.stringify(exports.previews)) : null;
    const name =
      msg.exportName && components.includes(msg.exportName)
        ? msg.exportName
        : components.includes("default")
          ? "default"
          : components[0];
    if (!name) throw new Error(`${msg.entry} exports no component.`);
    const Comp = exports[name] as React.ComponentType<Record<string, unknown>>;
    // With no props typed yet, start from the file's first preset rather than rendering with none.
    const first = previews ? Object.values(previews as Record<string, unknown>)[0] : undefined;
    const props =
      Object.keys(msg.props).length === 0 && first && typeof first === "object"
        ? (first as Record<string, unknown>)
        : msg.props;
    const el = document.getElementById("root")!;
    root ??= ReactDOMClient.createRoot(el);
    ReactDOM.flushSync(() => {
      root!.render(React.createElement(Boundary, { key: Math.random(), children: React.createElement(Comp, props) }));
    });
    post({ type: "hub-rendered", ms: Math.round(performance.now() - start), components, exportName: name, previews });
  } catch (e) {
    root?.render(null);
    post({ type: "hub-error", message: errorText(e), compile: true });
  }
}

addEventListener("message", (e) => {
  if (e.source !== hub || !e.data || e.data.type !== "hub-render") return;
  render(e.data as RenderMessage);
});
post({ type: "hub-runtime-ready" });
