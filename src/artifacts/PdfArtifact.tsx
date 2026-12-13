// PDF artifact (T-069): thumbnails, the pages one under another, zoom (fit width, fit page or
// a percentage), and search with the hits highlighted on the page. pdf.js (about 1 MB plus
// its worker) loads only when a PDF opens; pages draw when they scroll into view and give
// their canvas back when they scroll far away, so a long PDF doesn't hold every page in RAM.
// Scripts and XFA forms inside PDFs never run (pdf.js has no JavaScript engine).
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { PDFDocumentProxy, PDFPageProxy } from "pdfjs-dist";
import { Button, Icon, Menu, MenuButton, MenuItem, MenuSeparator, inputClass } from "../ui";
import { api } from "./client";
import { BodyState, SubHeader, useArtifactExport } from "./parts";
import type { BodyProps } from "./ArtifactPanel";
import { baseName, refreshArtifact, type FileSpec } from "./store";
import { formatBytes } from "./SqliteArtifact";

type PdfJs = typeof import("pdfjs-dist");
let pdfjsLoad: Promise<PdfJs> | null = null;

function loadPdfJs(): Promise<PdfJs> {
  pdfjsLoad ??= Promise.all([import("pdfjs-dist"), import("pdfjs-dist/build/pdf.worker.min.mjs?url")]).then(
    ([lib, worker]) => {
      lib.GlobalWorkerOptions.workerSrc = worker.default;
      return lib;
    },
  );
  return pdfjsLoad;
}

type Zoom = "width" | "page" | number;
const STEPS = [0.5, 0.67, 0.8, 1, 1.25, 1.5, 2, 3];
const GAP = 16;
const THUMB_W = 96;
/** Pages measured after opening; later ones keep the first page's size. */
const MEASURED_PAGES = 1000;

interface Hit {
  page: number;
  count: number;
}

