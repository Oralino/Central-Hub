// Viewers for pictures, PDFs, sound, video and web pages (T-089). Pictures, PDFs and media load
// through the asset protocol (one checked file at a time), so nothing big crosses the bridge.
import { useState } from "react";
import { openPageInBrowser } from "../../artifacts/store";
import { Button, Segmented } from "../../ui";
import { PartialNote, PreText, ViewerBar, textBytes, useFileUrl, useText, type ViewerProps } from "./common";

type Zoom = "fit" | number;
const STEPS = [0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4];

export function ImageViewer(p: ViewerProps) {
  const url = useFileUrl(p);
  const [zoom, setZoom] = useState<Zoom>("fit");
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  const step = (dir: 1 | -1) => {
    const cur = zoom === "fit" ? 1 : zoom;
    const next = dir > 0 ? STEPS.find((s) => s > cur + 0.001) : [...STEPS].reverse().find((s) => s < cur - 0.001);
    if (next) setZoom(next);
  };
  return (
    <>
      <ViewerBar probe={p.probe}>
        {size && (
          <span className="mr-1 font-mono">
            {size.w} × {size.h}
          </span>
        )}
        <Button size="sm" variant="ghost" iconOnly aria-label="Zoom out" onClick={() => step(-1)}>
          −
        </Button>
        {zoom !== "fit" && <span className="w-10 text-center font-mono">{Math.round(zoom * 100)}%</span>}
        <Button size="sm" variant="ghost" iconOnly aria-label="Zoom in" onClick={() => step(1)}>
          +
        </Button>
        <Button size="sm" variant={zoom === "fit" ? "secondary" : "ghost"} onClick={() => setZoom("fit")}>
          Fit
        </Button>
        <Button size="sm" variant={zoom === 1 ? "secondary" : "ghost"} onClick={() => setZoom(1)}>
          100%
        </Button>
      </ViewerBar>
      <div
        className="flex min-h-0 flex-1 overflow-auto bg-surface-sunk p-4"
        onWheel={(e) => {
          if (!e.ctrlKey) return;
          e.preventDefault();
          step(e.deltaY < 0 ? 1 : -1);
        }}
      >
        {url && (
          <img
            src={url}
            alt={p.rel}
            onLoad={(e) => setSize({ w: e.currentTarget.naturalWidth, h: e.currentTarget.naturalHeight })}
            onError={() =>
              p.onFail("The picture couldn't be loaded. It may be damaged or in a format Windows can't draw.")
            }
            style={zoom === "fit" ? undefined : { width: size ? size.w * zoom : undefined, maxWidth: "none" }}
            className={zoom === "fit" ? "m-auto max-h-full max-w-full object-contain" : "m-auto h-auto shrink-0"}
          />
        )}
      </div>
    </>
  );
}

export function PdfViewer(p: ViewerProps) {
  const url = useFileUrl(p);
  return (
    <>
      <ViewerBar probe={p.probe} />
      {url && (
        <iframe
          title={p.rel}
          src={url}
          className="min-h-0 w-full flex-1 border-0 bg-surface-sunk"
          onError={() => p.onFail("The PDF couldn't be shown here.")}
        />
      )}
    </>
  );
}

export function MediaViewer(p: ViewerProps & { video: boolean }) {
  const url = useFileUrl(p);
  const fail = () =>
    p.onFail("This format can't be played here (the codec may not be supported by Windows' web view).");
  return (
    <>
      <ViewerBar probe={p.probe} />
      <div className="flex min-h-0 flex-1 items-center justify-center bg-surface-sunk p-4">
        {url &&
          (p.video ? (
            <video src={url} controls preload="metadata" onError={fail} className="max-h-full max-w-full rounded-lg" />
          ) : (
            <audio src={url} controls preload="metadata" onError={fail} className="w-full max-w-md" />
          ))}
      </div>
    </>
  );
}

export function HtmlViewer(p: ViewerProps) {
  const slice = useText(p);
  const [mode, setMode] = useState<"preview" | "source">("preview");
  return (
    <>
      <ViewerBar probe={p.probe}>
        <Segmented
          size="sm"
          aria-label="View"
          value={mode}
          onChange={setMode}
          options={[
            { value: "preview", label: "Preview" },
            { value: "source", label: "Source" },
          ]}
        />
        <Button size="sm" icon="globe" onClick={() => openPageInBrowser(p.root, p.rel)}>
          Open in browser
        </Button>
      </ViewerBar>
      {slice?.truncated && <PartialNote shown={textBytes(slice.text)} size={slice.size} />}
      {slice &&
        (mode === "preview" ? (
          <>
            <p className="border-b border-line px-3 py-1.5 text-[12px] text-text-muted">
              Scripts, forms and links are switched off in this preview, and files next to the page don't load. Open it
              in the browser to see it as it is.
            </p>
            {/* An empty sandbox: no scripts, no same-origin access, no navigation, no popups. On paper, as in
                a browser: a page that sets no background is black text on white in every theme (T-172). */}
            <div className="flex min-h-0 flex-1 overflow-hidden">
              <iframe
                title={p.rel}
                sandbox=""
                srcDoc={slice.text}
                style={{ colorScheme: "light" }}
                className="artifact-paper min-h-0 w-full flex-1 border-0"
              />
            </div>
          </>
        ) : (
          <PreText text={slice.text} />
        ))}
    </>
  );
}
