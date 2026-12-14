// Image artifact (T-070): PNG, JPEG, GIF, WebP, BMP, ICO, AVIF and SVG files on a checker,
// dark or light background, with zoom, the image at icon sizes, its main colours, and the
// previous version next to it (a before/after slider or side by side) when the agent changes
// it. Export as SVG, PNG or ICO. SVG shows through <img>, so scripts inside it never run;
// its source opens in the code editor.
import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { Button, Menu, MenuButton, MenuItem, MenuNote, MenuSeparator, Segmented, useToast } from "../ui";
import { api } from "./client";
import { BodyState, SubHeader, VersionPicker, useArtifactExport, versionLabel } from "./parts";
import type { BodyProps } from "./ArtifactPanel";
import { addVersion, baseName, openArtifact, refreshArtifact, takePendingSource, type FileSpec } from "./store";
import { formatBytes } from "./SqliteArtifact";

type View = "view" | "slider" | "side";
type Backdrop = "checker" | "dark" | "light";
type Zoom = "fit" | number;

const MIME: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  bmp: "image/bmp",
  ico: "image/x-icon",
  avif: "image/avif",
  svg: "image/svg+xml",
};
/** Raster versions are kept (as data URLs) for comparing only up to this size. */
const KEEP_RASTER = 3 * 1024 * 1024;
const ICON_SIZES = [16, 24, 32, 48];
const ZOOMS = [0.25, 0.5, 1, 2, 4, 8];

const BACKDROP: Record<Backdrop, string> = {
  checker: "bg-checker",
  dark: "bg-bg",
  light: "artifact-paper",
};

const extOf = (p: string) => p.toLowerCase().split(".").pop() ?? "";

function toDataUrl(bytes: ArrayBuffer, mime: string): string {
  const b = new Uint8Array(bytes);
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return `data:${mime};base64,${btoa(s)}`;
}

const svgUrl = (text: string) => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(text)}`;

/** Colours named in an SVG's source, most used first. */
function svgColours(text: string): string[] {
  const count = new Map<string, number>();
  for (const m of text.matchAll(/#(?:[0-9a-f]{6}|[0-9a-f]{3})\b/gi)) {
    let c = m[0].toLowerCase();
    if (c.length === 4) c = "#" + [...c.slice(1)].map((x) => x + x).join("");
    count.set(c, (count.get(c) ?? 0) + 1);
  }
  return [...count.entries()].sort((a, b) => b[1] - a[1]).map(([c]) => c);
}

/** Main colours of a raster image: a 48 px copy, colours rounded and counted. */
function rasterColours(img: HTMLImageElement): string[] {
  const c = document.createElement("canvas");
  const k = Math.min(1, 48 / Math.max(img.naturalWidth, img.naturalHeight, 1));
  c.width = Math.max(1, Math.round(img.naturalWidth * k));
  c.height = Math.max(1, Math.round(img.naturalHeight * k));
  const ctx = c.getContext("2d", { willReadFrequently: true });
  if (!ctx) return [];
  ctx.drawImage(img, 0, 0, c.width, c.height);
  const d = ctx.getImageData(0, 0, c.width, c.height).data;
  const count = new Map<string, number>();
  for (let i = 0; i < d.length; i += 4) {
    if (d[i + 3] < 128) continue;
    const q = (v: number) => Math.min(255, Math.round(v / 32) * 32);
    const hex = "#" + [d[i], d[i + 1], d[i + 2]].map((v) => q(v).toString(16).padStart(2, "0")).join("");
    count.set(hex, (count.get(hex) ?? 0) + 1);
  }
  return [...count.entries()].sort((a, b) => b[1] - a[1]).map(([h]) => h);
}

/** An SVG's own size: width/height in px, else its viewBox (browsers default to 150×150). */
function svgSize(text: string): { w: number; h: number } | null {
  const tag = /<svg\b[^>]*>/i.exec(text)?.[0];
  if (!tag) return null;
  const attr = (n: string) => new RegExp(`\\s${n}\\s*=\\s*["']\\s*([\\d.]+)(px)?\\s*["']`, "i").exec(tag)?.[1];
  const w = Number(attr("width"));
  const h = Number(attr("height"));
  if (w > 0 && h > 0) return { w, h };
  const vb = /viewBox\s*=\s*["']\s*[-\d.]+[\s,]+[-\d.]+[\s,]+([\d.]+)[\s,]+([\d.]+)/i.exec(tag);
  return vb ? { w: Number(vb[1]), h: Number(vb[2]) } : null;
}

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error("This image can't be shown."));
    img.src = src;
  });
}

