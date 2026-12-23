// Mermaid diagram artifact (T-068): the source next to the rendered diagram (or either one
// alone), re-rendered as you type, with Ctrl+S to save, lines changed since the previous
// version tinted, zoom and fit, and SVG export. Mermaid (a few MB) loads only when a diagram
// opens, renders with securityLevel "strict" (labels sanitised, no click handlers or
// scripts), and takes its colours from the design tokens of the current theme.
import { useCallback, useEffect, useRef, useState } from "react";
import { Compartment, EditorState } from "@codemirror/state";
import { EditorView, keymap, lineNumbers } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { Button, Icon, Segmented, useToast } from "../ui";
import { api } from "./client";
import { changedField, changedLines, changedTheme, hubHighlight, hubTheme, setChanged } from "./codemirror";
import { BodyState, SubHeader, VersionPicker, useArtifactExport, useUnsaved } from "./parts";
import type { BodyProps } from "./ArtifactPanel";
import { addVersion, baseName, refreshArtifact, takePendingSource, type FileSpec } from "./store";

type Mode = "diagram" | "split" | "source";
type Mermaid = (typeof import("mermaid"))["default"];

let mermaidLoad: Promise<Mermaid> | null = null;
let renderSeq = 0;

/** Loads Mermaid once and themes it from the tokens in effect now. */
async function loadMermaid(): Promise<Mermaid> {
  mermaidLoad ??= import("mermaid").then((m) => m.default);
  const mermaid = await mermaidLoad;
  const css = getComputedStyle(document.documentElement);
  const v = (name: string) => css.getPropertyValue(name).trim();
  mermaid.initialize({
    startOnLoad: false,
    securityLevel: "strict",
    theme: "base",
    fontFamily: v("--font-sans") || "sans-serif",
    themeVariables: {
      background: v("--bg"),
      primaryColor: v("--surface-card"),
      primaryBorderColor: v("--line-strong"),
      primaryTextColor: v("--text"),
      secondaryColor: v("--surface-raised"),
      tertiaryColor: v("--surface-sunk"),
      lineColor: v("--text-tertiary"),
      textColor: v("--text-secondary"),
      mainBkg: v("--surface-card"),
      nodeBorder: v("--line-strong"),
      clusterBkg: v("--surface-sunk"),
      clusterBorder: v("--line"),
      edgeLabelBackground: v("--bg"),
      noteBkgColor: v("--surface-raised"),
      noteTextColor: v("--text"),
      actorBkg: v("--surface-card"),
      actorBorder: v("--line-strong"),
      actorTextColor: v("--text"),
      signalColor: v("--text-secondary"),
      signalTextColor: v("--text-secondary"),
    },
  });
  return mermaid;
}

/** "flowchart TD" → "flowchart"; comments and front matter skipped. */
function diagramType(src: string): string {
  const body = src.replace(/^---[\s\S]*?---\s*/, "");
  for (const line of body.split("\n")) {
    const t = line.trim();
    if (!t || t.startsWith("%%")) continue;
    return t.split(/[\s-]/)[0];
  }
  return "diagram";
}

interface Rendered {
  svg: string;
  nodes: number;
  edges: number;
}

