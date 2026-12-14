// Dev-only chats for the reading and finding features (T-089): find in chat, chat search,
// question cards, quotes and the image viewer. Mock data only (invoice-api, acme-shop). Merged
// into the browser dev mock by devMock.ts; the real app never loads it.
import type { ChatSummary, Folder, Message } from "./api";

const now = Date.now();
const h = 3_600_000;

const invoice = "C:\\Projects\\invoice-api";
const shop = "C:\\Projects\\acme-shop";

function chat(id: string, title: string, folder: string, ageH: number): ChatSummary {
  return { tool: "claudeCode", id, title, folder, updatedMs: now - ageH * h };
}

export const readingFolders: Folder[] = [
  {
    key: invoice.toLowerCase(),
    path: invoice,
    name: "invoice-api",
    updatedMs: now,
    tools: [
      {
        tool: "claudeCode",
        chats: [
          chat("reading-webhook", "Fix the webhook", invoice, 0.1),
          chat("reading-retries", "Add retries for failed webhooks", invoice, 6),
        ],
      },
    ],
  },
  {
    key: shop.toLowerCase(),
    path: shop,
    name: "acme-shop",
    updatedMs: now - 3 * h,
    tools: [
      {
        tool: "claudeCode",
        chats: [
          chat("reading-payments", "Payments rewrite", shop, 3),
          chat("reading-keys", "Stripe test keys", shop, 72),
        ],
      },
    ],
  },
];

// A log screenshot drawn on a canvas, so the mock needs no image file.
function drawShot(): string {
  const c = document.createElement("canvas");
  c.width = 640;
  c.height = 360;
  const g = c.getContext("2d");
  if (!g) return "";
  g.fillStyle = "#1c1c1c";
  g.fillRect(0, 0, 640, 360);
  g.fillStyle = "#2a2a2a";
  g.fillRect(24, 24, 592, 40);
  g.fillStyle = "#3a3a3a";
  for (const [y, w] of [
    [88, 380],
    [116, 520],
    [144, 300],
  ])
    g.fillRect(24, y, w, 14);
  g.fillStyle = "#242424";
  g.fillRect(24, 200, 592, 120);
  g.fillStyle = "#9a9a9a";
  g.font = "16px monospace";
  g.fillText("POST /webhooks/stripe 400 invalid signature", 40, 236);
  return c.toDataURL("image/png");
}
const SHOT = drawShot();

const MESSAGES: Record<string, Message[]> = {
  "reading-webhook": [
    { role: "user", text: "Why do some webhooks fail?" },
    {
      role: "assistant",
      modelLabel: "Sonnet 5.5",
      text:
        "The signature check compares against the parsed body, but Stripe signs the raw bytes. Reading the raw body first fixes the signature mismatch. I also made the signature comparison constant-time.\n\nHere is the failing request from the log:\n\n![Failing webhook request](" +
        SHOT +
        ")\n\nNext I will add a test with a recorded payload.",
    },
  ],
  "reading-retries": [{ role: "user", text: "Add retries for failed webhooks." }],
  "reading-payments": [
    { role: "user", text: "Is the checkout safe to ship?" },
    {
      role: "assistant",
      modelLabel: "Sonnet 5.5",
      text: "Almost. We still need to verify the Stripe signature before queueing the event.",
    },
  ],
  "reading-keys": [
    { role: "user", text: "Where do the test keys live?" },
    { role: "assistant", modelLabel: "Sonnet 5.5", text: "In the .env.example file, with placeholders." },
  ],
};

export const readingMessages = (id: string): Message[] | undefined => MESSAGES[id]?.map((m) => ({ ...m }));
