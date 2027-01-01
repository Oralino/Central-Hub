// The alignment checker behind `node scripts/cdp/cdp.mjs align` (T-222). `collect` runs inside the page
// and only reads positions; `findMisaligned` judges them here, so tests/scripts/align.test.ts can feed it
// made-up layouts. It looks for near misses: a few pixels off is nearly always a mistake, far apart is
// nearly always meant.

/** Smallest difference that counts, in CSS pixels. Below it is rounding. */
const MIN = 0.95;
/** Up to here an offset is "off" (a likely mistake); up to `CHECK` it is worth a look. */
const OFF = 4;
const CHECK = 12;
/** Furthest two centres in a row may be apart and still look like a failed attempt to line up. */
const ROW_MAX = 6;
/** Empty space (px) beside truncated text before it counts as needlessly cut off. */
const TRUNC_CHECK = 24;
const TRUNC_OFF = 40;

/**
 * Reads the visible boxes under `selector`, or under the front dialog, or the whole page. Sent to the page
 * as text by `cdp.mjs`, so it must not use anything outside itself. Changes nothing on the page.
 */
export async function collect(selector) {
  const visible = (list) =>
    [...list].filter((e) => e.checkVisibility({ opacityProperty: true, visibilityProperty: true }));
  const dialogs = '[role="dialog"], [role="alertdialog"], dialog[open]';
  // Central keeps its other screens hidden in the page: the one on screen is meant.
  const root = selector
    ? visible(document.querySelectorAll(selector))[0]
    : (visible(document.querySelectorAll(dialogs)).pop() ?? document.body);
  if (!root) return { error: `Nothing visible matches ${selector}` };
  // An opening dialog is still moving: give short animations a moment to end.
  const moving = root.getAnimations({ subtree: true }).filter((a) => a.effect?.getTiming().iterations !== Infinity);
  await Promise.race([Promise.allSettled(moving.map((a) => a.finished)), new Promise((r) => setTimeout(r, 1500))]);

  const pen = document.createElement("canvas").getContext("2d");
  const box = (r) => ({ l: r.left, t: r.top, r: r.right, b: r.bottom });
  const join = (boxes) => ({
    l: Math.min(...boxes.map((b) => b.l)),
    t: Math.min(...boxes.map((b) => b.t)),
    r: Math.max(...boxes.map((b) => b.r)),
    b: Math.max(...boxes.map((b) => b.b)),
  });
  const touches = (a, b) => a.l < b.r && a.r > b.l && a.t < b.b && a.b > b.t;
  const within = (a, b) => ({
    l: Math.max(a.l, b.l),
    t: Math.max(a.t, b.t),
    r: Math.min(a.r, b.r),
    b: Math.min(a.b, b.b),
  });
  const clear = (c) => c === "transparent" || /[,/]\s*0\)$/.test(c);
  const MEDIA = new Set(["svg", "img", "input", "textarea", "select", "canvas", "video", "iframe", "hr"]);
  const RAW = new Set(["pre", "textarea", "select"]);
  const OVERLAY_ROLE = new Set(["menu", "listbox", "tooltip", "dialog", "alertdialog"]);
  const NON_CIRCLE_ROLE = new Set(["switch", "progressbar", "slider", "separator", "scrollbar"]);
  let nextLayer = 0;

  /** A run of text: its box, its first line with the baseline, and visible line rects for overlap/squeeze checks. */
  function textNode(node, style, layer, view, raw) {
    const range = document.createRange();
    range.selectNodeContents(node);
    const allLines = [...range.getClientRects()].filter((r) => r.width > 0.5 && r.height > 0.5).map(box);
    if (allLines.length === 0) return null;
    pen.font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
    const first = allLines[0];
    const clean = node.textContent.trim().replace(/\s+/g, " ");
    // Visible lines clipped to scroll/overflow ancestors; skipped in code/terminal blocks and invisible text layers.
    const lines =
      raw || clear(style.color)
        ? []
        : allLines
            .map((r) => (view ? within(r, view) : r))
            .filter((r) => r.r - r.l > 1 && r.b - r.t > 1);
    return {
      name: `"${clean.slice(0, 40)}"`,
      kind: "text",
      box: join(allLines),
      line: { t: first.t, b: first.b, base: first.t + pen.measureText("x").fontBoundingBoxAscent },
      lines,
      chars: clean.length,
      layer,
      children: [],
    };
  }

  /** `clips` are the boxes that cut this element off, `frame` the nearest visible box around it, `inSlider`
   * whether something around it scrolls sideways, `layer` isolates floating overlays from page text, `view`
   * clips text lines to enclosing overflow/scroll boxes, and `raw` skips code/terminal/input regions. */
  function read(el, clips, frame, inSlider, layer, view, raw) {
    if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return null;
    const style = getComputedStyle(el);
    const rect = box(el.getBoundingClientRect());
    const tag = el.tagName.toLowerCase();
    // Text for screen readers only.
    if (style.position === "absolute" && rect.r - rect.l <= 1.5 && rect.b - rect.t <= 1.5) return null;
    const floating = style.position === "absolute" || style.position === "fixed";
    const sides = ["Top", "Right", "Bottom", "Left"];
    const bordered = sides.every((s) => parseFloat(style[`border${s}Width`]) > 0 && !clear(style[`border${s}Color`]));
    const painted = MEDIA.has(tag) || bordered || !clear(style.backgroundColor) || style.backgroundImage !== "none";
    const media = MEDIA.has(tag);
    const role = el.getAttribute("role") ?? "";
    const hides = (v) => v === "hidden" || v === "clip";
    const scrolls = (v) => v === "auto" || v === "scroll";
    // Floating overlays (fixed/sticky, z-indexed absolutes, menus/dialogs) sit in their own layer so
    // they don't false-alarm as overlapping the page text behind them.
    const startsLayer =
      style.position === "fixed" ||
      style.position === "sticky" ||
      OVERLAY_ROLE.has(role) ||
      (style.position === "absolute" && style.zIndex !== "auto");
    const nextL = startsLayer ? ++nextLayer : layer;
    const baseView = style.position === "fixed" ? null : view;
    const clipsView = hides(style.overflowX) || hides(style.overflowY) || scrolls(style.overflowX) || scrolls(style.overflowY);
    const nextView = clipsView ? (baseView ? within(baseView, rect) : rect) : baseView;
    const nextRaw = raw || RAW.has(tag) || el.classList.contains("xterm") || el.classList.contains("cm-editor");
    // What scrolls can be brought into view, so an outer edge no longer cuts it off in that direction.
    const inner = (floating ? [] : clips).map((c) => ({
      ...c,
      x: c.x && !scrolls(style.overflowX),
      y: c.y && !scrolls(style.overflowY),
    }));
    if (hides(style.overflowX) || hides(style.overflowY)) {
      inner.push({
        box: rect,
        hides: true,
        lines: style.webkitLineClamp !== "none",
        dots: (hides(style.overflowX) && style.textOverflow === "ellipsis") || style.webkitLineClamp !== "none",
        x: hides(style.overflowX) && style.textOverflow !== "ellipsis",
        y: hides(style.overflowY) && style.webkitLineClamp === "none",
      });
    }
    const around =
      painted && !media ? { box: rect, scrolls: scrolls(style.overflowX) || hides(style.overflowX) } : frame;
    const slides = scrolls(style.overflowX) || (inSlider && !floating);
    const children = [];
    if (!media) {
      for (const c of el.childNodes) {
        const n =
          c.nodeType === 3 && c.textContent.trim()
            ? textNode(c, style, nextL, nextView, nextRaw)
            : c.nodeType === 1
              ? read(c, inner, around, slides, nextL, nextView, nextRaw)
              : null;
        if (!n) continue;
        if (n.kind === "text") {
          // Text that is shortened with "…" on the way out never reaches the edges further out.
          const dots = inner.findLastIndex((k) => k.dots);
          n.cut = inner
            .map((k, i) => (i < dots ? { ...k, x: false, y: k.y && !inner[dots].lines } : k))
            .filter((k, i) => i !== dots && (k.x || k.y));
          n.full = n.box;
          n.slides = slides || dots >= 0;
          // Only the part that shows is compared with its neighbours: text shortened with "…" ends there.
          // Text that lies outside altogether doesn't show at all.
          if (inner.some((k) => k.hides && !touches(n.box, k.box))) continue;
          for (const k of inner) if (k.hides) n.box = within(n.box, k.box);
          n.frame = around && !around.scrolls ? around.box : null;
        }
        children.push(n);
      }
    }
    if (!painted && children.length === 0) return null;
    const label =
      el.getAttribute("aria-label") ||
      (el.textContent ?? "").trim().replace(/\s+/g, " ").slice(0, 40) ||
      el.querySelector("img[alt]")?.alt;
    const flow = children.filter((c) => !c.floating);
    const row = /flex$/.test(style.display) && !style.flexDirection.startsWith("column");
    // Truncated with "…": note how many px were cut off and whether an explicit max-width cap was set.
    const trunc =
      !media && style.textOverflow === "ellipsis" && hides(style.overflowX) && el.scrollWidth > el.clientWidth + 1
        ? {
            cut: Math.round(el.scrollWidth - el.clientWidth),
            capped: style.maxWidth !== "none" && style.maxWidth !== "100%",
          }
        : null;
    // Fully rounded leaf/icon box that may have been squashed into an oval (skips switches, bars, text pills).
    const w = rect.r - rect.l;
    const h = rect.b - rect.t;
    const corners = ["TopLeft", "TopRight", "BottomRight", "BottomLeft"];
    const rounded =
      painted &&
      !media &&
      w >= 3 &&
      h >= 3 &&
      !NON_CIRCLE_ROLE.has(role) &&
      tag !== "progress" &&
      children.every((c) => c.kind === "media") &&
      children.length <= 1 &&
      corners.every((c) => parseFloat(style[`border${c}Radius`]) >= Math.min(w, h) / 2 - 0.5);
    return {
      name: label ? `${tag} "${label.slice(0, 40)}"` : tag,
      cls: (el.getAttribute("class") ?? "").slice(0, 90),
      kind: media ? "media" : painted ? "box" : "group",
      like: tag + (el.getAttribute("class") ?? ""),
      layout: row ? "row" : /grid$/.test(style.display) ? "grid" : /^inline/.test(style.display) ? "inline" : "column",
      // Negative margins are how things are made to overlap on purpose.
      pulled: sides.some((s) => parseFloat(style[`margin${s}`]) < 0),
      floating,
      // A thick line along one side, such as under a tab, doesn't move the middle of what is inside.
      trim: painted && !media ? [parseFloat(style.borderTopWidth), parseFloat(style.borderBottomWidth)] : [0, 0],
      end: /right|end/.test(style.textAlign) || /end/.test(style.alignItems),
      padR: parseFloat(style.paddingRight) || 0,
      centered: /center/.test(style.justifyContent),
      trunc,
      circle: rounded ? { w, h, shrink: style.flexShrink !== "0", pill: tag === "button" || tag === "a" } : null,
      rect,
      box: painted || flow.length === 0 ? rect : join(flow.map((c) => c.box)),
      children,
    };
  }

  const tree = read(root, [], null, false, 0, null, false);
  return tree ? { tree, width: innerWidth, height: innerHeight } : { error: "Nothing is visible there." };
}

