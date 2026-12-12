// Live component artifact (T-066): one React component file rendered with props, next to its
// code. The component runs in a sandbox page served by the hub (preview.rs) and framed with
// `sandbox="allow-scripts"`: no network, no files, no access to the hub. The hub reads the file
// and the project files it imports, and posts them with the runtime (React, React DOM and
// Sucrase, bundled by vite.config.ts). It re-renders when the agent edits any of them.
// Presets come from an exported `previews` object (name -> props) in the file.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { EditorState, RangeSetBuilder, StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView, lineNumbers, type DecorationSet } from "@codemirror/view";
import runtime from "virtual:sandbox-runtime";
import { Badge, Button, EmptyState, Icon, Menu, MenuButton, MenuItem, Segmented, Spinner, textareaClass } from "../ui";
import { api } from "./client";
import { hubHighlight, hubTheme, languageFor } from "./codemirror";
import { BodyState, SubHeader, VersionPicker, useArtifactExport } from "./parts";
import { addVersion, baseName, refreshArtifact, takePendingSource, type ArtifactSpec } from "./store";
import type { BodyProps } from "./ArtifactPanel";

type ComponentSpec = Extract<ArtifactSpec, { kind: "component" }>;
type Mode = "both" | "preview" | "code";

const MAX_FILES = 60;
const IMPORT_RE = /(?:import|export)\s+(?:[^'"]*?\s+from\s+)?["']([^"']+)["']|import\(\s*["']([^"']+)["']\s*\)/g;
const EXTS = ["", ".tsx", ".ts", ".jsx", ".js", ".css", "/index.tsx", "/index.ts", "/index.jsx", "/index.js"];
const TAILWIND_CSS = [
  "src/index.css",
  "src/styles.css",
  "src/app.css",
  "src/globals.css",
  "app/globals.css",
  "styles/globals.css",
];

function joinPath(from: string, spec: string): string {
  const parts = from.split("/").slice(0, -1);
  for (const seg of spec.split("/")) {
    if (seg === "..") parts.pop();
    else if (seg !== "." && seg !== "") parts.push(seg);
  }
  return parts.join("/");
}

/** The entry file and every project file it imports, by relative path. */
async function collect(root: string, entry: string): Promise<{ files: Record<string, string>; missing: string[] }> {
  const files: Record<string, string> = {};
  const missing: string[] = [];
  const queue = [entry];
  while (queue.length && Object.keys(files).length < MAX_FILES) {
    const path = queue.shift()!;
    if (path in files) continue;
    const f = await api.readFile(root, path);
    if (f.text === null) throw new Error(`${path} isn't a text file.`);
    files[path] = f.text;
    if (path.endsWith(".css")) continue;
    for (const m of f.text.matchAll(IMPORT_RE)) {
      const spec = m[1] ?? m[2];
      if (!spec?.startsWith(".")) continue;
      const base = joinPath(path, spec);
      let found: string | null = null;
      for (const ext of EXTS) {
        const candidate = base + ext;
        if (candidate in files) {
          found = candidate;
          break;
        }
        try {
          const c = await api.readFile(root, candidate);
          if (c.text !== null) {
            found = candidate;
            break;
          }
        } catch {
          // Not this extension.
        }
      }
      if (found) queue.push(found);
      else missing.push(spec);
    }
  }
  return { files, missing };
}

/** Whether the project uses Tailwind, and its main stylesheet if one is found. */
async function tailwindSetup(root: string): Promise<{ on: boolean; css: [string, string] | null }> {
  try {
    const pkg = await api.readFile(root, "package.json");
    if (!pkg.text || !/"tailwindcss"\s*:/.test(pkg.text)) return { on: false, css: null };
  } catch {
    return { on: false, css: null };
  }
  for (const p of TAILWIND_CSS) {
    try {
      const f = await api.readFile(root, p);
      if (f.text && f.text.includes("tailwindcss")) return { on: true, css: [p, f.text] };
    } catch {
      // Not there.
    }
  }
  return { on: true, css: null };
}

// Lines that changed since the previous version are tinted, as in the mockup.
const setChanged = StateEffect.define<number[]>();
const changedField = StateField.define<DecorationSet>({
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
const changedTheme = EditorView.theme({ ".cm-hub-changed": { backgroundColor: "var(--success-tint)" } });

function changedLines(before: string | undefined, after: string): number[] {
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

export default function ComponentArtifact({ artifact, active }: BodyProps) {
  const spec = artifact.spec as ComponentSpec;
  const frame = useRef<HTMLIFrameElement>(null);
  const codeHost = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const [sandbox, setSandbox] = useState<string | null>(null);
  const [ready, setReady] = useState(false);
  const [files, setFiles] = useState<Record<string, string> | null>(null);
  const [missing, setMissing] = useState<string[]>([]);
  const [tailwind, setTailwind] = useState<{ on: boolean; css: [string, string] | null }>({ on: false, css: null });
  const [loadError, setLoadError] = useState<string | null>(null);
  const [mode, setMode] = useState<Mode>("both");
  const [propsText, setPropsText] = useState("{}");
  const [propsError, setPropsError] = useState<string | null>(null);
  const [preset, setPreset] = useState<string | null>(null);
  const [previews, setPreviews] = useState<Record<string, Record<string, unknown>> | null>(null);
  const [components, setComponents] = useState<string[]>([]);
  const [exportName, setExportName] = useState<string | null>(spec.exportName ?? null);
  const [status, setStatus] = useState<{ ms: number } | null>(null);
  const [errors, setErrors] = useState<string[]>([]);
  const [viewing, setViewing] = useState<number | null>(null);
  const tailwindCode = useRef<string | null>(null);
  const sentTailwind = useRef(false);

  // Load the files (and again whenever the agent edits files in the project).
  const firstRev = useRef(true);
  useEffect(() => {
    let alive = true;
    const source = firstRev.current ? "opened" : takePendingSource(artifact.id);
    firstRev.current = false;
    (async () => {
      try {
        const [{ files: f, missing: m }, tw] = await Promise.all([
          collect(spec.root, spec.path),
          tailwindSetup(spec.root),
        ]);
        if (!alive) return;
        if (tw.on && !tailwindCode.current) tailwindCode.current = (await import("@tailwindcss/browser?raw")).default;
        setLoadError(null);
        setTailwind(tw);
        setMissing(m);
        setFiles(f);
        addVersion(artifact.id, f[spec.path], source);
      } catch (e) {
        if (alive) setLoadError(String(e));
      }
    })();
    return () => {
      alive = false;
    };
  }, [artifact.rev, artifact.id, spec.root, spec.path]);

  useEffect(() => {
    api
      .sandboxUrl()
      .then(setSandbox)
      .catch((e) => setLoadError(String(e)));
  }, []);

  const props = useMemo(() => {
    try {
      const v = JSON.parse(propsText || "{}");
      if (typeof v !== "object" || v === null || Array.isArray(v)) throw new Error("Props must be a JSON object.");
      return v as Record<string, unknown>;
    } catch {
      return null;
    }
  }, [propsText]);
  useEffect(() => {
    if (props === null) {
      try {
        JSON.parse(propsText);
        setPropsError("Props must be a JSON object.");
      } catch (e) {
        setPropsError(e instanceof Error ? e.message : String(e));
      }
    } else setPropsError(null);
  }, [props, propsText]);

  const render = useCallback(() => {
    const win = frame.current?.contentWindow;
    if (!win || !ready || !files || !props) return;
    setErrors([]);
    const all = { ...files };
    if (tailwind.css) all[tailwind.css[0]] = tailwind.css[1];
    win.postMessage(
      {
        type: "hub-render",
        files: all,
        entry: spec.path,
        styles: tailwind.css ? [tailwind.css[0]] : [],
        exportName,
        props,
        tailwind: tailwind.on && !sentTailwind.current ? (tailwindCode.current ?? undefined) : undefined,
      },
      "*",
    );
    if (tailwind.on && tailwindCode.current) sentTailwind.current = true;
  }, [ready, files, props, tailwind, exportName, spec.path]);

  useEffect(() => {
    render();
  }, [render]);

  // Messages from the sandbox.
  useEffect(() => {
    const onMessage = (e: MessageEvent) => {
      if (!frame.current || e.source !== frame.current.contentWindow || !e.data) return;
      const d = e.data as Record<string, unknown>;
      switch (d.type) {
        case "hub-sandbox-ready":
          setReady(false);
          sentTailwind.current = false;
          frame.current.contentWindow?.postMessage({ type: "hub-runtime", code: runtime }, "*");
          break;
        case "hub-runtime-ready":
          setReady(true);
          break;
        case "hub-rendered": {
          setStatus({ ms: Number(d.ms) });
          setComponents((d.components as string[]) ?? []);
          setExportName(String(d.exportName));
          const p = d.previews as Record<string, Record<string, unknown>> | null;
          setPreviews(p);
          break;
        }
        case "hub-error":
          setErrors((er) => [...er, String(d.message)].slice(-20));
          if (d.compile) setStatus(null);
          break;
        case "hub-console":
          if (d.level === "error") setErrors((er) => [...er, String(d.text)].slice(-20));
          break;
      }
    };
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, []);

  // The first preset fills the props once, unless the owner has typed their own.
  useEffect(() => {
    if (!previews || preset !== null || propsText !== "{}") return;
    const first = Object.keys(previews)[0];
    if (first) {
      setPreset(first);
      setPropsText(JSON.stringify(previews[first], null, 2));
    }
  }, [previews, preset, propsText]);

  // Read-only code view, with lines changed since the previous version tinted.
  const versions = artifact.versions;
  const shownText = viewing !== null ? (versions.find((v) => v.n === viewing)?.text ?? "") : (files?.[spec.path] ?? "");
  const shownN = viewing ?? versions[versions.length - 1]?.n;
  const previousText = versions.find((v) => v.n === (shownN ?? 0) - 1)?.text;
  useEffect(() => {
    if (!codeHost.current || mode === "preview") return;
    const v = new EditorView({
      parent: codeHost.current,
      state: EditorState.create({
        doc: "",
        extensions: [
          lineNumbers(),
          EditorState.readOnly.of(true),
          EditorView.editable.of(false),
          hubTheme,
          hubHighlight,
          changedTheme,
          changedField,
        ],
      }),
    });
    view.current = v;
    languageFor(spec.path)
      ?.load()
      .then((ext) => v.dispatch({ effects: StateEffect.appendConfig.of(ext) }))
      .catch(() => {});
    return () => {
      v.destroy();
      view.current = null;
    };
  }, [mode === "preview", spec.path]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const v = view.current;
    if (!v) return;
    v.dispatch({
      changes: { from: 0, to: v.state.doc.length, insert: shownText },
      effects: setChanged.of(changedLines(previousText, shownText)),
    });
  }, [shownText, previousText, mode]);

  useArtifactExport(artifact.id, {
    text: () => files?.[spec.path] ?? "",
    fileName: baseName(spec.path),
    openPath: spec.path,
  });

  useEffect(() => {
    if (active) view.current?.requestMeasure();
  }, [active]);

  const presetNames = previews ? Object.keys(previews) : [];
  const pickPreset = (name: string) => {
    if (!previews?.[name]) return;
    setPreset(name);
    setPropsText(JSON.stringify(previews[name], null, 2));
  };

  if (loadError && !files) return <BodyState error={loadError} onRetry={() => refreshArtifact(artifact.id)} />;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            {components.length > 1 && (
              <Menu
                label="Component"
                width={220}
                trigger={(t) => (
                  <MenuButton trigger={t} icon="code" aria-label="Component">
                    {exportName === "default" ? "Default export" : exportName}
                  </MenuButton>
                )}
              >
                {components.map((c) => (
                  <MenuItem key={c} checked={c === exportName} onSelect={() => setExportName(c)}>
                    {c === "default" ? "Default export" : c}
                  </MenuItem>
                ))}
              </Menu>
            )}
            {versions.length > 0 && <VersionPicker versions={versions} viewing={viewing} onView={setViewing} />}
            <Segmented<Mode>
              size="sm"
              aria-label="Layout"
              value={mode}
              onChange={setMode}
              options={[
                { value: "both", label: "Code + preview" },
                { value: "preview", label: "Preview" },
                { value: "code", label: "Code" },
              ]}
            />
            <Button
              variant="ghost"
              size="sm"
              icon="refresh"
              iconOnly
              aria-label="Reload"
              onClick={() => refreshArtifact(artifact.id)}
            />
          </>
        }
      >
        <span className="min-w-0 truncate font-mono text-text-secondary" title={spec.path}>
          {baseName(spec.path)}
        </span>
        <Badge icon="shield" title="The component can't use the network or read files, and can't reach the hub.">
          Sandbox · no network, no files
        </Badge>
        {status && (
          <span className="flex shrink-0 items-center gap-1.5 font-mono text-[11px] whitespace-nowrap text-success">
            <span className="size-1.5 shrink-0 rounded-full bg-success" /> hot reload
          </span>
        )}
      </SubHeader>

      <div className="flex min-h-0 flex-1">
        {mode !== "preview" && (
          <div className={`flex min-h-0 min-w-0 flex-col ${mode === "both" ? "w-1/2 border-r border-line" : "flex-1"}`}>
            <div ref={codeHost} className="min-h-0 flex-1 overflow-hidden" />
            <div className="shrink-0 border-t border-line px-3 py-3">
              <div className="mb-2 flex items-center gap-2">
                <span className="text-[11px] font-medium tracking-[.04em] text-text-tertiary uppercase">Props</span>
                {propsError && <span className="truncate text-[11px] text-danger">{propsError}</span>}
              </div>
              <textarea
                aria-label="Props as JSON"
                value={propsText}
                spellCheck={false}
                onChange={(e) => {
                  setPropsText(e.target.value);
                  setPreset(null);
                }}
                className={`${textareaClass} h-24 font-mono text-[12px]`}
              />
              {presetNames.length > 0 && (
                <div className="mt-2">
                  {presetNames.length <= 5 ? (
                    <Segmented
                      size="sm"
                      aria-label="Preview presets"
                      value={preset ?? ""}
                      onChange={pickPreset}
                      options={presetNames.map((n) => ({ value: n, label: n }))}
                    />
                  ) : (
                    <Menu
                      label="Presets"
                      width={220}
                      trigger={(t) => (
                        <MenuButton trigger={t} icon="layers" aria-label="Preview presets">
                          {preset ?? "Presets"}
                        </MenuButton>
                      )}
                    >
                      {presetNames.map((n) => (
                        <MenuItem key={n} checked={n === preset} onSelect={() => pickPreset(n)}>
                          {n}
                        </MenuItem>
                      ))}
                    </Menu>
                  )}
                </div>
              )}
            </div>
          </div>
        )}
        <div className={`relative flex min-h-0 min-w-0 flex-col ${mode === "code" ? "hidden" : "flex-1"}`}>
          <div
            className="relative min-h-0 flex-1"
            style={{
              backgroundImage: "radial-gradient(var(--line-strong) 1px, transparent 1px)",
              backgroundSize: "16px 16px",
            }}
          >
            {sandbox ? (
              <iframe
                ref={frame}
                title={`Live preview of ${baseName(spec.path)}`}
                src={sandbox}
                sandbox="allow-scripts"
                className="absolute inset-0 size-full border-0 bg-transparent"
              />
            ) : (
              <div className="flex h-full items-center justify-center">
                <Spinner />
              </div>
            )}
            {(errors.length > 0 || missing.length > 0) && (
              <div className="absolute inset-x-3 bottom-3 max-h-[45%] overflow-auto rounded-lg border border-danger bg-surface-overlay p-3 font-mono text-[12px] text-danger shadow-overlay">
                {missing.map((m) => (
                  <div key={m}>{m} couldn't be found in the project.</div>
                ))}
                {errors.map((e, i) => (
                  <div key={i} className="break-words whitespace-pre-wrap">
                    {e}
                  </div>
                ))}
              </div>
            )}
          </div>
          <div className="flex h-8 shrink-0 items-center gap-3 border-t border-line px-3 font-mono text-[11px]">
            {status && errors.length === 0 ? (
              <span className="flex items-center gap-1.5 text-success">
                <Icon name="check" size={12} /> rendered in {status.ms} ms
              </span>
            ) : !ready ? (
              <span className="text-text-muted">Starting the sandbox…</span>
            ) : null}
            <span className={errors.length ? "text-danger" : "text-text-muted"}>
              {errors.length} error{errors.length === 1 ? "" : "s"}
            </span>
            <span className="ml-auto text-text-muted">React 19{tailwind.on ? " · Tailwind" : ""}</span>
          </div>
        </div>
      </div>
      {!files && !loadError && (
        <div className="absolute inset-0 flex items-center justify-center">
          <EmptyState icon="eye" title="Loading the component" />
        </div>
      )}
    </div>
  );
}