export default function DiagramArtifact({ artifact, active }: BodyProps) {
  const spec = artifact.spec as FileSpec;
  const toast = useToast();
  const [text, setText] = useState<string | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [rendered, setRendered] = useState<Rendered | null>(null);
  const [renderError, setRenderError] = useState<string | null>(null);
  const [mode, setMode] = useState<Mode>("split");
  const [zoom, setZoom] = useState(1);
  const [viewing, setViewing] = useState<number | null>(null);
  const modified = useRef<number | null>(null);
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const canvas = useRef<HTMLDivElement>(null);
  const svgBox = useRef<HTMLDivElement>(null);
  const editable = useRef(new Compartment());

  const firstRev = useRef(true);
  useEffect(() => {
    let alive = true;
    const source = firstRev.current ? "opened" : takePendingSource(artifact.id);
    firstRev.current = false;
    api
      .readFile(spec.root, spec.path)
      .then((f) => {
        if (!alive) return;
        if (f.text === null) return setLoadError("This file isn't text.");
        modified.current = f.modifiedMs;
        setLoadError(null);
        setText(f.text);
        addVersion(artifact.id, f.text, source);
      })
      .catch((e) => alive && setLoadError(String(e)));
    return () => {
      alive = false;
    };
  }, [artifact.rev, artifact.id, spec.root, spec.path]);

  const versions = artifact.versions;
  const old = viewing !== null ? (versions.find((v) => v.n === viewing)?.text ?? "") : null;
  // The source on screen: an old version, the owner's unsaved draft, or the file.
  const source = old ?? draft ?? text ?? "";
  const shownN = viewing ?? versions[versions.length - 1]?.n ?? 0;
  const previousText = versions.find((v) => v.n === shownN - 1)?.text;
  const dirty = draft !== null && draft !== text;
  useUnsaved(artifact.id, dirty);

  const save = useCallback(async () => {
    if (draft === null || draft === text) return;
    try {
      const ms = await api.writeFile(spec.root, spec.path, draft, modified.current);
      modified.current = ms;
      setText(draft);
      setDraft(null);
      addVersion(artifact.id, draft, "owner");
      toast.show({ tone: "success", message: `Saved ${baseName(spec.path)}` });
    } catch (e) {
      toast.show({ tone: "danger", message: String(e) });
    }
  }, [draft, text, spec.root, spec.path, artifact.id, toast]);
  const saveRef = useRef(save);
  saveRef.current = save;

  // Source editor (kept out of the "diagram" mode so it doesn't cost anything there).
  useEffect(() => {
    if (!host.current || mode === "diagram") return;
    const v = new EditorView({
      parent: host.current,
      state: EditorState.create({
        doc: "",
        extensions: [
          lineNumbers(),
          history(),
          keymap.of([
            {
              key: "Mod-s",
              preventDefault: true,
              run: () => {
                void saveRef.current();
                return true;
              },
            },
            indentWithTab,
            ...defaultKeymap,
            ...historyKeymap,
          ]),
          hubTheme,
          hubHighlight,
          changedTheme,
          changedField,
          editable.current.of(EditorView.editable.of(true)),
          EditorView.updateListener.of((u) => {
            if (
              u.docChanged &&
              u.transactions.some(
                (t) =>
                  t.isUserEvent("input") || t.isUserEvent("delete") || t.isUserEvent("undo") || t.isUserEvent("redo"),
              )
            )
              setDraft(u.state.doc.toString());
          }),
        ],
      }),
    });
    view.current = v;
    return () => {
      v.destroy();
      view.current = null;
    };
  }, [mode === "diagram", text === null]); // eslint-disable-line react-hooks/exhaustive-deps

  // Push the source into the editor when it changes from outside (load, agent, version pick).
  useEffect(() => {
    const v = view.current;
    if (!v) return;
    const readOnly = viewing !== null;
    if (v.state.doc.toString() !== source) v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: source } });
    v.dispatch({
      effects: [
        setChanged.of(changedLines(previousText, source)),
        editable.current.reconfigure(EditorView.editable.of(!readOnly)),
      ],
    });
  }, [source, previousText, viewing, mode]);

  // Render, a moment after typing stops.
  useEffect(() => {
    if (!source.trim()) return;
    let alive = true;
    const t = setTimeout(async () => {
      try {
        const mermaid = await loadMermaid();
        await mermaid.parse(source);
        const { svg } = await mermaid.render(`hub-mermaid-${++renderSeq}`, source);
        if (!alive) return;
        const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
        setRendered({
          svg,
          nodes: doc.querySelectorAll(".node, .actor-top, .task, .classGroup, .er.entityBox, .statediagram-state")
            .length,
          edges: doc.querySelectorAll(
            ".edgePath, .flowchart-link, .messageLine0, .messageLine1, .relation, .transition",
          ).length,
        });
        setRenderError(null);
      } catch (e) {
        if (!alive) return;
        const msg = e instanceof Error ? e.message : String(e);
        setRenderError(msg.split("\n").slice(0, 3).join(" ").slice(0, 300));
        // Mermaid leaves its error graphic in the body; remove it.
        document.querySelectorAll('[id^="dhub-mermaid-"]').forEach((n) => n.remove());
      }
    }, 250);
    return () => {
      alive = false;
      clearTimeout(t);
    };
  }, [source]);

  useEffect(() => {
    if (active) view.current?.requestMeasure();
  }, [active]);

  const fit = useCallback(() => {
    const svg = svgBox.current?.querySelector("svg");
    const box = canvas.current;
    if (!svg || !box) return;
    const vb = svg.viewBox.baseVal;
    const w = vb?.width || svg.getBoundingClientRect().width;
    const h = vb?.height || svg.getBoundingClientRect().height;
    if (!w || !h) return;
    setZoom(Math.max(0.2, Math.min(2, Math.min((box.clientWidth - 48) / w, (box.clientHeight - 48) / h))));
  }, []);
  // Fit once per file, after the first render.
  const fitted = useRef(false);
  useEffect(() => {
    if (rendered && !fitted.current) {
      fitted.current = true;
      requestAnimationFrame(fit);
    }
  }, [rendered, fit]);

  useArtifactExport(artifact.id, { text: () => source, fileName: baseName(spec.path), openPath: spec.path });

  if (loadError && text === null) return <BodyState error={loadError} onRetry={() => refreshArtifact(artifact.id)} />;
  if (text === null) return <BodyState loading />;

  const svgName = `${baseName(spec.path).replace(/\.[^.]+$/, "")}.svg`;
  const exportSvg = () =>
    rendered &&
    void api.download(svgName, rendered.svg).then(
      (ok) => ok && toast.show({ tone: "success", message: `Saved ${svgName}` }),
      (e) => toast.show({ tone: "danger", message: String(e) }),
    );

  // CSS zoom (WebView2 is Chromium) scales the layout too, so scrolling follows the size.
  const svgStyle = { zoom };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            {dirty && (
              <Button size="sm" variant="primary" icon="save" onClick={() => void save()}>
                Save
              </Button>
            )}
            <VersionPicker versions={versions} viewing={viewing} onView={setViewing} />
            <Segmented
              size="sm"
              aria-label="Layout"
              value={mode}
              onChange={setMode}
              options={[
                { value: "diagram", label: "Diagram" },
                { value: "split", label: "Split" },
                { value: "source", label: "Source" },
              ]}
            />
            <Button size="sm" variant="ghost" icon="download" disabled={!rendered} onClick={exportSvg}>
              .svg
            </Button>
          </>
        }
      >
        <span className="truncate text-text">{baseName(spec.path)}</span>
        <span className="shrink-0 font-mono">Mermaid · {diagramType(source)}</span>
      </SubHeader>
      <div className="flex min-h-0 flex-1">
        {mode !== "diagram" && (
          <div
            className={`flex min-w-0 flex-col border-r border-line ${mode === "split" ? "w-[42%] shrink-0" : "flex-1"}`}
          >
            <div ref={host} className="min-h-0 flex-1 overflow-hidden" />
            <div className="flex h-8 shrink-0 items-center gap-1.5 border-t border-line px-3 text-[11px]">
              {renderError ? (
                <span className="flex min-w-0 items-center gap-1.5 text-danger" title={renderError}>
                  <Icon name="alert" size={12} />
                  <span className="truncate">{renderError}</span>
                </span>
              ) : rendered ? (
                <span className="flex items-center gap-1.5 text-success">
                  <Icon name="check" size={12} /> Valid · {rendered.nodes} nodes · {rendered.edges} edges
                </span>
              ) : (
                <span className="text-text-muted">Rendering…</span>
              )}
              {dirty && <span className="ml-auto text-text-muted">Unsaved · Ctrl+S</span>}
            </div>
          </div>
        )}
        {mode !== "source" && (
          <div className="relative min-w-0 flex-1">
            <div
              ref={canvas}
              className="absolute inset-0 overflow-auto bg-bg bg-[radial-gradient(var(--line)_1px,transparent_1px)] [background-size:16px_16px]"
            >
              {rendered ? (
                <div className="inline-block p-6">
                  <div
                    ref={svgBox}
                    style={svgStyle}
                    className={renderError ? "opacity-40" : ""}
                    // Mermaid's strict mode sanitises labels and drops scripts and handlers.
                    dangerouslySetInnerHTML={{ __html: rendered.svg }}
                  />
                </div>
              ) : renderError ? (
                <BodyState error={`This diagram doesn't render. ${renderError}`} />
              ) : (
                <BodyState loading />
              )}
            </div>
            <div className="absolute right-3 bottom-3 flex items-center gap-1 rounded-lg border border-line bg-surface-card p-1 shadow-overlay">
              <Button
                size="sm"
                variant="ghost"
                iconOnly
                icon="minimize"
                aria-label="Zoom out"
                onClick={() => setZoom((z) => Math.max(0.2, z / 1.2))}
              />
              <span className="w-11 text-center font-mono text-[11px] text-text-secondary">
                {Math.round(zoom * 100)}%
              </span>
              <Button
                size="sm"
                variant="ghost"
                iconOnly
                icon="plus"
                aria-label="Zoom in"
                onClick={() => setZoom((z) => Math.min(4, z * 1.2))}
              />
              <Button size="sm" variant="ghost" iconOnly icon="maximize" aria-label="Fit to the view" onClick={fit} />
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