const mid = (b) => (b.t + b.b) / 2;
const px = (n) => `${Math.round(Math.abs(n) * 10) / 10} px`;
const overlap = (a, b, from, to) => Math.min(a[to], b[to]) - Math.max(a[from], b[from]);

/** The first line a node shows: what the eye compares with its neighbour in a row. */
function firstLine(n) {
  if (n.kind === "text") return n.line;
  const flow = n.children.filter((c) => !c.floating);
  if (n.kind !== "group" || flow.length === 0)
    return { t: n.box.t + (n.trim?.[0] ?? 0), b: n.box.b - (n.trim?.[1] ?? 0) };
  if (n.layout === "column") return firstLine(flow[0]);
  const lines = inLines(flow)[0].map(firstLine);
  // Where most of the row sits: one crooked icon is reported in its own row, not again further out.
  const centre = usual(lines.map(mid));
  const level = lines.filter((l) => Math.abs(mid(l) - centre) <= 0.5);
  const tallest = level.reduce((a, b) => (b.b - b.t > a.b - a.t ? b : a));
  return lines.length === 1 ? lines[0] : { t: tallest.t, b: tallest.b };
}

/** Splits a row's children into the lines they wrapped onto. */
function inLines(nodes) {
  const lines = [];
  for (const n of nodes) {
    const last = lines[lines.length - 1];
    const prev = last?.[last.length - 1];
    const wrapped = prev && n.box.l < prev.box.r - 1 && overlap(prev.box, n.box, "t", "b") < (n.box.b - n.box.t) / 2;
    if (!last || wrapped) lines.push([n]);
    else last.push(n);
  }
  return lines;
}

