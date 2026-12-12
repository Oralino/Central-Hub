// Dev-mock samples for the document artifacts (T-069): a Markdown guide that the "agent"
// edits a moment after it opens, and a Word file, a PDF and a deck. Word and PDF bytes are
// fetched from /__samples/ (served by the screenshot script), so no binary sits in the repo.
import type { Deck } from "./api";
import { notifyFilesChanged } from "./store";

const pause = <T>(v: T, ms = 90) => new Promise<T>((r) => setTimeout(() => r(v), ms));

const GUIDE = `# Authentication guide

This guide explains how clients sign in to the invoice API and keep their session alive.

## Access tokens

Every request carries a short-lived access token in the \`Authorization\` header. Access tokens expire after 60 minutes, after which the client must refresh them.

## Refresh tokens

Refresh tokens last 30 days. A client exchanges one at \`POST /auth/refresh\` for a new access token and a new refresh token; the old refresh token stops working at once.

| Token | Lifetime | Stored in |
| --- | --- | --- |
| Access | 60 min | memory |
| Refresh | 30 days | secure storage |

## Errors

A request with an expired token gets \`401 Unauthorized\` with the code \`token_expired\`.
`;

const GUIDE_EDITED = GUIDE.replace("Access tokens expire after 60 minutes", "Access tokens expire after 15 minutes")
  .replace("| Access | 60 min | memory |", "| Access | 15 min | memory |")
  .replace(
    "## Errors\n",
    "## Rotation\n\nWhen a refresh token is used twice, the server treats it as stolen: it revokes the whole token family and the user must sign in again.\n\n## Errors\n",
  );

// Design samples (T-070): a token file, a logo the agent recolours, and a canvas of screens.
const TOKENS = {
  color: {
    $type: "color",
    primary: {
      $value: { light: "#4f46e5", dark: "#818cf8" },
      $description: "Buttons and links. One primary action per screen.",
    },
    "primary-tint": { $value: { light: "#eef2ff", dark: "#1e1b4b" } },
    "on-primary": { $value: { light: "#ffffff", dark: "#0b0b12" } },
    surface: { $value: { light: "#ffffff", dark: "#111113" }, $description: "Cards and the page." },
    "surface-sunk": { $value: { light: "#f4f4f5", dark: "#0a0a0b" } },
    border: { $value: { light: "#e4e4e7", dark: "#27272a" } },
    text: { $value: { light: "#18181b", dark: "#fafafa" } },
    "text-muted": {
      $value: { light: "#71717a", dark: "#a1a1aa" },
      $description: "Secondary text. Not for body copy on surface-sunk.",
    },
    success: { $value: { light: "#059669", dark: "#34d399" } },
    danger: { $value: { light: "#e11d48", dark: "#fb7185" } },
    link: { $value: "{color.primary}" },
  },
  font: {
    sans: { $value: "Inter, 'Segoe UI', sans-serif", $type: "fontFamily" },
    mono: { $value: "'JetBrains Mono', Consolas, monospace", $type: "fontFamily" },
  },
  "font-size": {
    display: { $value: "40px" },
    title: { $value: "24px" },
    body: { $value: "15px" },
    caption: { $value: "12px" },
  },
  space: {
    "1": { $value: "4px" },
    "2": { $value: "8px" },
    "3": { $value: "12px" },
    "4": { $value: "16px" },
    "6": { $value: "24px" },
    "8": { $value: "32px" },
  },
  radius: { sm: { $value: "6px" }, md: { $value: "10px" }, lg: { $value: "16px" }, full: { $value: "999px" } },
  shadow: { card: { $value: "0 1px 3px rgba(0,0,0,0.12)" }, overlay: { $value: "0 12px 32px rgba(0,0,0,0.18)" } },
};
const TOKENS_TEXT = JSON.stringify(TOKENS, null, 2) + "\n";
const TOKENS_EDITED = TOKENS_TEXT.replace('"light": "#4f46e5"', '"light": "#4338ca"').replace(
  '"md": {\n      "$value": "10px"',
  '"md": {\n      "$value": "12px"',
);

const LOGO = (fill: string, dot: string) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">
  <rect x="32" y="32" width="448" height="448" rx="112" fill="${fill}"/>
  <rect x="136" y="150" width="200" height="36" rx="18" fill="#ffffff"/>
  <rect x="136" y="238" width="200" height="36" rx="18" fill="#ffffff"/>
  <rect x="136" y="326" width="120" height="36" rx="18" fill="#ffffff"/>
  ${dot ? `<circle cx="350" cy="350" r="56" fill="${dot}"/>` : ""}