export default function PdfArtifact({ artifact, active }: BodyProps) {
  const spec = artifact.spec as FileSpec;
  const [pdf, setPdf] = useState<{ lib: PdfJs; doc: PDFDocumentProxy } | null>(null);
  const [sizes, setSizes] = useState<{ w: number; h: number }[]>([]);
  const [bytes, setBytes] = useState(0);
  const [title, setTitle] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [zoom, setZoom] = useState<Zoom>("width");
  const [box, setBox] = useState({ w: 0, h: 0 });
  const [page, setPage] = useState(1);
  const [query, setQuery] = useState("");
  const [search, setSearch] = useState<{ q: string; hits: Hit[]; at: number } | null>(null);
  const [thumbs, setThumbs] = useState(true);
  const scroller = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let alive = true;
    let doc: PDFDocumentProxy | null = null;
    let task: ReturnType<PdfJs["getDocument"]> | null = null;
    setError(null);
    (async () => {
      try {
        const [lib, data] = await Promise.all([loadPdfJs(), api.readBytes(spec.root, spec.path)]);
        if (!alive) return;
        setBytes(data.byteLength);
        task = lib.getDocument({ data: new Uint8Array(data), enableXfa: false });
        doc = await task.promise;
        const sizeOf = async (n: number) => {
          const v = (await doc!.getPage(n)).getViewport({ scale: 1 });
          return { w: v.width, h: v.height };
        };
        // Only the first page is measured before showing: every page starts at its size,
        // and the rest are measured afterwards in small batches (a 5,000-page PDF would
        // otherwise load every page up front).
        const first = await sizeOf(1);
        const meta = await doc.getMetadata().catch(() => null);
        if (!alive) return;
        const t = (meta?.info as { Title?: string } | undefined)?.Title?.trim();
        setTitle(t && !/^untitled$/i.test(t) ? t : null);
        setSizes(Array.from({ length: doc.numPages }, () => first));
        setPdf({ lib, doc });
        const last = Math.min(doc.numPages, MEASURED_PAGES);
        for (let from = 2; from <= last && alive; from += 25) {
          const batch = await Promise.all(
            Array.from({ length: Math.min(25, last - from + 1) }, (_, i) => sizeOf(from + i).catch(() => first)),
          );
          if (!alive) return;
          setSizes((old) => {
            const next = [...old];
            batch.forEach((sz, i) => (next[from - 1 + i] = sz));
            return next;
          });
        }
      } catch (e) {
        if (alive) setError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      alive = false;
      setPdf(null);
      void task?.destroy();
    };
  }, [artifact.rev, spec.root, spec.path]);

  // The scroll area's size drives the fit modes.
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setBox({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, [pdf]);

  const widest = sizes.reduce((m, s) => Math.max(m, s.w), 0) || 612;
  const tallest = sizes.reduce((m, s) => Math.max(m, s.h), 0) || 792;
  const scale =
    typeof zoom === "number"
      ? zoom
      : zoom === "width"
        ? Math.max(0.25, (box.w - 2 * GAP - 16) / widest)
        : Math.max(0.25, Math.min((box.w - 2 * GAP) / widest, (box.h - 2 * GAP) / tallest));

  // Current page = the page at the middle of the view.
  const tops = useMemo(() => {
    let y = GAP;
    return sizes.map((s) => {
      const t = y;
      y += s.h * scale + GAP;
      return t;
    });
  }, [sizes, scale]);
  const onScroll = () => {
    const el = scroller.current;
    if (!el || !tops.length) return;
    const mid = el.scrollTop + el.clientHeight / 2;
    let p = 1;
    for (let i = 0; i < tops.length; i++) if (tops[i] <= mid) p = i + 1;
    setPage(p);
  };
  const goTo = useCallback(
    (p: number) => {
      const n = Math.min(Math.max(1, p), sizes.length);
      scroller.current?.scrollTo({ top: (tops[n - 1] ?? 0) - GAP / 2 });
      setPage(n);
    },
    [tops, sizes.length],
  );

  // Keep the same page in view when the zoom changes.
  const pageRef = useRef(page);
  pageRef.current = page;
  useEffect(() => {
    goTo(pageRef.current);
  }, [scale]); // eslint-disable-line react-hooks/exhaustive-deps

  const runSearch = async () => {
    const q = query.trim().toLowerCase();
    if (!pdf || !q) return setSearch(null);
    const hits: Hit[] = [];
    for (let i = 1; i <= pdf.doc.numPages; i++) {
      const p = await pdf.doc.getPage(i);
      const tc = await p.getTextContent();
      const text = tc.items
        .map((it) => ("str" in it ? it.str : ""))
        .join(" ")
        .toLowerCase();
      let count = 0;
      for (let at = text.indexOf(q); at !== -1; at = text.indexOf(q, at + q.length)) count++;
      if (count) hits.push({ page: i, count });
    }
    setSearch({ q, hits, at: 0 });
    if (hits.length) goTo(hits[0].page);
  };
  const step = (d: number) => {
    if (!search?.hits.length) return;
    const at = (search.at + d + search.hits.length) % search.hits.length;
    setSearch({ ...search, at });
    goTo(search.hits[at].page);
  };
  const total = search?.hits.reduce((n, h) => n + h.count, 0) ?? 0;

  useArtifactExport(artifact.id, { openPath: spec.path });

  if (error) return <BodyState error={error} onRetry={() => refreshArtifact(artifact.id)} />;
  if (!pdf) return <BodyState loading />;

  const pct = Math.round(scale * 100);
  const zoomBy = (d: number) => {
    const next = d > 0 ? STEPS.find((s) => s > scale + 0.01) : [...STEPS].reverse().find((s) => s < scale - 0.01);
    setZoom(next ?? scale);
  };

  return (
    <div
      className="flex min-h-0 flex-1 flex-col"
      onKeyDown={(e) => {
        if ((e.ctrlKey || e.metaKey) && e.key === "f") {
          e.preventDefault();
          document.getElementById(`pdf-find-${artifact.id}`)?.focus();
        }
      }}
    >
      <SubHeader
        right={
          <>
            <form
              className="flex items-center gap-1"
              onSubmit={(e) => {
                e.preventDefault();
                if (search && search.q === query.trim().toLowerCase()) step(1);
                else void runSearch();
              }}
            >
              <label htmlFor={`pdf-find-${artifact.id}`} className="sr-only">
                Find in PDF
              </label>
              <span className="relative">
                <Icon
                  name="search"
                  size={12}
                  className="pointer-events-none absolute top-1/2 left-2 -translate-y-1/2 text-text-muted"
                />
                <input
                  id={`pdf-find-${artifact.id}`}
                  className={`${inputClass} h-7 w-44 pl-6 text-[12px]`}
                  placeholder="Find"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  onKeyDown={(e) => e.key === "Escape" && (setQuery(""), setSearch(null))}
                />
              </span>
              {search && (
                <>
                  <span className="min-w-14 text-center font-mono text-[11px] text-text-muted" aria-live="polite">
                    {search.hits.length ? `${total} on ${search.hits.length} p.` : "No match"}
                  </span>
                  <Button
                    size="sm"
                    variant="ghost"
                    iconOnly
                    icon="arrow-left"
                    aria-label="Previous match"
                    disabled={!search.hits.length}
                    onClick={() => step(-1)}
                  />
                  <Button
                    size="sm"
                    variant="ghost"
                    iconOnly
                    icon="arrow-right"
                    aria-label="Next match"
                    disabled={!search.hits.length}
                    onClick={() => step(1)}
                  />
                </>
              )}
            </form>
            <span className="mx-1 h-4 w-px bg-line" />
            <Button size="sm" variant="ghost" iconOnly aria-label="Zoom out" onClick={() => zoomBy(-1)}>
              <span className="text-[15px] leading-none">−</span>
            </Button>
            <Menu
              label="Zoom"
              width={160}
              trigger={(t) => (
                <MenuButton trigger={t} icon="maximize" aria-label="Zoom">
                  <span className="font-mono">{pct}%</span>
                </MenuButton>
              )}
            >
              <MenuItem onSelect={() => setZoom("width")}>Fit width</MenuItem>
              <MenuItem onSelect={() => setZoom("page")}>Fit page</MenuItem>
              <MenuSeparator />
              {STEPS.map((s) => (
                <MenuItem key={s} onSelect={() => setZoom(s)}>
                  {Math.round(s * 100)}%
                </MenuItem>
              ))}
            </Menu>
            <Button size="sm" variant="ghost" iconOnly icon="plus" aria-label="Zoom in" onClick={() => zoomBy(1)} />
          </>
        }
      >
        <Button
          size="sm"
          variant="ghost"
          iconOnly
          icon="layers"
          aria-label={thumbs ? "Hide thumbnails" : "Show thumbnails"}
          aria-pressed={thumbs}
          onClick={() => setThumbs((t) => !t)}
        />
        <span className="truncate text-text">{title ?? baseName(spec.path)}</span>
        <span className="shrink-0 font-mono">
          {pdf.doc.numPages} page{pdf.doc.numPages === 1 ? "" : "s"} · {formatBytes(bytes)}
        </span>
      </SubHeader>
      <div className="flex min-h-0 flex-1">
        {thumbs && (
          <nav
            aria-label="Pages"
            className="flex w-32 shrink-0 flex-col items-center gap-3 overflow-y-auto border-r border-line bg-surface-sunk py-3"
          >
            {sizes.map((s, i) => {
              const hit = search?.hits.find((h) => h.page === i + 1);
              return (
                <Button
                  key={i}
                  variant="ghost"
                  aria-label={`Page ${i + 1}`}
                  aria-current={page === i + 1 ? "page" : undefined}
                  onClick={() => goTo(i + 1)}
                  className="h-auto! flex-col gap-1! p-1!"
                >
                  <span
                    className={`relative block overflow-hidden rounded-sm border bg-surface-card ${page === i + 1 ? "border-text-secondary" : "border-line"}`}
                    style={{ width: THUMB_W, height: (s.h / s.w) * THUMB_W }}
                  >
                    <span className="artifact-paper absolute inset-0" />
                    <PdfPage
                      doc={pdf.doc}
                      lib={pdf.lib}
                      n={i + 1}
                      scale={THUMB_W / s.w}
                      root={null}
                      thumb
                      active={active}
                    />
                  </span>
                  <span className={`font-mono text-[10.5px] ${page === i + 1 ? "text-text" : "text-text-muted"}`}>
                    {i + 1}
                    {hit ? ` · ${hit.count}` : ""}
                  </span>
                </Button>
              );
            })}
          </nav>
        )}
        <div ref={scroller} onScroll={onScroll} className="relative min-w-0 flex-1 overflow-auto bg-surface-sunk">
          <div className="flex flex-col items-center" style={{ gap: GAP, padding: GAP }}>
            {sizes.map((s, i) => (
              <div
                key={i}
                className="artifact-paper relative shrink-0 overflow-hidden rounded-sm"
                style={{ width: Math.floor(s.w * scale), height: Math.floor(s.h * scale) }}
              >
                <PdfPage
                  doc={pdf.doc}
                  lib={pdf.lib}
                  n={i + 1}
                  scale={scale}
                  root={scroller.current}
                  active={active}
                  query={search?.q}
                  current={!!search?.hits.length && search.hits[search.at].page === i + 1}
                />
              </div>
            ))}
          </div>
          <span className="pointer-events-none sticky bottom-3 left-full mr-3 inline-block -translate-x-full rounded-md border border-line bg-surface-overlay px-2 py-0.5 font-mono text-[11px] text-text-secondary">
            {page} / {sizes.length}
          </span>
        </div>
      </div>
    </div>
  );
}

/** One page: drawn when near the view, released when far, with a selectable text layer. */
function PdfPage({
  doc,
  lib,
  n,
  scale,
  root,
  thumb,
  active,
  query,
  current,
}: {
  doc: PDFDocumentProxy;
  lib: PdfJs;
  n: number;
  scale: number;
  root: HTMLElement | null;
  thumb?: boolean;
  active: boolean;
  query?: string;
  current?: boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const text = useRef<HTMLDivElement>(null);
  const [near, setNear] = useState(false);
  const [drawn, setDrawn] = useState(0);

  useEffect(() => {
    const el = host.current;
    if (!el) return;
    const io = new IntersectionObserver(([e]) => setNear(e.isIntersecting), {
      root: thumb ? null : root,
      rootMargin: thumb ? "400px 0px" : "1200px 0px",
    });
    io.observe(el);
    return () => io.disconnect();
  }, [root, thumb]);

  useEffect(() => {
    const c = canvas.current;
    if (!c) return;
    if (!near || !active) {
      if (!near) {
        c.width = 0;
        c.height = 0;
        if (text.current) text.current.replaceChildren();
      }
      return;
    }
    let cancelled = false;
    let task: ReturnType<PDFPageProxy["render"]> | null = null;
    let layer: InstanceType<PdfJs["TextLayer"]> | null = null;
    void doc.getPage(n).then(async (p) => {
      if (cancelled) return;
      const ratio = Math.min(window.devicePixelRatio || 1, 2);
      const v = p.getViewport({ scale });
      c.width = Math.floor(v.width * ratio);
      c.height = Math.floor(v.height * ratio);
      c.style.width = `${Math.floor(v.width)}px`;
      c.style.height = `${Math.floor(v.height)}px`;
      task = p.render({ canvas: c, viewport: v, transform: ratio !== 1 ? [ratio, 0, 0, ratio, 0, 0] : undefined });
      try {
        await task.promise;
      } catch {
        return; // cancelled by a newer render
      }
      if (cancelled || thumb || !text.current) return;
      text.current.replaceChildren();
      text.current.style.setProperty("--total-scale-factor", String(scale));
      layer = new lib.TextLayer({ textContentSource: p.streamTextContent(), container: text.current, viewport: v });
      await layer.render().catch(() => undefined);
      if (!cancelled) setDrawn((d) => d + 1);
    });
    return () => {
      cancelled = true;
      task?.cancel();
      layer?.cancel();
    };
  }, [near, active, doc, lib, n, scale, thumb]);

  // Search hits: mark the text-layer spans that contain the query.
  useEffect(() => {
    const el = text.current;
    if (!el) return;
    let first = true;
    el.querySelectorAll("span").forEach((s) => {
      const hit = !!query && (s.textContent ?? "").toLowerCase().includes(query);
      s.classList.toggle("pdf-hit", hit);
      s.classList.toggle("current", hit && !!current && first);
      if (hit && current && first) {
        first = false;
        s.scrollIntoView({ block: "center" });
      }
    });
  }, [query, current, drawn]);

  return (
    <div ref={host} className="absolute inset-0">
      <canvas ref={canvas} className="block" aria-hidden="true" />
      {!thumb && <div ref={text} className="pdf-text" />}
    </div>
  );
}
