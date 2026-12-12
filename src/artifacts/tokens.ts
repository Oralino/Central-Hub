// Design-token parsing for the design system artifact (T-070). Reads the common shapes an
// agent writes: W3C design tokens or Style Dictionary JSON (nested groups, `$value` or
// `value`, `{alias}` references), a list of `{ name, value, usage }` with one value per
// theme (this repo's own brain/design/brand/tokens.json), a flat name → value map, and CSS
// custom properties (`:root`, `.dark`, `[data-theme=…]`, prefers-color-scheme blocks).

export type TokenType = "color" | "font" | "size" | "radius" | "space" | "shadow" | "weight" | "other";

export interface Token {
  name: string;
  /** Top-level group ("color", "space"), or "" when flat. */
  group: string;
  type: TokenType;
  /** Raw value per mode; `default` when the file has one mode. */
  values: Record<string, string>;
  description?: string;
  /** The value is only a reference to another token (`{a.b}`, `var(--x)`). */
  alias?: boolean;
}

export interface TokenSet {
  tokens: Token[];
  modes: string[];
  format: "dtcg" | "list" | "flat" | "css";
}

const COLOR = /^(#[0-9a-f]{3,8}|rgba?\(|hsla?\(|oklch\(|oklab\(|color\()/i;

function inferType(name: string, value: string, hint?: string): TokenType {
  const n = name.toLowerCase();
  const h = (hint ?? "").toLowerCase();
  if (h === "color" || COLOR.test(value.trim())) return "color";
  if (h === "shadow" || n.includes("shadow")) return "shadow";
  if (h === "fontfamily" || /font-?family|(^|[.-])font($|[.-])|typeface/.test(n)) return "font";
  if (h === "fontweight" || n.includes("weight")) return "weight";
  if (n.includes("radius") || n.includes("rounded")) return "radius";
  if (/font-?size|text-?size|(^|[.-])size($|[.-])|leading|line-?height/.test(n) && /\d/.test(value)) return "size";
  if (
    h === "dimension" ||
    /space|spacing|gap|pad|margin|(^|[.-])s\d/.test(n) ||
    /^-?[\d.]+(px|rem|em)$/.test(value.trim())
  )
    return /space|spacing|gap|pad|margin/.test(n) ? "space" : n.includes("radius") ? "radius" : "space";
  return "other";
}

const isModeMap = (v: unknown): v is Record<string, string> =>
  !!v &&
  typeof v === "object" &&
  !Array.isArray(v) &&
  Object.values(v).every((x) => typeof x === "string" || typeof x === "number");

/** Resolves `{group.name}` and `var(--name)` references within a mode. */
function resolver(tokens: Token[]) {
  const byName = new Map<string, Token>();
  for (const t of tokens) {
    byName.set(t.name, t);
    byName.set(t.name.replace(/\./g, "-"), t);
  }
  const resolve = (value: string, mode: string, depth = 0): string => {
    if (depth > 8) return value;
    return value
      .replace(/\{([^}]+)\}/g, (m, ref: string) => {
        const t = byName.get(ref) ?? byName.get(ref.replace(/\./g, "-"));
        const v = t && (t.values[mode] ?? t.values.default ?? Object.values(t.values)[0]);
        return v === undefined ? m : resolve(v, mode, depth + 1);
      })
      .replace(/var\(--([\w-]+)(?:,\s*([^)]+))?\)/g, (m, ref: string, fallback?: string) => {
        const t = byName.get(ref);
        const v = t && (t.values[mode] ?? t.values.default ?? Object.values(t.values)[0]);
        return v === undefined ? (fallback ?? m) : resolve(v, mode, depth + 1);
      });
  };
  return resolve;
}

export function resolveSet(set: TokenSet, mode: string): Map<string, string> {
  const resolve = resolver(set.tokens);
  const out = new Map<string, string>();
  for (const t of set.tokens) {
    const raw = t.values[mode] ?? t.values.default ?? Object.values(t.values)[0] ?? "";
    out.set(t.name, resolve(raw, mode));
  }
  return out;
}

