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

export const DOC_FILES: Record<string, string> = { "docs/auth-guide.md": GUIDE };
export const DOC_BINARY = ["docs/contract.docx", "docs/contract.pdf", "docs/q4-review.pptx"];

let edited = false;
/** The first read of the guide schedules the agent's edit, so the suggestions show. */
export function onDocRead(root: string, path: string, work: Record<string, string>) {
  if (path !== "docs/auth-guide.md" || edited) return;
  edited = true;
  setTimeout(() => {
    work[path] = GUIDE_EDITED;
    notifyFilesChanged(root, [path], "agent");
  }, 1200);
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