/** The right edge a row reaches with its last thing, when there is space before that. Null for text, which
 * ends wherever it ends, and for boxes, which are often wider than the rows around them. */
function rightEnd(n) {
  if (n.kind !== "group") return null;
  const flow = n.children.filter((c) => !c.floating);
  if (n.layout === "row") {
    const [last, before] = [flow[flow.length - 1], flow[flow.length - 2]];
    const pushed = before && last.box.l - before.box.r >= 16 && Math.abs((last.rect ?? last.box).r - n.rect.r) <= 12;
    return pushed ? { r: last.box.r, n: last } : null;
  }
  if (n.layout !== "column") return null;
  return flow.map(rightEnd).reduce((a, b) => (!a || (b && b.r > a.r) ? b : a), null);
}

const hasText = (n) => n.kind === "text" || n.children.some(hasText);

/** What a node starts with on the left: an icon and a word never quite share an edge. */
function starts(n) {
  const flow = n.children.filter((c) => !c.floating);
  if (n.kind !== "group" || flow.length === 0) return n.kind;
  return starts(flow.reduce((a, b) => (b.box.l < a.box.l ? b : a)));
}

/** The value most of `values` share (within half a pixel); the first one wins a tie. */
function usual(values) {
  const votes = values.map((v) => values.filter((w) => Math.abs(v - w) <= 0.5).length);
  return values[votes.indexOf(Math.max(...votes))];
}

