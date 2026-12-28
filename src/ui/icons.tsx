// Hub icon set, generated from brain/design/brand/icons/*.svg by scripts/generate-icons.mjs
// (T-021). Do not edit by hand: add or change the SVG there and run `npm run icons`.
// 24px grid, 1.6px stroke, currentColor.
import type { SVGProps } from "react";

const PATHS = {
  alert: [{ d: "M12 4 21 19.5H3zM12 10v4" }, { d: "M12 17h.01", dot: true }],
  archive: [{ d: "M4 5h16v4H4zM5.5 9v10h13V9M10 13h4" }],
  "arrow-left": [{ d: "M19 12H5M11 6l-6 6 6 6" }],
  "arrow-right": [{ d: "M5 12h14M13 6l6 6-6 6" }],
  bolt: [{ d: "M13 3.5 5.5 13.5h5.5l-1 7 7.5-10H12z" }],
  braces: [
    {
      d: "M8 4H7a2 2 0 0 0-2 2v3.5A2.5 2.5 0 0 1 2.5 12 2.5 2.5 0 0 1 5 14.5V18a2 2 0 0 0 2 2h1M16 4h1a2 2 0 0 1 2 2v3.5a2.5 2.5 0 0 0 2.5 2.5 2.5 2.5 0 0 0-2.5 2.5V18a2 2 0 0 1-2 2h-1",
    },
  ],
  branch: [
    { d: "M7 4.5v10M7 19.5a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM17 8.5a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM17 8.5c0 4.5-10 3.5-10 7" },
  ],
  canvas: [{ d: "M4 4h7v9H4zM13 4h7v5h-7zM13 11h7v9h-7zM4 15h7v5H4z" }],
  chat: [
    { d: "M5 5h14a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H10l-4.5 3.5V16H5a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1z" },
    { d: "M9 10.5h.01M12 10.5h.01M15 10.5h.01", dot: true },
  ],
  check: [{ d: "M5 12.5l4.5 4.5L19 7.5" }],
  "chev-d": [{ d: "M6 9.5l6 6 6-6" }],
  "chev-r": [{ d: "M9.5 6l6 6-6 6" }],
  "chev-u": [{ d: "M6 14.5l6-6 6 6" }],
  clock: [{ d: "M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17zM12 7.5V12l3 2" }],
  cloud: [{ d: "M7.5 18.5a4 4 0 0 1-.6-8A5.8 5.8 0 0 1 18 11.5a3.5 3.5 0 0 1-.5 7z" }],
  code: [{ d: "M8.5 7 3.5 12l5 5M15.5 7l5 5-5 5" }],
  collapse: [{ d: "M7 4l5 5 5-5" }, { d: "M7 20l5-5 5 5" }],
  comment: [{ d: "M4 5h16v11h-9.5L6 19.5V16H4z" }],
  commit: [{ d: "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM12 3v6M12 15v6" }],
  copy: [{ d: "M9 9h10v10H9zM5 15V5h10" }],
  cpu: [{ d: "M7.5 7.5h9v9h-9zM10 3.5v4M14 3.5v4M10 16.5v4M14 16.5v4M3.5 10h4M3.5 14h4M16.5 10h4M16.5 14h4" }],
  database: [
    {
      d: "M4 6c0-1.7 3.6-3 8-3s8 1.3 8 3-3.6 3-8 3-8-1.3-8-3zM4 6v12c0 1.7 3.6 3 8 3s8-1.3 8-3V6M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3",
    },
  ],
  diagram: [{ d: "M9 3h6v5H9zM3 16h6v5H3zM15 16h6v5h-6zM12 8v4M6 16v-4h12v4" }],
  diff: [{ d: "M7 4.5v7M3.5 8h7M14 16h7M17.5 4.5 13 19.5" }],
  document: [{ d: "M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8zM14 3v5h5M9 13h6M9 17h6M9 9h2" }],
  dollar: [
    {
      d: "M12 3.5v17M16 7.5c-.8-1.3-2.3-2-4-2-2.2 0-3.8 1.1-3.8 2.9 0 4 7.8 2 7.8 6.2 0 1.9-1.7 3-4 3-1.8 0-3.3-.8-4.1-2.1",
    },
  ],
  download: [{ d: "M12 4v11M7.5 10.5 12 15l4.5-4.5M5 19.5h14" }],
  edit: [{ d: "M4.5 19.5l1-4L16 5a2.1 2.1 0 0 1 3 3L8.500 18.5zM14 7l3 3" }],
  extensions: [{ d: "M4 9V5h4a2 2 0 1 1 4 0h4v4a2 2 0 1 1 0 4v4h-4a2 2 0 1 0-4 0H4v-4a2 2 0 1 0 0-4z" }],
  external: [{ d: "M14 4.5h5.5V10M19.5 4.5l-8.5 8.5M17.5 14v5.5h-13v-13H10" }],
  eye: [
    {
      d: "M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12zM12 14.8a2.8 2.8 0 1 0 0-5.6 2.8 2.8 0 0 0 0 5.6z",
    },
  ],
  file: [{ d: "M7 3.5h6.5L18 8v12.5H7zM13.5 3.5V8H18" }],
  filter: [{ d: "M4 6.5h16M7 12h10M10 17.5h4" }],
  folder: [
    { d: "M3.5 7.5A1.5 1.5 0 0 1 5 6h4l2 2h8a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z" },
  ],
  gauge: [{ d: "M4 16a8 8 0 1 1 16 0M12 16l4-5" }, { d: "M12 16h.01", dot: true }],
  globe: [
    {
      d: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM3 12h18M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9c-2.5-2.6-3.8-5.6-3.8-9S9.5 5.6 12 3z",
    },
  ],
  grip: [{ d: "M9 5h.01M15 5h.01M9 12h.01M15 12h.01M9 19h.01M15 19h.01", dot: true }],
  image: [{ d: "M4 5h16v14H4zM4 16l4.5-4.5 4 4 3-3L20 16" }, { d: "M9 9.5h.01", dot: true }],
  info: [{ d: "M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17zM12 11v5" }, { d: "M12 8h.01", dot: true }],
  jobs: [{ d: "M3 12h3.5l2.5-6 4 12 2.5-6H21" }],
  key: [{ d: "M8 15.5a3.5 3.5 0 1 1 0-7 3.5 3.5 0 0 1 0 7zM11.5 12H20M17.5 12v3M20 12v2" }],
  layers: [{ d: "M12 3.5 20.5 8 12 12.5 3.5 8zM3.5 12.5 12 17l8.5-4.5" }],
  list: [{ d: "M9 6h11M9 12h11M9 18h11" }, { d: "M4 6h.01M4 12h.01M4 18h.01", dot: true }],
  maximize: [{ d: "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" }],
  merge: [{ d: "M7 4.5v15M7 8.5c0 5 10 3 10 8v3M7 6.5a2 2 0 1 0 0-.01" }],
  mic: [{ d: "M12 14.5a3 3 0 0 0 3-3V6a3 3 0 0 0-6 0v5.5a3 3 0 0 0 3 3zM6 11.5a6 6 0 0 0 12 0M12 17.5V21" }],
  minimize: [{ d: "M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5" }],
  monitor: [{ d: "M4 5h16a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1zM9 21h6M12 17v4" }],
  moon: [{ d: "M19.5 14.5A7.5 7.5 0 0 1 9.5 4.5a7.5 7.5 0 1 0 10 10z" }],
  more: [{ d: "M6 12h.01M12 12h.01M18 12h.01", dot: true }],
  palette: [
    {
      d: "M12 3a9 9 0 0 0 0 18c1.1 0 1.8-.9 1.8-1.9 0-.5-.2-.9-.5-1.3-.3-.4-.5-.8-.5-1.3 0-1 .8-1.8 1.8-1.8H17a4 4 0 0 0 4-4c0-4.3-4-7.7-9-7.7z",
    },
  ],
  panel: [{ d: "M4 6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2zM14.5 4v16" }],
  paperclip: [
    { d: "M20 11.5l-8.2 8.2a5 5 0 0 1-7-7l8.5-8.5a3.3 3.3 0 0 1 4.7 4.7l-8.5 8.5a1.7 1.7 0 0 1-2.4-2.4L15 7.5" },
  ],
  pause: [{ d: "M8.5 5.5v13M15.5 5.5v13" }],
  phone: [
    {
      d: "M8.5 3h7A1.5 1.5 0 0 1 17 4.5v15a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 7 19.5v-15A1.5 1.5 0 0 1 8.5 3zM11 18h2",
    },
  ],
  play: [{ d: "M8 5.5v13l10.5-6.5z" }],
  plug: [{ d: "M9 3.5V8M15 3.5V8M6.5 8h11v3a5.5 5.5 0 0 1-11 0zM12 16.5v4" }],
  plus: [{ d: "M12 5v14M5 12h14" }],
  pointer: [{ d: "M5 4l5.5 15 2.2-6.3L19 10.5 5 4zM13 13l5 5" }],
  qr: [{ d: "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h2v2h-2zM18 14h2M14 18v2M18 18h2v2h-2z" }],
  refresh: [{ d: "M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4.5v4.5H15" }],
  robot: [{ d: "M6 8.5h12v9.5H6zM12 5v3.5M3.5 12v3M20.5 12v3" }, { d: "M9.5 13h.01M14.5 13h.01", dot: true }],
  roster: [
    {
      d: "M9 11a3.2 3.2 0 1 0 0-6.4A3.2 3.2 0 0 0 9 11zM3.5 19.5c0-3 2.5-5.5 5.5-5.5s5.5 2.5 5.5 5.5M16 4.8a3.2 3.2 0 0 1 0 6M20.5 19.5c0-2.6-1.5-4.6-3.8-5.3",
    },
  ],
  save: [{ d: "M5 4h11l3 3v13H5zM8 4v5h7V4M8 20v-6h8v6" }],
  search: [{ d: "M10.5 17.5a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4.5-4.5" }],
  send: [{ d: "M12 19V5.5M6.5 11 12 5.5 17.5 11" }],
  settings: [{ d: "M4 7h9M17 7h3M4 17h3M11 17h9M15 4.5v5M9 14.5v5" }],
  shield: [{ d: "M12 3.5l7 2.8v5.4c0 4.2-2.9 7.3-7 8.8-4.1-1.5-7-4.6-7-8.8V6.3z" }],
  slides: [{ d: "M3 4h18M4 4v11a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1V4M12 16v4M8 20h8M8 12l3-3 2 2 3-3" }],
  sparkle: [
    { d: "M12 3.5c.6 4.3 2.2 6.7 6.5 7.5-4.3.8-5.9 3.2-6.5 7.5-.6-4.3-2.2-6.7-6.5-7.5 4.3-.8 5.9-3.2 6.5-7.5z" },
    { d: "M19 4h.01M5 19h.01", dot: true },
  ],
  stop: [{ d: "M7.5 7.5h9v9h-9z" }],
  table: [{ d: "M5 4h14a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM4 9.5h16M4 14.5h16M10 4v16" }],
  tablet: [
    {
      d: "M6.5 3h11a1.5 1.5 0 0 1 1.5 1.5v15a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 5 19.5v-15A1.5 1.5 0 0 1 6.5 3zM11 18h2",
    },
  ],
  terminal: [{ d: "M4 5h16v14H4zM8 10l2.5 2L8 14M13 14.5h3" }],
  tool: [{ d: "M14.6 4.2a4.5 4.5 0 0 0-5.2 6L4 15.6V20h4.4l5.4-5.4a4.5 4.5 0 0 0 6-5.2l-2.9 2.9-3.1-.6-.6-3.1z" }],
  trash: [{ d: "M4.5 7h15M9.5 7V4.5h5V7M6.5 7l.9 13h9.2l.9-13M10 11v5.5M14 11v5.5" }],
  undo: [{ d: "M9 14 4.5 9.5 9 5M4.5 9.5h10a5.5 5.5 0 0 1 0 11h-3" }],
  usage: [{ d: "M4 19.5h16M6.5 16v-4M11 16V6M15.5 16v-7M20 16v-2.5" }],
  wrap: [{ d: "M4 6h16M4 12h13a3 3 0 0 1 0 6h-4M15 16l-2 2 2 2M4 18h5" }],
  x: [{ d: "M6.5 6.5l11 11M17.5 6.5l-11 11" }],
} satisfies Record<string, { d: string; dot?: boolean }[]>;

export type IconName = keyof typeof PATHS;

export const ICON_NAMES = Object.keys(PATHS) as IconName[];

type IconProps = { name: IconName; size?: number; label?: string } & Omit<SVGProps<SVGSVGElement>, "name">;

// Decorative by default (aria-hidden). Pass `label` when the icon carries meaning on its own.
export function Icon({ name, size = 16, label, ...rest }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.6}
      strokeLinecap="round"
      strokeLinejoin="round"
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
      focusable="false"
      {...rest}
    >
      {(PATHS[name] as readonly { d: string; dot?: boolean }[]).map((p, i) => (
        <path key={i} d={p.d} strokeWidth={p.dot ? 3 : undefined} />
      ))}
    </svg>
  );
}
