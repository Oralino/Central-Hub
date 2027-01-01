// Design canvas artifact (T-070): the screens an agent designed, side by side on a canvas
// you can pan and zoom, with the flow between them, a minimap, comments pinned to a spot on a
// screen (sent to the chat together), and the screens that changed since the last load
// marked. The canvas is a `*.canvas.json` file:
//
//   { "name": "Onboarding", "frames": [
//       { "name": "Welcome", "file": "design/welcome.html", "width": 375, "height": 640 },
//       { "name": "Your business", "html": "<main>…</main>", "x": 480, "y": 0 } ],
//     "flows": [["Welcome", "Your business"]] }
//
// Each screen is static HTML and CSS drawn in an iframe with sandbox="" (no scripts, no
// forms, no navigation) that inherits the app's CSP (no network). `file` paths are relative
// to the canvas file and must stay inside the project.
import { useCallback, useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { Badge, Button, Icon, Menu, MenuButton, MenuItem, MenuSeparator, textareaClass, useToast } from "../ui";
import { api } from "./client";
import { CANVAS_SHEET_CSS, FRAME_CSS } from "./exportCss";
import { BodyState, SubHeader, VersionPicker, useArtifactExport } from "./parts";
import type { BodyProps } from "./ArtifactPanel";
import {
  addVersion,
  baseName,
  openArtifact,
  refreshArtifact,
  sendToAgent,
  takePendingSource,
  type FileSpec,
} from "./store";

type Tool = "select" | "hand" | "comment";

interface FrameSpec {
  name: string;
  file?: string;
  html?: string;
  width?: number;
  height?: number;
  x?: number;
  y?: number;
}

interface CanvasSpec {
  name?: string;
  frames: FrameSpec[];
  flows?: [string, string][];
}

interface Frame {
  name: string;
  file?: string;
  html: string | null;
  error?: string;
  x: number;
  y: number;
  w: number;
  h: number;
  changed: boolean;
}

interface Pin {
  id: number;
  frame: string;
  /** Position inside the frame, in frame pixels. */
  x: number;
  y: number;
  text: string;
}

const GAP = 96;
const LABEL = 28;
const MAX_FRAMES = 40;

/** `design/a.html` next to `design/onboarding.canvas.json`; null when it leaves the project. */
function joinPath(canvasPath: string, rel: string): string | null {
  if (/^([a-z]:|[\\/])/i.test(rel)) return null;
  const parts = canvasPath.split(/[\\/]/).slice(0, -1);
  for (const seg of rel.split(/[\\/]/)) {
    if (seg === "..") {
      if (!parts.length) return null;
      parts.pop();
    } else if (seg && seg !== ".") parts.push(seg);
  }
  return parts.join("/");
}

/** Text or attribute value made safe to place in HTML. */
export function escapeHtml(v: unknown): string {
  return String(v)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/** A frame's HTML as a full page: base styles so a bare fragment still looks like a screen. */
function page(html: string): string {
  if (/<html[\s>]/i.test(html)) return html;
  return `<!DOCTYPE html><html><head><meta charset="utf-8"><style>${FRAME_CSS}</style></head><body>${html}</body></html>`;
}

function parseCanvas(text: string): CanvasSpec {
  const data = JSON.parse(text) as unknown;
  const frames = Array.isArray(data) ? data : (data as { frames?: unknown }).frames;
  if (!Array.isArray(frames)) throw new Error('Expected a "frames" list.');
  const spec = (Array.isArray(data) ? {} : data) as CanvasSpec;
  return {
    name: typeof spec.name === "string" ? spec.name : undefined,
    frames: frames
      .filter((f): f is FrameSpec => !!f && typeof f === "object" && typeof (f as FrameSpec).name === "string")
      .slice(0, MAX_FRAMES),
    flows: Array.isArray(spec.flows) ? spec.flows.filter((f) => Array.isArray(f) && f.length === 2) : [],
  };
}

export default function CanvasArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as FileSpec;
  const toast = useToast();
  const [text, setText] = useState<string | null>(null);
  const [canvas, setCanvas] = useState<CanvasSpec | null>(null);
  const [frames, setFrames] = useState<Frame[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [viewing, setViewing] = useState<number | null>(null);
  const [tool, setTool] = useState<Tool>("select");
  const [view, setView] = useState({ x: 40, y: 40, k: 0.6 });
  const [box, setBox] = useState({ w: 0, h: 0 });
  const [selected, setSelected] = useState<string | null>(null);
  const [pins, setPins] = useState<Pin[]>([]);
  const [draft, setDraft] = useState<{ frame: string; x: number; y: number } | null>(null);
  const [note, setNote] = useState("");
  const stage = useRef<HTMLDivElement>(null);
  const lastHtml = useRef(new Map<string, string>());
  const fitted = useRef(false);

  const firstRev = useRef(artifact.rev);
  useEffect(() => {
    let alive = true;
    const source = artifact.rev === firstRev.current ? "opened" : takePendingSource(artifact.id);
    api.readFile(spec.root, spec.path).then(
      (f) => {
        if (!alive) return;
        if (f.text === null)
          return setError(f.tooLarge ? "This canvas is too large to show here." : "This file isn't text.");
        setText(f.text);
        addVersion(artifact.id, f.text, source);
      },
      (e) => alive && setError(String(e)),
    );
    return () => {
      alive = false;
    };
    // A reload also re-reads every screen: the agent may have changed a screen file only.
  }, [artifact.rev, artifact.id, spec.root, spec.path]);

  const versions = artifact.versions;
  const shown = viewing !== null ? versions.find((v) => v.n === viewing)?.text : (text ?? undefined);

  useEffect(() => {
    if (shown === undefined) return;
    try {
      setCanvas(parseCanvas(shown));
      setError(null);
    } catch (e) {
      setCanvas(null);
      setError(`This canvas couldn't be read: ${e instanceof Error ? e.message : String(e)}`);
    }
  }, [shown]);

  // Screens: read the files, lay them out (a row unless x/y are given), mark changes.
  useEffect(() => {
    if (!canvas) return;
    let alive = true;
    (async () => {
      let x = 0;
      const out = await Promise.all(
        canvas.frames.map(async (f): Promise<Omit<Frame, "x" | "y" | "changed">> => {
          const w = Math.min(Math.max(f.width ?? 375, 120), 2400);
          const h = Math.min(Math.max(f.height ?? 720, 120), 2400);
          if (typeof f.html === "string") return { name: f.name, html: f.html, w, h };
          const path = f.file ? joinPath(spec.path, f.file) : null;
          if (!path)
            return { name: f.name, html: null, w, h, error: f.file ? "Outside the project" : "No file or html" };
          try {
            const c = await api.readFile(spec.root, path);
            return { name: f.name, file: path, html: c.text, w, h, error: c.text === null ? "Not text" : undefined };
          } catch (e) {
            return { name: f.name, file: path, html: null, w, h, error: String(e) };
          }
        }),
      );
      if (!alive) return;
      const placed = out.map((f, i) => {
        const s = canvas.frames[i];
        const fx = typeof s.x === "number" ? s.x : x;
        const fy = typeof s.y === "number" ? s.y : 0;
        x = Math.max(x, fx + f.w + GAP);
        const before = lastHtml.current.get(f.name);
        const changed = viewing === null && before !== undefined && before !== (f.html ?? "");
        return { ...f, x: fx, y: fy, changed };
      });
      if (viewing === null) for (const f of placed) lastHtml.current.set(f.name, f.html ?? "");
      setFrames(placed);
    })();
    return () => {
      alive = false;
    };
    // artifact.rev: a screen file changed while the canvas file itself didn't.
  }, [canvas, spec.root, spec.path, viewing, artifact.rev]);

  useEffect(() => {
    const el = stage.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setBox({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, [canvas]);

  const bounds = useMemo(() => {
    if (!frames.length) return { x: 0, y: 0, w: 1, h: 1 };
    const x0 = Math.min(...frames.map((f) => f.x));
    const y0 = Math.min(...frames.map((f) => f.y)) - LABEL;
    const x1 = Math.max(...frames.map((f) => f.x + f.w));
    const y1 = Math.max(...frames.map((f) => f.y + f.h));
    return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
  }, [frames]);

  const fit = useCallback(() => {
    if (!box.w || !frames.length) return;
    const k = Math.min(1, (box.w - 80) / bounds.w, (box.h - 80) / bounds.h);
    setView({ k, x: (box.w - bounds.w * k) / 2 - bounds.x * k, y: (box.h - bounds.h * k) / 2 - bounds.y * k });
  }, [box, bounds, frames.length]);
  useEffect(() => {
    if (!fitted.current && frames.length && box.w) {
      fitted.current = true;
      fit();
    }
  }, [frames.length, box.w, fit]);

  const zoomAt = (k: number, cx = box.w / 2, cy = box.h / 2) =>
    setView((v) => {
      const nk = Math.min(4, Math.max(0.1, k));
      return { k: nk, x: cx - ((cx - v.x) / v.k) * nk, y: cy - ((cy - v.y) / v.k) * nk };
    });
  const onWheel = (e: React.WheelEvent) => {
    const r = stage.current!.getBoundingClientRect();
    if (e.ctrlKey || e.metaKey) zoomAt(view.k * (e.deltaY < 0 ? 1.15 : 0.87), e.clientX - r.left, e.clientY - r.top);
    else setView((v) => ({ ...v, x: v.x - e.deltaX, y: v.y - e.deltaY }));
  };

  // Drag the background (or anything, with the hand tool or the middle button) to pan.
  const panStart = (e: ReactPointerEvent<HTMLDivElement>) => {
    const onFrame = (e.target as HTMLElement).closest("[data-frame]");
    if (tool !== "hand" && e.button !== 1 && onFrame) return;
    if (tool === "select" && !onFrame) setSelected(null);
    const sx = e.clientX;
    const sy = e.clientY;
    const start = view;
    e.currentTarget.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) =>
      setView({ ...start, x: start.x + ev.clientX - sx, y: start.y + ev.clientY - sy });
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const frameClick = (f: Frame, e: React.MouseEvent<HTMLDivElement>) => {
    if (tool === "comment") {
      const r = e.currentTarget.getBoundingClientRect();
      setDraft({ frame: f.name, x: (e.clientX - r.left) / view.k, y: (e.clientY - r.top) / view.k });
      setNote("");
      setSelected(f.name);
    } else if (tool === "select") setSelected(f.name);
  };

  const addPin = () => {
    if (!draft || !note.trim()) return;
    setPins((p) => [...p, { id: Date.now(), ...draft, text: note.trim() }]);
    setDraft(null);
    setNote("");
  };
  const sendPins = () => {
    const name = canvas?.name ?? baseName(spec.path);
    const body = [
      `Comments on the design canvas "${name}" (${spec.path}):`,
      ...pins.map((p, i) => `${i + 1}. ${p.frame}, near (${Math.round(p.x)}, ${Math.round(p.y)}): ${p.text}`),
    ].join("\n");
    if (sendToAgent(body)) {
      toast.show({ tone: "success", message: "Comments added to the chat's message box" });
      setPins([]);
    } else
      void navigator.clipboard
        .writeText(body)
        .then(() =>
          toast.show({ tone: "info", message: "No chat is open here, so the comments were copied to the clipboard." }),
        );
  };

  const download = (name: string, body: string) =>
    void api.download(name, body).then(
      (ok) => ok && toast.show({ tone: "success", message: `Saved ${name}` }),
      (e) => toast.show({ tone: "danger", message: String(e) }),
    );
  // Every interpolated value is escaped: the exported file is opened from disk, where a
  // canvas name like `</title><script>` would otherwise run.
  const sheet = () =>
    `<!DOCTYPE html><html><head><meta charset="utf-8"><title>${escapeHtml(canvas?.name ?? "Canvas")}</title><style>${CANVAS_SHEET_CSS}</style></head><body>${frames
      .map(
        (f) =>
          `<div class="f"><p>${escapeHtml(f.name)}</p><iframe sandbox="" width="${escapeHtml(f.w)}" height="${escapeHtml(f.h)}" srcdoc="${escapeHtml(page(f.html ?? ""))}"></iframe></div>`,
      )
      .join("")}</body></html>`;

  useArtifactExport(artifact.id, { text: () => text ?? "", fileName: baseName(spec.path), openPath: spec.path });

  if (error && !canvas) return <BodyState error={error} onRetry={() => refreshArtifact(artifact.id)} />;
  if (!canvas) return <BodyState loading />;

  const sel = frames.find((f) => f.name === selected);
  const byName = new Map(frames.map((f) => [f.name, f]));
  const changedCount = frames.filter((f) => f.changed).length;
  const mini = { w: 168, h: 96 };
  const mk = Math.min(mini.w / bounds.w, mini.h / bounds.h);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            <span className="font-mono">{Math.round(view.k * 100)}%</span>
            <Button
              size="sm"
              variant="ghost"
              iconOnly
              icon="minus"
              aria-label="Zoom out"
              onClick={() => zoomAt(view.k / 1.25)}
            />
            <Button
              size="sm"
              variant="ghost"
              iconOnly
              icon="plus"
              aria-label="Zoom in"
              onClick={() => zoomAt(view.k * 1.25)}
            />
            <Button size="sm" variant="ghost" icon="maximize" onClick={fit}>
              Fit
            </Button>
            <VersionPicker versions={versions} viewing={viewing} onView={setViewing} />
            <Menu
              label="Export"
              width={230}
              trigger={(t) => (
                <MenuButton trigger={t} icon="download">
                  Export
                </MenuButton>
              )}
            >
              <MenuItem
                onSelect={() => download(`${baseName(spec.path).replace(/\.canvas\.json$/i, "")}.html`, sheet())}
              >
                All screens as a web page (.html)
              </MenuItem>
              {sel?.html && (
                <>
                  <MenuSeparator />
                  <MenuItem
                    onSelect={() =>
                      download(`${sel.name.replace(/[^\w-]+/g, "-").toLowerCase()}.html`, page(sel.html!))
                    }
                  >
                    “{sel.name}” (.html)
                  </MenuItem>
                </>
              )}
            </Menu>
            <Button size="sm" icon="send" disabled={!pins.length} onClick={sendPins}>
              Send {pins.length || ""} comment{pins.length === 1 ? "" : "s"}
            </Button>
          </>
        }
      >
        <div role="group" aria-label="Tool" className="flex items-center gap-0.5">
          {(
            [
              ["select", "pointer", "Select (V)"],
              ["hand", "maximize", "Pan (H)"],
              ["comment", "comment", "Comment (C)"],
            ] as const
          ).map(([t, icon, label]) => (
            <Button
              key={t}
              size="sm"
              variant="ghost"
              iconOnly
              icon={icon}
              aria-label={label}
              aria-pressed={tool === t}
              className={tool === t ? "bg-surface-raised text-text" : ""}
              onClick={() => setTool(t)}
            />
          ))}
        </div>
        <span className="max-w-48 shrink-0 truncate text-text">
          {canvas.name ?? baseName(spec.path).replace(/\.canvas\.json$/i, "")}
        </span>
        <span className="truncate font-mono">
          {frames.length} screen{frames.length === 1 ? "" : "s"}
          {changedCount ? `, ${changedCount} changed` : ""}
        </span>
      </SubHeader>
      <div className="flex min-h-0 flex-1">
        <div
          ref={stage}
          tabIndex={0}
          aria-label="Design canvas"
          onWheel={onWheel}
          onPointerDown={panStart}
          onKeyDown={(e) => {
            if (e.target !== e.currentTarget) return;
            if (e.key === "v") setTool("select");
            if (e.key === "h") setTool("hand");
            if (e.key === "c") setTool("comment");
            if (e.key === "Escape") setDraft(null);
          }}
          className={`bg-dots relative min-w-0 flex-1 overflow-hidden outline-none ${tool === "hand" ? "cursor-grab" : tool === "comment" ? "cursor-crosshair" : ""}`}
        >
          <div
            className="absolute top-0 left-0 origin-top-left"
            style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.k})` }}
          >
            <svg
              className="pointer-events-none absolute overflow-visible text-text-muted"
              style={{ left: 0, top: 0 }}
              width={1}
              height={1}
              aria-hidden="true"
            >
              {(canvas.flows ?? []).map(([a, b], i) => {
                const fa = byName.get(a);
                const fb = byName.get(b);
                if (!fa || !fb) return null;
                const y1 = fa.y + fa.h / 2;
                const y2 = fb.y + fb.h / 2;
                const x1 = fa.x + fa.w;
                const x2 = fb.x;
                return (
                  <path
                    key={i}
                    d={`M${x1} ${y1} C${x1 + GAP / 2} ${y1} ${x2 - GAP / 2} ${y2} ${x2} ${y2}`}
                    fill="none"
                    stroke="currentColor"
                    strokeWidth={1.5 / view.k}
                    strokeDasharray={`${6 / view.k} ${5 / view.k}`}
                  />
                );
              })}
            </svg>
            {frames.map((f, i) => (
              <div key={f.name} className="absolute" style={{ left: f.x, top: f.y - LABEL, width: f.w }}>
                <div
                  className="flex items-center gap-2 truncate pb-2"
                  style={{ fontSize: 13 / Math.max(view.k, 0.35), height: LABEL }}
                >
                  <span className={selected === f.name ? "text-text" : "text-text-muted"}>
                    {i + 1}. {f.name}
                  </span>
                  {f.changed && <Badge tone="success">changed</Badge>}
                </div>
                <div
                  data-frame={f.name}
                  onClick={(e) => frameClick(f, e)}
                  onDoubleClick={() => f.file && openArtifact({ kind: "code", root: spec.root, path: f.file })}
                  className={`relative overflow-hidden rounded-xl ${selected === f.name ? "outline-2 outline-offset-4 outline-text-secondary" : ""} ${f.changed ? "ring-2 ring-success" : ""}`}
                  style={{ width: f.w, height: f.h }}
                >
                  {f.html !== null ? (
                    <iframe
                      title={f.name}
                      sandbox=""
                      srcDoc={page(f.html)}
                      width={f.w}
                      height={f.h}
                      className="artifact-paper pointer-events-none block border-0"
                      tabIndex={-1}
                    />
                  ) : (
                    <div className="flex h-full flex-col items-center justify-center gap-2 border border-dashed border-line-strong bg-surface-card p-4 text-center text-[13px] text-text-muted">
                      <Icon name="alert" size={16} />
                      {f.error ?? "Can't show this screen"}
                      {f.file && <span className="font-mono text-[11px]">{f.file}</span>}
                    </div>
                  )}
                  {pins
                    .filter((p) => p.frame === f.name)
                    .map((p, n) => (
                      <span
                        key={p.id}
                        title={p.text}
                        className="absolute flex size-6 items-center justify-center rounded-full rounded-bl-none border border-line-strong bg-surface-overlay font-mono text-[11px] text-text"
                        style={{ left: p.x, top: p.y, transform: `translate(-50%, -50%) scale(${1 / view.k})` }}
                      >
                        {pins.indexOf(p) + 1 || n + 1}
                      </span>
                    ))}
                  {draft?.frame === f.name && (
                    <span
                      className="absolute size-3 rounded-full border-2 border-line-strong bg-surface-overlay"
                      style={{ left: draft.x, top: draft.y, transform: `translate(-50%, -50%) scale(${1 / view.k})` }}
                    />
                  )}
                </div>
              </div>
            ))}
          </div>
          {frames.length > 1 && (
            <Button
              variant="ghost"
              aria-label="Minimap: click to move there"
              className="absolute right-3 bottom-3 h-auto! rounded-lg! border-line! bg-surface-overlay! p-2!"
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                const cx = bounds.x + (e.clientX - r.left - 8) / mk;
                const cy = bounds.y + (e.clientY - r.top - 8) / mk;
                setView((v) => ({ ...v, x: box.w / 2 - cx * v.k, y: box.h / 2 - cy * v.k }));
              }}
            >
              <span className="relative block" style={{ width: mini.w, height: mini.h }}>
                {frames.map((f) => (
                  <span
                    key={f.name}
                    className={`absolute rounded-sm ${f.changed ? "bg-success" : "bg-text-muted"} opacity-60`}
                    style={{
                      left: (f.x - bounds.x) * mk,
                      top: (f.y - bounds.y) * mk,
                      width: f.w * mk,
                      height: f.h * mk,
                    }}
                  />
                ))}
                <span
                  className="absolute rounded-sm border border-text"
                  style={{
                    left: Math.max(0, (-view.x / view.k - bounds.x) * mk),
                    top: Math.max(0, (-view.y / view.k - bounds.y) * mk),
                    width: Math.min(mini.w, (box.w / view.k) * mk),
                    height: Math.min(mini.h, (box.h / view.k) * mk),
                  }}
                />
              </span>
            </Button>
          )}
        </div>
        {(pins.length > 0 || draft) && (
          <aside className="flex w-60 shrink-0 flex-col gap-3 overflow-y-auto border-l border-line bg-surface-sunk p-3 text-[12px]">
            <h3 className="text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">Comments</h3>
            {pins.map((p, i) => (
              <div key={p.id} className="flex gap-2 rounded-lg border border-line bg-surface-card p-2.5">
                <span className="flex size-5 shrink-0 items-center justify-center rounded-full border border-line-strong bg-surface-overlay font-mono text-[10.5px] text-text">
                  {i + 1}
                </span>
                <div className="min-w-0 flex-1">
                  <p className="truncate text-text-muted">{p.frame}</p>
                  <p className="text-text">{p.text}</p>
                </div>
                <Button
                  size="sm"
                  variant="ghost"
                  iconOnly
                  icon="x"
                  aria-label="Remove comment"
                  onClick={() => setPins((ps) => ps.filter((x) => x.id !== p.id))}
                />
              </div>
            ))}
            {draft && (
              <form
                className="flex flex-col gap-2"
                onSubmit={(e) => {
                  e.preventDefault();
                  addPin();
                }}
              >
                <label htmlFor={`canvas-note-${artifact.id}`} className="text-text-muted">
                  On “{draft.frame}”
                </label>
                <textarea
                  id={`canvas-note-${artifact.id}`}
                  autoFocus
                  rows={3}
                  className={textareaClass}
                  placeholder="What should change here?"
                  value={note}
                  onChange={(e) => setNote(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) addPin();
                    if (e.key === "Escape") setDraft(null);
                  }}
                />
                <div className="flex justify-end gap-2">
                  <Button size="sm" variant="ghost" onClick={() => setDraft(null)}>
                    Cancel
                  </Button>
                  <Button size="sm" type="submit" disabled={!note.trim()}>
                    Add comment
                  </Button>
                </div>
              </form>
            )}
            <p className="text-text-muted">Comments go to the chat together with “Send”.</p>
          </aside>
        )}
      </div>
    </div>
  );
}