/**
 * Judges what `collect` read and returns findings, worst first. Each has a `level`: "off" for a likely
 * mistake, "check" for something that may be meant. The same finding on repeated rows is counted once.
 */
export function findMisaligned({ tree, width }) {
  const found = new Map();
  const add = (level, rule, text, node, parent) => {
    const where = parent?.cls || node.cls || "";
    const key = [level, rule, where, text.replace(/"[^"]*"|[\d.]+ px/g, "")].join("|");
    const same = found.get(key);
    if (same) same.times++;
    else {
      const at = { x: Math.round((node.box.l + node.box.r) / 2), y: Math.round(mid(node.box)) };
      found.set(key, { level, rule, text, at, where, times: 1 });
    }
  };

  /** Things on one line share a centre, or a baseline when both are text. */
  function row(line, parent) {
    if (line.length < 2) return;
    const lines = line.map(firstLine);
    const centre = usual(lines.map(mid));
    const ref = lines.findIndex((l) => Math.abs(mid(l) - centre) <= 0.5);
    line.forEach((n, i) => {
      const d = mid(lines[i]) - mid(lines[ref]);
      if (i === ref || Math.abs(d) < MIN || Math.abs(d) > ROW_MAX) return;
      // Boxes standing on one line, such as the bars of a chart.
      const boxes = !hasText(n) && !hasText(line[ref]);
      if (boxes && Math.abs(n.box.b - line[ref].box.b) < MIN) return;
      const [a, b] = [lines[i].base, lines[ref].base];
      if (a !== undefined && b !== undefined && Math.abs(a - b) < MIN) return;
      // A round icon at the top of a few lines of text is a usual layout.
      const tall = [n, line[ref]].some(
        (m, k) => m.box.b - m.box.t > 1.5 * (lines[k ? ref : i].b - lines[k ? ref : i].t),
      );
      const level = tall && Math.abs(n.box.t - line[ref].box.t) <= 2 ? "check" : "off";
      add(level, "row", `${n.name} sits ${px(d)} ${d > 0 ? "lower" : "higher"} than ${line[ref].name}`, n, parent);
    });
    for (let i = 1; i < line.length; i++) {
      const [a, b] = [line[i - 1], line[i]];
      if (a.pulled || b.pulled) continue;
      const over = overlap(a.box, b.box, "l", "r");
      if (over > 1 && overlap(a.box, b.box, "t", "b") > 2) {
        add("off", "overlap", `${b.name} overlaps ${a.name} by ${px(over)}`, b, parent);
      }
    }
  }

  /** Things under each other share a left edge, a right edge or a centre line. */
  function edges(nodes, parent) {
    if (nodes.length < 2) return;
    const left = usual(nodes.map((n) => n.box.l));
    const ref = nodes.find((n) => Math.abs(n.box.l - left) <= 0.5);
    for (const n of nodes) {
      const d = n.box.l - ref.box.l;
      if (n === ref || Math.abs(d) < MIN || Math.abs(d) > CHECK) continue;
      if ((parent.end || n.end) && Math.abs(n.box.r - ref.box.r) < MIN) continue;
      if (Math.abs(n.box.l + n.box.r - ref.box.l - ref.box.r) / 2 < MIN) continue;
      const level = Math.abs(d) <= OFF && starts(n) === starts(ref) ? "off" : "check";
      add(level, "edge", `${n.name} starts ${px(d)} ${d > 0 ? "right" : "left"} of ${ref.name}`, n, parent);
    }
  }

  /** What is pushed to the right in rows under each other ends at the same edge. */
  function ends(nodes, parent) {
    const at = nodes.map(rightEnd);
    const known = at.filter((e) => e !== null).map((e) => e.r);
    if (known.length < 2) return;
    const edge = usual(known);
    const ref = at.findIndex((e) => e !== null && Math.abs(e.r - edge) <= 0.5);
    at.forEach((e, i) => {
      if (e === null || i === ref) return;
      const d = e.r - at[ref].r;
      if (Math.abs(d) < MIN || Math.abs(d) > CHECK) return;
      add("check", "end", `${e.n.name} ends ${px(d)} ${d > 0 ? "right" : "left"} of ${at[ref].n.name}`, e.n, parent);
    });
  }

  /** Three or more of the same thing keep the same distance. */
  function gaps(all, parent, from, to) {
    const run = [];
    for (const n of [...all, null]) {
      if (n?.rect && (run.length === 0 || n.like === run[0].like)) run.push(n);
      else {
        gapsOf(run, parent, from, to);
        run.splice(0, run.length, ...(n?.rect ? [n] : []));
      }
    }
  }

  function gapsOf(nodes, parent, from, to) {
    if (nodes.length < 3) return;
    const all = nodes.slice(1).map((n, i) => n.rect[from] - nodes[i].rect[to]);
    const normal = usual(all);
    all.forEach((g, i) => {
      if (Math.abs(g - normal) < MIN) return;
      const level = Math.abs(g - normal) <= OFF ? "off" : "check";
      add(
        level,
        "gap",
        `${nodes[i + 1].name} comes after ${px(g)}, the others after ${px(normal)}`,
        nodes[i + 1],
        parent,
      );
    });
  }

  const layers = new Map();

  /** Groups text client rects into distinct visual lines and measures the widest one. */
  function visualLines(rects) {
    const rows = [];
    for (const r of rects) {
      const hit = rows.find((g) => Math.abs(g.t - r.t) <= 4);
      if (hit) hit.w += r.r - r.l;
      else rows.push({ t: r.t, w: r.r - r.l });
    }
    return { count: rows.length, maxW: rows.reduce((m, g) => Math.max(m, g.w), 0) };
  }

  /** Text squeezed to 1-2 words per line because a sibling in its flex row took most of the space. */
  function squeezed(n, ancestors) {
    if (!n.lines?.length || !n.chars) return;
    const { count, maxW } = visualLines(n.lines);
    if (count < 3 || n.chars / count >= 14 || maxW >= 140) return;
    // Walk up to the nearest flex row without crossing out of a standalone painted box (such as a sidebar or card).
    let branch = n;
    for (let i = ancestors.length - 1; i >= 0; i--) {
      const anc = ancestors[i];
      if (anc.layout === "row") {
        const flow = anc.children.filter((c) => !c.floating);
        const line = inLines(flow).find((l) => l.includes(branch));
        const rowW = anc.rect.r - anc.rect.l;
        if (line && line.length >= 2 && rowW >= Math.max(220, maxW * 2.1)) {
          const level = n.chars / count < 11 || count >= 4 ? "off" : "check";
          add(level, "squeeze", `${n.name} is squeezed into ${count} lines (${Math.round(maxW)} px wide)`, n, anc);
        }
        return;
      }
      if (anc.kind === "box") return;
      branch = anc;
    }
  }

  /** Truncated text with empty room beside it on the same flex row (skips explicit max-width caps). */
  function truncated(n, ancestors) {
    if (!n.trunc || n.trunc.capped || n.trunc.cut <= 2) return;
    let branch = n;
    for (let i = ancestors.length - 1; i >= 0; i--) {
      const anc = ancestors[i];
      if (anc.layout === "row") {
        if (anc.centered) return;
        const flow = anc.children.filter((c) => !c.floating);
        const line = inLines(flow).find((l) => l.includes(branch));
        if (!line) return;
        const rightOf = (m) => (m.rect ?? m.box).r;
        const innerRight = anc.rect.r - (anc.padR ?? 0);
        const freeEnd = innerRight - Math.max(...line.map(rightOf));
        const idx = line.indexOf(branch);
        const gapNext = idx >= 0 && idx < line.length - 1 ? (line[idx + 1].rect ?? line[idx + 1].box).l - rightOf(branch) - 16 : 0;
        const insideBranch = branch !== n ? rightOf(branch) - rightOf(n) - 16 : 0;
        const room = Math.max(freeEnd, gapNext, insideBranch);
        if (room > TRUNC_CHECK) {
          const level = room >= TRUNC_OFF && n.trunc.cut >= 6 ? "off" : "check";
          add(level, "trunc", `${n.name} is cut off with ${Math.round(room)} px free beside it`, n, anc);
        }
        return;
      }
      if (anc.kind === "box" || anc.layout === "grid") return;
      branch = anc;
    }
  }

  /** A fully rounded dot/swatch/icon circle squashed into an oval. */
  function oval(n, parent) {
    const c = n.circle;
    if (!c) return;
    const { w, h, shrink, pill } = c;
    // Horizontal squash (taller than wide) is never an intentional pill; vertical squash checks flex columns
    // and excludes thin bars (h < 7), wide pills (w/h >= 1.75) and interactive pill buttons/links.
    const taller = w >= 3 && h <= 64 && w < h - 1;
    const widerSquashed =
      !pill && parent?.layout === "column" && shrink && h >= 7 && w <= 48 && h < w - 1 && w / h < 1.75;
    if (taller || widerSquashed) {
      add("off", "oval", `${n.name} is squashed to ${Math.round(w)}x${Math.round(h)} px`, n, parent);
    }
  }

  function text(n, parent, ancestors) {
    const b = n.full ?? n.box;
    for (const c of n.cut ?? []) {
      const shown = overlap(b, c.box, "l", "r") > 1 && overlap(b, c.box, "t", "b") > 1;
      if (!shown) return; // Scrolled or folded away as a whole.
      const x = c.x ? Math.max(b.r - c.box.r, c.box.l - b.l) : 0;
      const y = c.y ? Math.max(b.b - c.box.b, c.box.t - b.t) : 0;
      // A line box is taller than its letters, so a few pixels of height cut nothing anyone can see.
      if (x > 1 || y > (n.line.b - n.line.t) / 4)
        return add("off", "cut", `${n.name} is cut off by ${px(Math.max(x, y))}`, n, parent);
    }
    const f = n.frame;
    // The part that shows: text shortened with "…" ends before the edge.
    const out = f ? Math.max(n.box.r - f.r, f.l - n.box.l) : 0;
    if (out > 1) {
      add("off", "spill", `${n.name} sticks out of its box by ${px(out)}`, n, parent);
    } else if (!n.slides && !n.cut?.some((c) => c.x) && b.l < width && b.r > width + 1) {
      add("off", "cut", `${n.name} runs ${px(b.r - width)} past the window`, n, parent);
    }
    squeezed(n, ancestors);
    if (n.lines?.length && !parent?.pulled) {
      const l = n.layer ?? 0;
      if (!layers.has(l)) layers.set(l, []);
      layers.get(l).push({ n, parent });
    }
  }

  /** Text printed on top of other text in the same layer (overlays sit in separate layers). */
  function textOverlaps() {
    for (const entries of layers.values()) {
      const sorted = entries
        .map((e) => ({
          ...e,
          top: Math.min(...e.n.lines.map((l) => l.t)),
          bot: Math.max(...e.n.lines.map((l) => l.b)),
        }))
        .sort((a, b) => a.top - b.top);
      for (let i = 0; i < sorted.length; i++) {
        const a = sorted[i];
        for (let j = i + 1; j < sorted.length; j++) {
          const b = sorted[j];
          if (b.top >= a.bot - 5) break;
          const hit = a.n.lines.some((p) =>
            b.n.lines.some((q) => overlap(p, q, "l", "r") > 2 && overlap(p, q, "t", "b") > 5),
          );
          if (hit) add("off", "overlap", `${b.n.name} overlaps ${a.n.name}`, b.n, b.parent);
        }
      }
    }
  }

  (function walk(n, parent, ancestors) {
    if (n.kind === "text") return text(n, parent, ancestors);
    oval(n, parent);
    truncated(n, ancestors);
    const flow = n.children.filter((c) => !c.floating);
    if (n.layout === "row") {
      const lines = inLines(flow);
      lines.forEach((l) => row(l, n));
      edges(
        lines.map((l) => l[0]),
        n,
      );
      if (lines.length === 1) gaps(flow, n, "l", "r");
    } else if (n.layout === "column" && flow.every((c) => c.kind !== "text" && c.layout !== "inline")) {
      edges(flow, n);
      ends(flow, n);
      gaps(flow, n, "t", "b");
    }
    const nextAnc = [...ancestors, n];
    n.children.forEach((c) => walk(c, n, nextAnc));
  })(tree, null, []);

  textOverlaps();

  return [...found.values()].sort((a, b) => (a.level === b.level ? 0 : a.level === "off" ? -1 : 1));
}

/** The findings as lines for the terminal, after what was looked at: an empty result for the wrong part
 * of the page must not read as a pass. */
export function report({ tree }, findings) {
  const size = (n) => 1 + n.children.reduce((sum, c) => sum + size(c), 0);
  const { l, t, r, b } = tree.box;
  const looked = `Looked at ${tree.name}: ${size(tree)} things between ${[l, t, r, b].map(Math.round).join(",")}.`;
  if (findings.length === 0) return `${looked}\nNothing out of line. Still open a screenshot and look.`;
  const count = (l) => findings.filter((f) => f.level === l).length;
  return [
    looked,
    ...findings.map(
      (f) =>
        `${f.level.toUpperCase().padEnd(5)} ${f.rule.padEnd(7)} ${f.text}${f.times > 1 ? ` (${f.times} times)` : ""}` +
        `  at ${f.at.x},${f.at.y}${f.where ? `  in .${f.where}` : ""}`,
    ),
    `${count("off")} off, ${count("check")} to check. Fix or explain each "off"; a "check" may be meant.`,
  ].join("\n");
}
