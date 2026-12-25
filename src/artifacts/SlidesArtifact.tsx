// Slides artifact (T-069): a PowerPoint deck as thumbnails, the selected slide and its
// speaker notes, plus Present (full screen, arrow keys, Esc). The deck is read in Rust
// (slides.rs) into text boxes, pictures and tables placed in EMUs; here they are laid out
// to scale. Charts and SmartArt show as labelled boxes; the header opens the deck in
// PowerPoint for the full fidelity. Pictures come from the deck's media folder as blob URLs
// that are freed when the artifact closes.
import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { Badge, Button, Icon, Kbd } from "../ui";
import { api } from "./client";
import type { Deck, Slide, SlideParagraph, SlideShape } from "./api";
import { BodyState, SubHeader, useArtifactExport } from "./parts";
import type { BodyProps } from "./ArtifactPanel";
import { baseName, refreshArtifact, type FileSpec } from "./store";
import { formatBytes } from "./SqliteArtifact";

const EMU_PER_PT = 12700;
const MIME: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  svg: "image/svg+xml",
  webp: "image/webp",
  bmp: "image/bmp",
};

/** Default size in points when a run sets none, as PowerPoint's default masters do. */
function defaultSize(placeholder: string | null, level: number): number {
  switch (placeholder) {
    case "ctrTitle":
      return 44;
    case "title":
      return 40;
    case "subTitle":
      return 24;
    case "body":
    case "obj":
      return Math.max(12, 20 - 2 * level);
    default:
      return 18;
  }
}

