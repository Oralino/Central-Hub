// Turns a drawn SVG chart into a PNG for the clipboard (T-089). The chart's colours come from
// CSS classes and variables, which a standalone SVG would lose, so the computed paint and font
// of every element is written into a copy first.

const PAINT = [
  "fill",
  "stroke",
  "stroke-width",
  "stroke-dasharray",
  "font-family",
  "font-size",
  "font-weight",
  "opacity",
];

function inlineStyles(from: Element, to: Element) {
  const cs = getComputedStyle(from);
  const style = PAINT.map((p) => `${p}:${cs.getPropertyValue(p)}`).join(";");
  to.setAttribute("style", style);
  const a = Array.from(from.children);
  const b = Array.from(to.children);
  a.forEach((el, i) => inlineStyles(el, b[i]));
}

/** PNG of the SVG on the given background colour, at twice its size for sharp text. */
export async function svgToPng(svg: SVGSVGElement, background: string): Promise<Blob> {
  const box = svg.getBoundingClientRect();
  const w = Math.max(1, Math.round(box.width));
  const h = Math.max(1, Math.round(box.height));
  const copy = svg.cloneNode(true) as SVGSVGElement;
  inlineStyles(svg, copy);
  copy.setAttribute("xmlns", "http://www.w3.org/2000/svg");
  copy.setAttribute("width", String(w));
  copy.setAttribute("height", String(h));
  const bg = document.createElementNS("http://www.w3.org/2000/svg", "rect");
  bg.setAttribute("width", "100%");
  bg.setAttribute("height", "100%");
  bg.setAttribute("fill", background);
  copy.insertBefore(bg, copy.firstChild);
  const url = URL.createObjectURL(new Blob([new XMLSerializer().serializeToString(copy)], { type: "image/svg+xml" }));
  try {
    const img = new Image();
    img.decoding = "sync";
    await new Promise<void>((ok, bad) => {
      img.onload = () => ok();
      img.onerror = () => bad(new Error("The chart couldn't be drawn as an image."));
      img.src = url;
    });
    const canvas = document.createElement("canvas");
    canvas.width = w * 2;
    canvas.height = h * 2;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("The chart couldn't be drawn as an image.");
    ctx.scale(2, 2);
    ctx.drawImage(img, 0, 0, w, h);
    return await new Promise<Blob>((ok, bad) =>
      canvas.toBlob((b) => (b ? ok(b) : bad(new Error("The chart couldn't be drawn as an image."))), "image/png"),
    );
  } finally {
    URL.revokeObjectURL(url);
  }
}