/** The image drawn at `w`×`h` as PNG bytes. */
async function pngBytes(src: string, w: number, h: number): Promise<Uint8Array> {
  const img = await loadImage(src);
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const ctx = c.getContext("2d");
  if (!ctx) throw new Error("Drawing isn't available.");
  ctx.imageSmoothingQuality = "high";
  // Keep the aspect ratio inside a square icon.
  const k = Math.min(w / (img.naturalWidth || w), h / (img.naturalHeight || h));
  const dw = (img.naturalWidth || w) * k;
  const dh = (img.naturalHeight || h) * k;
  ctx.drawImage(img, (w - dw) / 2, (h - dh) / 2, dw, dh);
  const blob = await new Promise<Blob | null>((r) => c.toBlob(r, "image/png"));
  if (!blob) throw new Error("The PNG couldn't be made.");
  return new Uint8Array(await blob.arrayBuffer());
}

/** An .ico holding one PNG per size (Windows Vista and later read PNG entries). */
function icoBytes(pngs: { size: number; data: Uint8Array }[]): Uint8Array {
  const head = 6 + 16 * pngs.length;
  const total = head + pngs.reduce((n, p) => n + p.data.length, 0);
  const out = new Uint8Array(total);
  const v = new DataView(out.buffer);
  v.setUint16(2, 1, true);
  v.setUint16(4, pngs.length, true);
  let at = head;
  pngs.forEach((p, i) => {
    const e = 6 + 16 * i;
    out[e] = p.size >= 256 ? 0 : p.size;
    out[e + 1] = p.size >= 256 ? 0 : p.size;
    v.setUint16(e + 4, 1, true);
    v.setUint16(e + 6, 32, true);
    v.setUint32(e + 8, p.data.length, true);
    v.setUint32(e + 12, at, true);
    out.set(p.data, at);
    at += p.data.length;
  });
  return out;
}