/** Relative luminance of a #rrggbb colour, 0 (black) to 1 (white). */
function luminance(hex: string | null | undefined): number | null {
  const m = hex ? /^#([0-9a-f]{6})$/i.exec(hex) : null;
  if (!m) return null;
  const n = parseInt(m[1], 16);
  const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((c) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function slideText(s: Slide): string {
  const lines = [s.title ? `# ${s.title}` : `# Slide ${s.index + 1}`];
  for (const sh of s.shapes) {
    if (sh.kind === "text" && sh.placeholder !== "title" && sh.placeholder !== "ctrTitle")
      for (const p of sh.paragraphs) {
        const t = p.runs.map((r) => r.text).join("");
        if (t.trim()) lines.push(`${"  ".repeat(p.level)}${p.bullet ? "- " : ""}${t}`);
      }
    if (sh.kind === "table") for (const r of sh.rows) lines.push(`| ${r.join(" | ")} |`);
  }
  if (s.notes.trim()) lines.push("", `Notes: ${s.notes.trim()}`);
  return lines.join("\n");
}

export default function SlidesArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as FileSpec;
  const [deck, setDeck] = useState<Deck | null>(null);
  const [media, setMedia] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [at, setAt] = useState(0);
  const [notes, setNotes] = useState(true);
  const [presenting, setPresenting] = useState(false);
  const [box, setBox] = useState({ w: 0, h: 0 });
  const stage = useRef<HTMLDivElement>(null);
  const show = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let alive = true;
    const urls: string[] = [];
    setError(null);
    (async () => {
      try {
        const d = await api.readDeck(spec.root, spec.path);
        if (!alive) return;
        setDeck(d);
        setAt((i) => Math.min(i, Math.max(0, d.slides.length - 1)));
        const names = [
          ...new Set(d.slides.flatMap((s) => s.shapes.flatMap((sh) => (sh.kind === "picture" ? [sh.media] : [])))),
        ];
        const out: Record<string, string> = {};
        await Promise.all(
          names.map(async (name) => {
            try {
              const bytes = await api.pptxMedia(spec.root, spec.path, name);
              // After cleanup nothing would revoke a new URL, so none is made.
              if (!alive) return;
              const ext = name.split(".").pop()?.toLowerCase() ?? "";
              const url = URL.createObjectURL(new Blob([bytes], { type: MIME[ext] ?? "application/octet-stream" }));
              urls.push(url);
              out[name] = url;
            } catch {
              // A picture the reader can't show (EMF/WMF, missing part) stays a labelled box.
            }
          }),
        );
        if (alive) setMedia(out);
      } catch (e) {
        if (alive) setError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      alive = false;
      urls.forEach((u) => URL.revokeObjectURL(u));
    };
  }, [artifact.rev, spec.root, spec.path]);

  useEffect(() => {
    const el = stage.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setBox({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, [deck, notes]);

  // Present: the browser's full screen on the show element; Esc leaves it.
  useEffect(() => {
    const onChange = () => setPresenting(document.fullscreenElement === show.current && !!show.current);
    document.addEventListener("fullscreenchange", onChange);
    return () => document.removeEventListener("fullscreenchange", onChange);
  }, []);
  const present = () => void show.current?.requestFullscreen().catch(() => setPresenting(true));
  const leave = () => (document.fullscreenElement ? void document.exitFullscreen() : setPresenting(false));

  const count = deck?.slides.length ?? 0;
  const go = (d: number) => setAt((i) => Math.min(Math.max(0, i + d), Math.max(0, count - 1)));
  const onKey = (e: React.KeyboardEvent) => {
    if (["ArrowRight", "ArrowDown", "PageDown", " "].includes(e.key)) {
      e.preventDefault();
      go(1);
    } else if (["ArrowLeft", "ArrowUp", "PageUp"].includes(e.key)) {
      e.preventDefault();
      go(-1);
    } else if (e.key === "Home") setAt(0);
    else if (e.key === "End") setAt(count - 1);
    else if (e.key === "Escape" && presenting) leave();
  };

  useEffect(() => {
    if (presenting) show.current?.focus();
  }, [presenting]);
  useEffect(() => {
    document.getElementById(`slide-thumb-${artifact.id}-${at}`)?.scrollIntoView({ block: "nearest" });
  }, [at, artifact.id]);

  const outline = useMemo(() => deck?.slides.map(slideText).join("\n\n") ?? "", [deck]);
  useArtifactExport(artifact.id, {
    text: () => outline,
    fileName: baseName(spec.path).replace(/\.pptx$/i, ".md"),
    openPath: spec.path,
  });

  if (error) return <BodyState error={error} onRetry={() => refreshArtifact(artifact.id)} />;
  if (!deck) return <BodyState loading />;
  if (!count) return <BodyState error="This deck has no slides." />;

  const slide = deck.slides[at];
  const ratio = deck.width / deck.height;
  const mainW = Math.max(120, Math.min(box.w - 48, (box.h - 48) * ratio));
  const screenW = Math.min(window.screen.width, window.screen.height * ratio);

  return (
    <div className="flex min-h-0 flex-1 flex-col" onKeyDown={onKey}>
      <SubHeader
        right={
          <>
            <Button size="sm" variant="ghost" icon="comment" aria-pressed={notes} onClick={() => setNotes((n) => !n)}>
              Notes
            </Button>
            <Button size="sm" icon="play" onClick={present}>
              Present
            </Button>
          </>
        }
      >
        <span className="truncate text-text">{deck.slides[0]?.title || baseName(spec.path)}</span>
        <span className="shrink-0 font-mono">
          {count} slide{count === 1 ? "" : "s"}, {Math.round((deck.width / deck.height) * 9) === 16 ? "16:9" : "4:3"},{" "}
          {formatBytes(deck.size)}
        </span>
      </SubHeader>
      <div className="flex min-h-0 flex-1">
        <nav
          aria-label="Slides"
          className="flex w-44 shrink-0 flex-col gap-2 overflow-y-auto border-r border-line bg-surface-sunk p-2.5"
        >
          {deck.slides.map((s, i) => (
            <Button
              key={i}
              id={`slide-thumb-${artifact.id}-${i}`}
              variant="ghost"
              aria-label={`Slide ${i + 1}${s.title ? `: ${s.title}` : ""}`}
              aria-current={i === at ? "true" : undefined}
              onClick={() => setAt(i)}
              className="h-auto! items-start! gap-1.5! p-1!"
            >
              <span
                className={`w-4 shrink-0 pt-0.5 text-right font-mono text-[10.5px] ${i === at ? "text-text" : "text-text-muted"}`}
              >
                {i + 1}
              </span>
              <span
                className={`relative block w-32 flex-none overflow-hidden rounded-sm border ${i === at ? "border-text-secondary" : "border-line"} ${s.hidden ? "opacity-50" : ""}`}
              >
                <SlideView deck={deck} slide={s} width={128} media={media} />
                {s.hidden && (
                  <span className="absolute top-1 right-1">
                    <Badge>Hidden</Badge>
                  </span>
                )}
              </span>
            </Button>
          ))}
        </nav>
        <div className="flex min-w-0 flex-1 flex-col">
          <div
            ref={stage}
            tabIndex={0}
            aria-label={`Slide ${at + 1} of ${count}`}
            className="relative flex min-h-0 flex-1 items-center justify-center bg-surface-sunk outline-none"
          >
            {box.w > 0 && (
              <div className="rounded-sm" style={{ width: mainW }}>
                <SlideView deck={deck} slide={slide} width={mainW} media={media} />
              </div>
            )}
            <div className="absolute right-3 bottom-3 flex items-center gap-1 rounded-md border border-line bg-surface-overlay p-0.5">
              <Button
                size="sm"
                variant="ghost"
                iconOnly
                icon="arrow-left"
                aria-label="Previous slide"
                disabled={at === 0}
                onClick={() => go(-1)}
              />
              <span className="min-w-12 text-center font-mono text-[11px] text-text-secondary">
                {at + 1} / {count}
              </span>
              <Button
                size="sm"
                variant="ghost"
                iconOnly
                icon="arrow-right"
                aria-label="Next slide"
                disabled={at === count - 1}
                onClick={() => go(1)}
              />
            </div>
          </div>
          {notes && (
            <section
              aria-label="Speaker notes"
              className="max-h-40 shrink-0 overflow-y-auto border-t border-line px-5 py-3"
            >
              <h3 className="pb-1.5 text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">
                Speaker notes
              </h3>
              <p className="text-[13px] leading-relaxed whitespace-pre-wrap text-text-secondary">
                {slide.notes.trim() || <span className="text-text-muted">No notes on this slide.</span>}
              </p>
            </section>
          )}
        </div>
      </div>
      {/* The show: kept mounted so full screen can attach to it; covers the window if the
          system refuses full screen. */}
      <div
        ref={show}
        tabIndex={-1}
        onKeyDown={onKey}
        onClick={() => go(1)}
        className={presenting ? "fixed inset-0 z-50 flex items-center justify-center bg-bg outline-none" : "hidden"}
      >
        {presenting && (
          <>
            <SlideView deck={deck} slide={slide} width={screenW} media={media} />
            <span className="absolute bottom-4 left-1/2 flex -translate-x-1/2 items-center gap-2 text-[11px] text-text-muted">
              {at + 1} / {count}, <Kbd>←</Kbd> <Kbd>→</Kbd> to move, <Kbd>Esc</Kbd> to leave
            </span>
          </>
        )}
      </div>
    </div>
  );
}

/** One slide laid out at `width` pixels. Colours come from the deck itself. */
function SlideView({
  deck,
  slide,
  width,
  media,
}: {
  deck: Deck;
  slide: Slide;
  width: number;
  media: Record<string, string>;
}) {
  const k = width / deck.width; // px per EMU
  const bg = slide.background ?? "white"; // the file's own colours, not the app's theme
  const bgLum = luminance(bg) ?? 1;
  const deckLum = luminance(deck.textColor) ?? 0;
  // A dark theme colour on a dark background would be invisible: fall back to white.
  const text = bgLum < 0.2 && deckLum < 0.2 ? "white" : deck.textColor;
  return (
    <div className="relative overflow-hidden" style={{ width, height: deck.height * k, background: bg, color: text }}>
      {slide.shapes.map((sh, i) => (
        <ShapeView key={i} shape={sh} k={k} media={media} />
      ))}
    </div>
  );
}

function ShapeView({ shape, k, media }: { shape: SlideShape; k: number; media: Record<string, string> }) {
  const frame: CSSProperties = {
    position: "absolute",
    left: shape.x * k,
    top: shape.y * k,
    width: shape.w * k,
    height: shape.h * k,
  };
  const pt = (n: number) => n * EMU_PER_PT * k;
  if (shape.kind === "picture") {
    const url = media[shape.media];
    return url ? (
      <img src={url} alt="" draggable={false} style={{ ...frame, objectFit: "contain" }} />
    ) : (
      <Placeholder frame={frame} label="Picture" />
    );
  }
  if (shape.kind === "other") return <Placeholder frame={frame} label={shape.label} />;
  if (shape.kind === "table") {
    return (
      <div style={{ ...frame, overflow: "hidden" }}>
        <table className="h-full w-full border-collapse" style={{ fontSize: pt(12) }}>
          <tbody>
            {shape.rows.map((r, ri) => (
              <tr key={ri} style={{ fontWeight: ri === 0 ? 600 : 400 }}>
                {r.map((c, ci) => (
                  <td
                    key={ci}
                    style={{
                      border: "1px solid currentColor",
                      borderColor: "color-mix(in srgb, currentColor 25%, transparent)",
                      padding: `${pt(3)}px ${pt(6)}px`,
                    }}
                  >
                    {c}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  }
  const justify = shape.anchor === "ctr" ? "center" : shape.anchor === "b" ? "flex-end" : "flex-start";
  return (
    <div
      style={{
        ...frame,
        background: shape.fill ?? undefined,
        display: "flex",
        flexDirection: "column",
        justifyContent: justify,
        padding: `${pt(3.6)}px ${pt(7.2)}px`,
        overflow: "hidden",
        lineHeight: 1.15,
        fontFamily: "var(--font-sans)",
      }}
    >
      {shape.paragraphs.map((p, i) => (
        <Para key={i} p={p} placeholder={shape.placeholder} pt={pt} />
      ))}
    </div>
  );
}

function Para({ p, placeholder, pt }: { p: SlideParagraph; placeholder: string | null; pt: (n: number) => number }) {
  const base = defaultSize(placeholder, p.level);
  const first = p.runs.find((r) => r.size)?.size ?? base;
  const title = placeholder === "title" || placeholder === "ctrTitle";
  const align = p.align === "ctr" ? "center" : p.align === "r" ? "right" : p.align === "just" ? "justify" : undefined;
  const empty = !p.runs.some((r) => r.text);
  return (
    <p
      style={{
        textAlign: align ?? (placeholder === "ctrTitle" || placeholder === "subTitle" ? "center" : undefined),
        fontSize: pt(first),
        fontWeight: title ? 600 : undefined,
        margin: `${pt(first * 0.2)}px 0 0`,
        paddingLeft: p.bullet ? pt(18 + 22 * p.level) : pt(22 * p.level),
        textIndent: p.bullet ? -pt(14) : undefined,
        minHeight: empty ? pt(first) : undefined,
        whiteSpace: "pre-wrap",
        overflowWrap: "anywhere",
      }}
    >
      {p.bullet && !empty && <span style={{ display: "inline-block", width: pt(14) }}>•</span>}
      {p.runs.map((r, i) => (
        <span
          key={i}
          style={{
            fontSize: r.size ? pt(r.size) : undefined,
            fontWeight: r.bold ? 700 : undefined,
            fontStyle: r.italic ? "italic" : undefined,
            color: r.color ?? undefined,
          }}
        >
          {r.text}
        </span>
      ))}
    </p>
  );
}

function Placeholder({ frame, label }: { frame: CSSProperties; label: string }) {
  return (
    <div
      style={{
        ...frame,
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        gap: 6,
        border: "1px dashed color-mix(in srgb, currentColor 35%, transparent)",
        borderRadius: 4,
        opacity: 0.7,
        fontSize: 11,
        fontFamily: "var(--font-sans)",
      }}
    >
      <Icon name={label === "Picture" ? "file" : "diagram"} size={12} />
      {label}
    </div>
  );
}
