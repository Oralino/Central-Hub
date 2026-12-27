// QR code tile (COMPONENTS.md "QrCode"): renders a scannable QR code as one SVG path with
// error correction M and a 4-module quiet zone. Uses `.theme-light` so modules stay dark on a
// white tile in every theme, including dark and custom themes.
import { useMemo } from "react";
import qrcode from "qrcode-generator";

const QUIET_ZONE = 4;

/** Builds one SVG path covering all dark modules of `value`, offset by the 4-module quiet zone. */
function buildQrPath(value: string): { path: string; size: number } {
  const qr = qrcode(0, "M");
  qr.addData(value);
  qr.make();
  const count = qr.getModuleCount();
  const segments: string[] = [];
  for (let row = 0; row < count; row += 1) {
    let col = 0;
    while (col < count) {
      if (!qr.isDark(row, col)) {
        col += 1;
        continue;
      }
      const start = col;
      while (col < count && qr.isDark(row, col)) col += 1;
      const run = col - start;
      segments.push(`M${start + QUIET_ZONE} ${row + QUIET_ZONE}h${run}v1h-${run}z`);
    }
  }
  return { path: segments.join(""), size: count + QUIET_ZONE * 2 };
}

export interface QrCodeProps {
  /** Text or URL encoded in the QR code. */
  value: string;
  /** Accessible name read by screen readers. */
  label: string;
  /** Rendered width and height in pixels (default 168). */
  size?: number;
  className?: string;
}

export function QrCode({ value, label, size = 168, className = "" }: QrCodeProps) {
  const { path, size: viewSize } = useMemo(() => buildQrPath(value), [value]);
  return (
    <svg
      role="img"
      aria-label={label}
      width={size}
      height={size}
      viewBox={`0 0 ${viewSize} ${viewSize}`}
      shapeRendering="crispEdges"
      className={`theme-light block shrink-0 rounded-md border border-line bg-bg text-text ${className}`}
    >
      <path d={path} fill="currentColor" />
    </svg>
  );
}