</svg>
`;

const screen = (body: string) => `<style>
  body { font-family: 'Segoe UI', system-ui, sans-serif; padding: 28px 22px; color: #18181b; display: flex; flex-direction: column; gap: 14px; height: 100%; box-sizing: border-box; }
  h1 { font-size: 22px; margin: 0; } p { margin: 0; color: #71717a; }
  label { font-size: 12px; color: #52525b; display: flex; flex-direction: column; gap: 6px; }
  .in { border: 1px solid #e4e4e7; border-radius: 10px; height: 38px; }
  .btn { background: #4f46e5; color: #fff; border-radius: 10px; text-align: center; padding: 11px; font-weight: 600; }
  .card { border: 1px solid #e4e4e7; border-radius: 12px; padding: 14px; }
  .sp { flex: 1; }
</style>${body}`;

const CANVAS = {
  name: "Onboarding screens",
  frames: [
    { name: "Welcome", file: "screens/welcome.html", width: 360, height: 640 },
    { name: "Your business", file: "screens/business.html", width: 360, height: 640 },
    { name: "First invoice", file: "screens/first-invoice.html", width: 360, height: 640 },
  ],
  flows: [
    ["Welcome", "Your business"],
    ["Your business", "First invoice"],
  ],
};

const BUSINESS = screen(
  `<h1>Your business</h1><label>Business name<div class="in"></div></label><label>Country<div class="in"></div></label><label>Currency<div class="in"></div></label><div class="sp"></div><div class="btn">Continue</div>`,
);

export const DOC_FILES: Record<string, string> = {
  "docs/auth-guide.md": GUIDE,
  "design/brand.tokens.json": TOKENS_TEXT,
  "design/logo.svg": LOGO("#6366f1", ""),
  "design/onboarding.canvas.json": JSON.stringify(CANVAS, null, 2) + "\n",
  "design/screens/welcome.html": screen(
    `<div class="sp"></div><h1 style="text-align:center;font-size:26px">Get paid faster</h1><p style="text-align:center">Send invoices in a minute and see who owes what.</p><div class="sp"></div><div class="btn">Get started</div><p style="text-align:center;font-size:13px">I have an account</p>`,
  ),
  "design/screens/business.html": BUSINESS,
  "design/screens/first-invoice.html": screen(
    `<h1>First invoice</h1><div class="card"><p style="font-size:12px">Client</p><div>Acme Corp</div><div style="font-size:28px;font-weight:700;margin-top:10px">$4,200</div></div><div style="height:10px;background:#f4f4f5;border-radius:5px;width:60%"></div><div class="sp"></div><div class="btn">Send</div>`,
  ),
};
export const DOC_BINARY = ["docs/contract.docx", "docs/contract.pdf", "docs/q4-review.pptx", "design/hero.png"];

/** Agent edits that land a moment after each sample opens, so versions and changes show. */
const EDITS: Record<string, string> = {
  "docs/auth-guide.md": GUIDE_EDITED,
  "design/logo.svg": LOGO("#4f46e5", "#34d399"),
  "design/brand.tokens.json": TOKENS_EDITED,
  "design/screens/business.html": BUSINESS.replace(
    '<label>Currency<div class="in"></div></label>',
    '<label>Currency<div class="in" style="padding:10px;box-sizing:border-box">USD, from your country</div></label>',
  ),
};
const edited = new Set<string>();

/** The first read of a sample schedules the agent's edit. */
export function onDocRead(root: string, path: string, work: Record<string, string>) {
  // Opening the canvas edits one of its screens.
  const target = path === "design/onboarding.canvas.json" ? "design/screens/business.html" : path;
  if (!(target in EDITS) || edited.has(target)) return;
  edited.add(target);
  setTimeout(() => {
    work[target] = EDITS[target];
    notifyFilesChanged(root, [target], "agent");
  }, 1500);
}

export const readBytes = async (_root: string, path: string): Promise<ArrayBuffer> => {
  const r = await fetch(`/__samples/${path.split("/").pop()}`);
  if (!r.ok) throw new Error(`${path} isn't in the dev samples.`);
  return r.arrayBuffer();
};

const E = 12700; // EMU per point
const t = (text: string, size: number | null = null, bold = false, color: string | null = null) => ({
  text,
  size,
  bold,
  italic: false,
  color,
});
const p = (runs: ReturnType<typeof t>[], level = 0, bullet = false, align: string | null = null) => ({
  level,
  align,
  bullet,
  runs,
});

const DECK: Deck = {
  width: 12_192_000,
  height: 6_858_000,
  textColor: "#1f2328",
  size: 1_840_000,
  slides: [
    {
      index: 0,
      title: "Q4 review",
      background: "#0f1b2d",
      hidden: false,
      notes: "Welcome everyone. Keep this under a minute: the numbers are on the next slides.",
      shapes: [
        {
          kind: "text",
          x: 80 * E,
          y: 190 * E,
          w: 800 * E,
          h: 90 * E,
          fill: null,
          placeholder: "ctrTitle",
          anchor: "b",
          paragraphs: [p([t("Q4 review", null, false, "#ffffff")])],
        },
        {
          kind: "text",
          x: 80 * E,
          y: 290 * E,
          w: 800 * E,
          h: 50 * E,
          fill: null,
          placeholder: "subTitle",
          anchor: null,
          paragraphs: [p([t("Invoices, payments and what comes next", null, false, "#9fb3c8")])],
        },
      ],
    },
    {
      index: 1,
      title: "Where we are",
      background: "#ffffff",
      hidden: false,
      notes:
        "Payment time dropped mostly because of the reminders feature. Mention the two large clients that still pay late.",
      shapes: [
        {
          kind: "text",
          x: 50 * E,
          y: 30 * E,
          w: 860 * E,
          h: 70 * E,
          fill: null,
          placeholder: "title",
          anchor: "b",
          paragraphs: [p([t("Where we are")])],
        },
        {
          kind: "text",
          x: 50 * E,
          y: 120 * E,
          w: 470 * E,
          h: 380 * E,
          fill: null,
          placeholder: "body",
          anchor: null,
          paragraphs: [
            p([t("Invoices sent: "), t("1,284", null, true)], 0, true),
            p([t("Average time to payment: "), t("18 days", null, true), t(" (was 26)")], 0, true),
            p([t("Late payments down 31%")], 0, true),
            p([t("Reminders cut the follow-up emails in half")], 1, true),
            p([t("Two clients still pay after 60 days")], 0, true),
          ],
        },
        { kind: "picture", x: 560 * E, y: 130 * E, w: 350 * E, h: 260 * E, media: "ppt/media/chart.svg" },
      ],
    },
    {
      index: 2,
      title: "Revenue by month",
      background: "#ffffff",
      hidden: false,
      notes: "",
      shapes: [
        {
          kind: "text",
          x: 50 * E,
          y: 30 * E,
          w: 860 * E,
          h: 70 * E,
          fill: null,
          placeholder: "title",
          anchor: "b",
          paragraphs: [p([t("Revenue by month")])],
        },
        {
          kind: "table",
          x: 50 * E,
          y: 130 * E,
          w: 860 * E,
          h: 200 * E,
          rows: [
            ["Month", "Invoiced", "Paid", "Outstanding"],
            ["October", "$412,300", "$388,950", "$23,350"],
            ["November", "$436,800", "$401,120", "$35,680"],
            ["December", "$451,900", "$362,000", "$89,900"],
          ],
        },
        { kind: "other", x: 50 * E, y: 360 * E, w: 860 * E, h: 140 * E, label: "Chart" },
      ],
    },
    {
      index: 3,
      title: "Next quarter",
      background: "#ffffff",
      hidden: false,
      notes: "Ask for a decision on the payment links before the end of the meeting.",
      shapes: [
        {
          kind: "text",
          x: 50 * E,
          y: 30 * E,
          w: 860 * E,
          h: 70 * E,
          fill: null,
          placeholder: "title",
          anchor: "b",
          paragraphs: [p([t("Next quarter")])],
        },
        {
          kind: "text",
          x: 50 * E,
          y: 120 * E,
          w: 860 * E,
          h: 300 * E,
          fill: null,
          placeholder: "body",
          anchor: null,
          paragraphs: [
            p([t("Payment links in every invoice email")], 0, true),
            p([t("Automatic late fees, opt-in per client")], 0, true),
            p([t("Monthly statement PDF")], 0, true),
          ],
        },
        {
          kind: "text",
          x: 50 * E,
          y: 440 * E,
          w: 860 * E,
          h: 60 * E,
          fill: "#eef4ff",
          placeholder: null,
          anchor: "ctr",
          paragraphs: [p([t("Decision needed: payment provider by Jan 15", 18, true, "#1d4ed8")], 0, false, "ctr")],
        },
      ],
    },
    {
      index: 4,
      title: "Appendix",
      background: "#ffffff",
      hidden: true,
      notes: "",
      shapes: [
        {
          kind: "text",
          x: 50 * E,
          y: 30 * E,
          w: 860 * E,
          h: 70 * E,
          fill: null,
          placeholder: "title",
          anchor: "b",
          paragraphs: [p([t("Appendix")])],
        },
      ],
    },
  ],
};

export const readDeck = () => pause(DECK, 150);

const CHART = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 350 260"><rect width="350" height="260" fill="#f6f8fa"/><g fill="#2f6feb">${[
  120, 150, 110, 170, 190, 210,
]
  .map((h, i) => `<rect x="${30 + i * 52}" y="${230 - h}" width="34" height="${h}" rx="3"/>`)
  .join(
    "",
  )}</g><text x="20" y="28" font-family="sans-serif" font-size="15" fill="#1f2328">Paid on time, by month</text></svg>`;

export const pptxMedia = () => pause(new TextEncoder().encode(CHART).buffer as ArrayBuffer);