export default function ImageArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as FileSpec;
  const toast = useToast();
  const ext = extOf(spec.path);
  const isSvg = ext === "svg";
  const [src, setSrc] = useState<string | null>(null);
  const [svgText, setSvgText] = useState<string | null>(null);
  const [bytes, setBytes] = useState(0);
  const [dims, setDims] = useState<{ w: number; h: number } | null>(null);
  const [colours, setColours] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [view, setView] = useState<View>("view");
  const [backdrop, setBackdrop] = useState<Backdrop>("checker");
  const [zoom, setZoom] = useState<Zoom>("fit");
  const [viewing, setViewing] = useState<number | null>(null);
  const [split, setSplit] = useState(50);
  const [box, setBox] = useState({ w: 0, h: 0 });
  const stage = useRef<HTMLDivElement>(null);

  const firstRev = useRef(artifact.rev);
  useEffect(() => {
    let alive = true;
    let url: string | null = null;
    const source = artifact.rev === firstRev.current ? "opened" : takePendingSource(artifact.id);
    setError(null);
    (async () => {
      try {
        if (isSvg) {
          const f = await api.readFile(spec.root, spec.path);
          if (!alive) return;
          if (f.text === null)
            throw new Error(f.tooLarge ? "This SVG is too large to show here." : "This SVG isn't text.");
          setSvgText(f.text);
          setBytes(f.size);
          setSrc(svgUrl(f.text));
          setColours(svgColours(f.text));
          addVersion(artifact.id, f.text, source);
        } else {
          const data = await api.readBytes(spec.root, spec.path);
          if (!alive) return;
          const mime = MIME[ext] ?? "application/octet-stream";
          url = URL.createObjectURL(new Blob([data], { type: mime }));
          setBytes(data.byteLength);
          setSrc(url);
          // Versions keep the picture itself (small files only) so the slider can compare.
          addVersion(
            artifact.id,
            data.byteLength <= KEEP_RASTER ? toDataUrl(data, mime) : `${data.byteLength}:${Date.now()}`,
            source,
          );
        }
      } catch (e) {
        if (alive) setError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      alive = false;
      if (url) URL.revokeObjectURL(url);
    };
  }, [artifact.rev, artifact.id, spec.root, spec.path, isSvg, ext]);

  useEffect(() => {
    if (!src) return;
    let alive = true;
    loadImage(src).then(
      (img) => {
        if (!alive) return;
        setDims((isSvg && svgText && svgSize(svgText)) || { w: img.naturalWidth, h: img.naturalHeight });
        if (!isSvg) setColours(rasterColours(img));
      },
      (e: Error) => alive && setError(e.message),
    );
    return () => {
      alive = false;
    };
  }, [src, isSvg, svgText]);

  useEffect(() => {
    const el = stage.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setBox({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, [src]);

  const versions = artifact.versions;
  const latestN = versions[versions.length - 1]?.n ?? 0;
  const shownN = viewing ?? latestN;
  const shownVersion = versions.find((v) => v.n === shownN);
  const prevVersion = versions.find((v) => v.n === shownN - 1);
  const asSrc = (text: string | undefined) =>
    text === undefined ? null : isSvg ? svgUrl(text) : text.startsWith("data:") ? text : null;
  const current = viewing === null ? src : asSrc(shownVersion?.text);
  const before = asSrc(prevVersion?.text);
  const canCompare = !!before && !!current;
  const mode: View = canCompare ? view : "view";

  // Fit: the whole image in the stage (side by side halves the width), never above 100%
  // for big images, and small icons scaled up to be seen.
  const fit = useMemo(() => {
    if (!dims || !box.w) return 1;
    const w = mode === "side" ? (box.w - 72) / 2 : box.w - 64;
    const k = Math.min(w / dims.w, (box.h - 96) / dims.h);
    // Vectors stay sharp at any size; small rasters (icons) scale up to be seen.
    return isSvg ? Math.min(k, 4) : dims.w <= 64 && dims.h <= 64 ? Math.min(k, 8) : Math.min(k, 1);
  }, [dims, box, mode, isSvg]);
  const scale = zoom === "fit" ? fit : zoom;
  const shownW = dims ? Math.max(1, Math.round(dims.w * scale)) : 0;
  const shownH = dims ? Math.max(1, Math.round(dims.h * scale)) : 0;

  const onWheel = (e: React.WheelEvent) => {
    if (!e.ctrlKey) return;
    e.preventDefault();
    const next = Math.min(16, Math.max(0.05, scale * (e.deltaY < 0 ? 1.25 : 0.8)));
    setZoom(next);
  };

  const dragSplit = (e: ReactPointerEvent<HTMLDivElement>) => {
    const host = e.currentTarget.parentElement;
    if (!host) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      const r = host.getBoundingClientRect();
      setSplit(Math.min(100, Math.max(0, ((ev.clientX - r.left) / r.width) * 100)));
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const stem = baseName(spec.path).replace(/\.[^.]+$/, "");
  const save = async (name: string, data: Uint8Array) => {
    try {
      const ok = await api.downloadBytes(name, data);
      if (ok) toast.show({ tone: "success", message: `Saved ${name}` });
    } catch (e) {
      toast.show({ tone: "danger", message: String(e) });
    }
  };
  const exportPng = async (size?: number) => {
    if (!src || !dims) return;
    // SVGs export at 512 px on the long side unless a size is picked.
    const long = size ?? (isSvg ? 512 : Math.max(dims.w, dims.h));
    const k = long / Math.max(dims.w, dims.h);
    const w = size ?? Math.round(dims.w * k);
    const h = size ?? Math.round(dims.h * k);
    await save(`${stem}${size ? `-${size}` : ""}.png`, await pngBytes(src, w, h));
  };
  const exportIco = async () => {
    if (!src) return;
    const pngs = await Promise.all(
      [16, 24, 32, 48, 256].map(async (size) => ({ size, data: await pngBytes(src, size, size) })),
    );
    await save(`${stem}.ico`, icoBytes(pngs));
  };

  useArtifactExport(artifact.id, {
    text: isSvg ? () => svgText ?? "" : undefined,
    fileName: isSvg ? baseName(spec.path) : undefined,
    openPath: spec.path,
  });

  if (error) return <BodyState error={error} onRetry={() => refreshArtifact(artifact.id)} />;
  if (!src) return <BodyState loading />;

  const label = (text: string) => (
    <span className="rounded-sm bg-surface-overlay px-1.5 py-0.5 font-mono text-[11px] text-text-secondary">
      {text}
    </span>
  );
  const img = (s: string, alt: string) => (
    <img
      src={s}
      alt={alt}
      draggable={false}
      className="block max-w-none select-none"
      style={{ width: shownW, height: shownH, imageRendering: scale >= 4 ? "pixelated" : undefined }}
    />
  );

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            {canCompare && (
              <Segmented
                size="sm"
                aria-label="Compare"
                value={mode}
                onChange={setView}
                options={[
                  { value: "view", label: "View" },
                  { value: "slider", label: "Before ↔ after" },
                  { value: "side", label: "Side by side" },
                ]}
              />
            )}
            <Menu
              label="Zoom"
              width={150}
              trigger={(t) => (
                <MenuButton trigger={t} icon="maximize" aria-label="Zoom">
                  <span className="font-mono">{Math.round(scale * 100)}%</span>
                </MenuButton>
              )}
            >
              <MenuItem onSelect={() => setZoom("fit")}>Fit</MenuItem>
              <MenuSeparator />
              {ZOOMS.map((z) => (
                <MenuItem key={z} onSelect={() => setZoom(z)}>
                  {z * 100}%
                </MenuItem>
              ))}
              <MenuNote>Ctrl + wheel zooms too.</MenuNote>
            </Menu>
            <VersionPicker versions={versions} viewing={viewing} onView={setViewing} />
            <Menu
              label="Export"
              width={210}
              trigger={(t) => (
                <MenuButton trigger={t} icon="download">
                  Export
                </MenuButton>
              )}
            >
              {isSvg && (
                <MenuItem
                  onSelect={() =>
                    void api
                      .download(baseName(spec.path), svgText ?? "")
                      .then((ok) => ok && toast.show({ tone: "success", message: `Saved ${baseName(spec.path)}` }))
                  }
                >
                  SVG (.svg)
                </MenuItem>
              )}
              <MenuItem onSelect={() => void exportPng()}>PNG (.png){isSvg ? " · 512 px" : ""}</MenuItem>
              <MenuItem onSelect={() => void exportIco()}>Icon (.ico) · 16 to 256 px</MenuItem>
            </Menu>
          </>
        }
      >
        <span className="max-w-48 shrink-0 truncate text-text">{baseName(spec.path)}</span>
        <span className="truncate font-mono">
          {dims ? `${dims.w} × ${dims.h} · ` : ""}
          {formatBytes(bytes)} · {ext.toUpperCase()}
        </span>
      </SubHeader>
      <div className="flex min-h-0 flex-1">
        <div ref={stage} onWheel={onWheel} className={`relative min-w-0 flex-1 overflow-auto ${BACKDROP[backdrop]}`}>
          <div className="flex min-h-full min-w-full items-center justify-center p-8">
            {mode === "side" && before && current ? (
              <div className="flex items-start gap-2">
                <figure className="flex flex-col items-center gap-2">
                  {img(before, "Before")}
                  {label(`v${shownN - 1}`)}
                </figure>
                <figure className="flex flex-col items-center gap-2">
                  {img(current, "After")}
                  {label(`v${shownN}`)}
                </figure>
              </div>
            ) : mode === "slider" && before && current ? (
              <div className="flex flex-col items-center gap-2">
                <div className="relative" style={{ width: shownW, height: shownH }}>
                  {img(current, "After")}
                  <div className="absolute inset-0" style={{ clipPath: `inset(0 ${100 - split}% 0 0)` }}>
                    {img(before, "Before")}
                  </div>
                  <div
                    role="slider"
                    tabIndex={0}
                    aria-label="Before and after"
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={Math.round(split)}
                    onPointerDown={dragSplit}
                    onKeyDown={(e) => {
                      if (e.key === "ArrowLeft") setSplit((s) => Math.max(0, s - 5));
                      if (e.key === "ArrowRight") setSplit((s) => Math.min(100, s + 5));
                    }}
                    className="absolute -top-4 -bottom-4 w-6 -translate-x-1/2 cursor-ew-resize outline-none"
                    style={{ left: `${split}%` }}
                  >
                    <span className="absolute inset-y-0 left-1/2 w-px -translate-x-1/2 bg-text" />
                    <span className="absolute top-1/2 left-1/2 flex size-6 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full border border-line-strong bg-surface-overlay text-[12px] text-text">
                      ↔
                    </span>
                  </div>
                </div>
                <div className="flex w-full justify-between">
                  {label(`v${shownN - 1}`)}
                  {label(`v${shownN}`)}
                </div>
              </div>
            ) : (
              current && img(current, baseName(spec.path))
            )}
          </div>
        </div>
        <aside className="flex w-56 shrink-0 flex-col gap-5 overflow-y-auto border-l border-line bg-surface-sunk p-3.5 text-[12px]">
          <section className="flex flex-col gap-2">
            <h3 className="text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">Details</h3>
            <dl className="grid grid-cols-[72px_1fr] gap-x-2 gap-y-2 text-text-secondary">
              <dt className="text-text-muted">Size</dt>
              <dd className="font-mono text-text">{dims ? `${dims.w} × ${dims.h}` : "…"}</dd>
              <dt className="text-text-muted">File</dt>
              <dd className="font-mono">{formatBytes(bytes)}</dd>
              <dt className="text-text-muted">Colours</dt>
              <dd className="flex flex-wrap gap-1">
                {colours.slice(0, 8).map((c) => (
                  <Button
                    key={c}
                    size="sm"
                    variant="ghost"
                    iconOnly
                    aria-label={`Copy ${c}`}
                    title={c}
                    className="size-5! rounded-sm! border-line! p-0!"
                    style={{ background: c }}
                    onClick={() =>
                      void navigator.clipboard
                        .writeText(c)
                        .then(() => toast.show({ tone: "success", message: `Copied ${c}` }))
                    }
                  />
                ))}
                {!colours.length && <span className="text-text-muted">…</span>}
              </dd>
              <dt className="text-text-muted">Changed</dt>
              <dd>{shownVersion ? versionLabel(shownVersion) : "…"}</dd>
            </dl>
          </section>
          {dims && (
            <section className="flex flex-col gap-2">
              <h3 className="text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">Sizes</h3>
              <div className="flex items-end gap-3">
                {ICON_SIZES.map((s) => (
                  <figure key={s} className="flex flex-col items-center gap-1">
                    <img src={current ?? src} alt="" width={s} height={s} className="object-contain" />
                    <figcaption className="font-mono text-[10.5px] text-text-muted">{s}</figcaption>
                  </figure>
                ))}
              </div>
            </section>
          )}
          <section className="flex flex-col gap-2">
            <h3 className="text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">Background</h3>
            <Segmented
              size="sm"
              aria-label="Background"
              value={backdrop}
              onChange={setBackdrop}
              options={[
                { value: "checker", label: "Checker" },
                { value: "dark", label: "Dark" },
                { value: "light", label: "Light" },
              ]}
            />
          </section>
          {isSvg && (
            <Button
              size="sm"
              icon="code"
              onClick={() => openArtifact({ kind: "code", root: spec.root, path: spec.path })}
            >
              Edit source
            </Button>
          )}
        </aside>
      </div>
    </div>
  );
}