/** Innermost CSS blocks with the preludes around them (selector, then any @media). */
function cssBlocks(css: string): { preludes: string[]; body: string }[] {
  const out: { preludes: string[]; body: string }[] = [];
  const stack: { prelude: string; start: number; nested: boolean }[] = [];
  let last = 0;
  for (let i = 0; i < css.length; i++) {
    const c = css[i];
    if (c === "{") {
      if (stack.length) stack[stack.length - 1].nested = true;
      const prelude = css.slice(last, i).split(/[;}]/).pop()!.trim();
      stack.push({ prelude, start: i + 1, nested: false });
      last = i + 1;
    } else if (c === "}") {
      const top = stack.pop();
      if (top && !top.nested)
        out.push({ preludes: [...stack.map((s) => s.prelude), top.prelude], body: css.slice(top.start, i) });
      last = i + 1;
    }
  }
  return out;
}

function cssMode(preludes: string[]): string {
  for (const p of [...preludes].reverse()) {
    if (p.startsWith("@media")) {
      const m = /prefers-color-scheme:\s*(dark|light)/.exec(p);
      if (m) return m[1];
      continue;
    }
    const theme = /\[data-(?:theme|mode)=["']?([\w-]+)/.exec(p)?.[1];
    if (theme) return theme;
    const classes = [...p.split(",")[0].matchAll(/\.([\w-]+)/g)].map((m) => m[1]);
    // `.dark.warm` is the warm variant of dark: the last class names the mode.
    if (classes.length) return classes[classes.length - 1];
  }
  return "light";
}

function parseCss(text: string): TokenSet {
  const tokens = new Map<string, Token>();
  const modes: string[] = [];
  for (const { preludes, body } of cssBlocks(text.replace(/\/\*[\s\S]*?\*\//g, ""))) {
    const mode = cssMode(preludes);
    for (const decl of body.split(";")) {
      const d = /^\s*--([\w-]+)\s*:\s*([\s\S]+?)\s*$/.exec(decl);
      if (!d) continue;
      if (!modes.includes(mode)) modes.push(mode);
      const t = tokens.get(d[1]) ?? { name: d[1], group: d[1].split("-")[0], type: inferType(d[1], d[2]), values: {} };
      t.values[mode] = d[2];
      tokens.set(d[1], t);
    }
  }
  return { tokens: [...tokens.values()], modes, format: "css" };
}

function parseJson(data: unknown): TokenSet {
  const tokens: Token[] = [];
  const modes = new Set<string>();
  const add = (name: string, group: string, raw: unknown, hint?: string, description?: string) => {
    let values: Record<string, string>;
    if (isModeMap(raw)) {
      values = Object.fromEntries(Object.entries(raw).map(([k, v]) => [k, String(v)]));
      Object.keys(values).forEach((k) => modes.add(k));
    } else if (typeof raw === "string" || typeof raw === "number") {
      values = { default: String(raw) };
    } else if (raw && typeof raw === "object") {
      // Composite values (typography, shadow objects): show them as CSS-ish text.
      const o = raw as Record<string, unknown>;
      if ("offsetX" in o || "blur" in o)
        values = {
          default: `${o.offsetX ?? 0} ${o.offsetY ?? 0} ${o.blur ?? 0} ${o.spread ?? 0} ${o.color ?? ""}`.trim(),
        };
      else values = { default: JSON.stringify(raw) };
    } else return;
    const first = values.default ?? Object.values(values)[0] ?? "";
    tokens.push({ name, group, type: inferType(`${group}.${name}`, first, hint), values, description });
  };

  // Shape 2: lists of { name, value, usage } (possibly inside groups).
  let listed = false;
  const walkLists = (node: unknown, group: string) => {
    if (Array.isArray(node)) {
      for (const it of node)
        if (it && typeof it === "object" && "name" in it && "value" in it) {
          listed = true;
          const o = it as { name: string; value: unknown; usage?: string; description?: string; type?: string };
          add(o.name, group, o.value, o.type ?? group, o.usage ?? o.description);
        }
      return;
    }
    if (node && typeof node === "object") for (const [k, v] of Object.entries(node)) walkLists(v, group || k);
  };
  walkLists(data, "");
  if (listed) return { tokens, modes: [...modes], format: "list" };

  // Shapes 1 and 3: nested groups with $value/value leaves, or plain string leaves.
  let dtcg = false;
  const walk = (node: unknown, path: string[], inheritedType?: string) => {
    if (!node || typeof node !== "object" || Array.isArray(node)) {
      if (path.length && (typeof node === "string" || typeof node === "number"))
        add(path.join("."), path.length > 1 ? path[0] : "", node, inheritedType);
      return;
    }
    const o = node as Record<string, unknown>;
    const type = (o.$type as string) ?? (o.type as string) ?? inheritedType;
    if ("$value" in o || ("value" in o && !isGroupish(o))) {
      dtcg = true;
      add(
        path.join("."),
        path.length > 1 ? path[0] : "",
        o.$value ?? o.value,
        type,
        (o.$description ?? o.description ?? o.comment) as string | undefined,
      );
      return;
    }
    for (const [k, v] of Object.entries(o)) if (!k.startsWith("$")) walk(v, [...path, k], type);
  };
  walk(data, []);
  return { tokens, modes: [...modes], format: dtcg ? "dtcg" : "flat" };
}

const isGroupish = (o: Record<string, unknown>) =>
  Object.values(o).some((v) => v && typeof v === "object" && !Array.isArray(v) && ("value" in v || "$value" in v));

export function parseTokens(text: string, path: string): TokenSet {
  const set = /\.css$/i.test(path) ? parseCss(text) : parseJson(JSON.parse(text));
  if (!set.modes.length) set.modes = ["default"];
  // References take the type of what they point at.
  const values = resolveSet(set, set.modes[0]);
  for (const t of set.tokens) {
    const raw = (t.values[set.modes[0]] ?? t.values.default ?? Object.values(t.values)[0] ?? "").trim();
    t.alias = /^(\{[^}]+\}|var\(--[\w-]+\))$/.test(raw);
    if (t.type === "other" || t.alias) t.type = inferType(t.name, values.get(t.name) ?? raw);
  }
  return set;
}

// ---- Colour maths for the contrast checks ----

export function rgbOf(value: string): [number, number, number, number] | null {
  const v = value.trim().toLowerCase();
  let m = /^#([0-9a-f]{3,8})$/.exec(v);
  if (m) {
    let h = m[1];
    if (h.length === 3 || h.length === 4) h = [...h].map((c) => c + c).join("");
    if (h.length !== 6 && h.length !== 8) return null;
    const n = parseInt(h.slice(0, 6), 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255, h.length === 8 ? parseInt(h.slice(6), 16) / 255 : 1];
  }
  m = /^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)(?:[\s,/]+([\d.]+%?))?\s*\)$/.exec(v);
  if (m) {
    const a = m[4] ? (m[4].endsWith("%") ? parseFloat(m[4]) / 100 : parseFloat(m[4])) : 1;
    return [+m[1], +m[2], +m[3], a];
  }
  if (v === "white") return [255, 255, 255, 1];
  if (v === "black") return [0, 0, 0, 1];
  return null;
}

function lum([r, g, b]: [number, number, number, number]): number {
  const f = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
}

/** WCAG contrast of `fg` on `bg` (a translucent foreground is blended first). */
export function contrast(fg: string, bg: string): number | null {
  const f = rgbOf(fg);
  const b = rgbOf(bg);
  if (!f || !b) return null;
  const mix: [number, number, number, number] = [
    f[0] * f[3] + b[0] * (1 - f[3]),
    f[1] * f[3] + b[1] * (1 - f[3]),
    f[2] * f[3] + b[2] * (1 - f[3]),
    1,
  ];
  const [hi, lo] = [lum(mix), lum(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** The first token whose name matches one of `names` (by its last segment), in order. */
export function pick(
  set: TokenSet,
  values: Map<string, string>,
  names: string[],
  type?: TokenType,
): string | undefined {
  const last = (n: string) =>
    n
      .toLowerCase()
      .split(/[.]/)
      .pop()!
      .replace(/^color-/, "");
  for (const want of names)
    for (const t of set.tokens)
      if ((!type || t.type === type) && (last(t.name) === want || t.name.toLowerCase() === want))
        return values.get(t.name);
  return undefined;
}

// ---- Exports ----

const cssName = (n: string) => n.replace(/[.\s/]+/g, "-").replace(/^-+/, "");

export function toCss(set: TokenSet): string {
  const block = (sel: string, mode: string) =>
    `${sel} {\n${set.tokens
      .filter((t) => t.values[mode] ?? t.values.default)
      .map(
        (t) =>
          `  --${cssName(t.name)}: ${(t.values[mode] ?? t.values.default).replace(/\{([^}]+)\}/g, (_, r: string) => `var(--${cssName(r)})`)};`,
      )
      .join("\n")}\n}`;
  const [first, ...rest] = set.modes;
  return [block(":root", first), ...rest.map((m) => block(`[data-theme="${m}"]`, m))].join("\n\n") + "\n";
}

export function toDtcg(set: TokenSet): string {
  const out: Record<string, unknown> = {};
  const typeName: Record<TokenType, string | undefined> = {
    color: "color",
    font: "fontFamily",
    size: "dimension",
    radius: "dimension",
    space: "dimension",
    shadow: "shadow",
    weight: "fontWeight",
    other: undefined,
  };
  for (const mode of set.modes) {
    const root: Record<string, unknown> = set.modes.length > 1 ? ((out[mode] = {}) as Record<string, unknown>) : out;
    for (const t of set.tokens) {
      const v = t.values[mode] ?? t.values.default;
      if (v === undefined) continue;
      const parts = (t.name.includes(".") ? t.name.split(".") : [t.group || "token", t.name]).filter(Boolean);
      let node = root;
      for (const p of parts.slice(0, -1)) node = (node[p] ??= {}) as Record<string, unknown>;
      node[parts[parts.length - 1]] = {
        $value: v,
        ...(typeName[t.type] ? { $type: typeName[t.type] } : {}),
        ...(t.description ? { $description: t.description } : {}),
      };
    }
  }
  return JSON.stringify(out, null, 2) + "\n";
}

/** Tailwind v4 `@theme` with the first mode's values, plus overrides for the other modes. */
export function toTailwind(set: TokenSet): string {
  const ns: Partial<Record<TokenType, string>> = {
    color: "color",
    font: "font",
    radius: "radius",
    shadow: "shadow",
    space: "spacing",
    size: "text",
    weight: "font-weight",
  };
  const vars = set.tokens
    .filter((t) => ns[t.type])
    .map((t) => {
      const n = cssName(t.name).replace(/^(color|colors|font|radius|shadow|space|spacing|text)-/, "");
      return { t, name: `--${ns[t.type]}-${n}` };
    });
  const value = (t: Token, mode: string) =>
    (t.values[mode] ?? t.values.default ?? "").replace(/\{([^}]+)\}/g, (_, r: string) => `var(--${cssName(r)})`);
  const [first, ...rest] = set.modes;
  const theme = `@theme {\n${vars.map(({ t, name }) => `  ${name}: ${value(t, first)};`).join("\n")}\n}`;
  const others = rest.map(
    (mode) =>
      `[data-theme="${mode}"] {\n${vars
        .filter(({ t }) => t.values[mode] !== undefined)
        .map(({ t, name }) => `  ${name}: ${value(t, mode)};`)
        .join("\n")}\n}`,
  );
  return [theme, ...others].join("\n\n") + "\n";
}
