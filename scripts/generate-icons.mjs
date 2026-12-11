// Regenerates src/ui/icons.tsx from brain/design/brand/icons/*.svg.
// Run with `npm run icons` after adding or changing an icon. Each SVG is a 24px stroke icon
// made only of <path> elements; a path with stroke-width="3" is drawn as a dot.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const iconDir = join(root, "brain/design/brand/icons");
const outFile = join(root, "src/ui/icons.tsx");

const entries = readdirSync(iconDir)
  .filter((file) => file.endsWith(".svg"))
  .sort()
  .map((file) => {
    const svg = readFileSync(join(iconDir, file), "utf8");
    const paths = [...svg.matchAll(/<path\s+([^>]*?)\/>/g)].map(([, attrs]) => {
      const d = /\bd="([^"]+)"/.exec(attrs)?.[1];
      if (!d) throw new Error(`${file}: a <path> has no d attribute`);
      const dot = /stroke-width="3"/.test(attrs);
      return dot ? `{ d: ${JSON.stringify(d)}, dot: true }` : `{ d: ${JSON.stringify(d)} }`;
    });
    if (paths.length === 0) throw new Error(`${file}: no <path> elements`);
    return `  ${JSON.stringify(file.slice(0, -4))}: [${paths.join(", ")}],`;
  });

const source = `// Hub icon set, generated from brain/design/brand/icons/*.svg by scripts/generate-icons.mjs
// (T-021). Do not edit by hand: add or change the SVG there and run \`npm run icons\`.
// 24px grid, 1.6px stroke, currentColor.
import type { SVGProps } from "react";

const PATHS = {
${entries.join("\n")}
} satisfies Record<string, { d: string; dot?: boolean }[]>;

export type IconName = keyof typeof PATHS;

export const ICON_NAMES = Object.keys(PATHS) as IconName[];

type IconProps = { name: IconName; size?: number; label?: string } & Omit<SVGProps<SVGSVGElement>, "name">;

// Decorative by default (aria-hidden). Pass \`label\` when the icon carries meaning on its own.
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
`;

writeFileSync(outFile, source);
console.log(`Wrote ${entries.length} icons to src/ui/icons.tsx`);
