// Stand-in for the file commands so `npm run dev` in a plain browser shows file cards and the
// viewer with a small sample folder (sample data only, invoice-api). Chosen by client.ts when
// __TAURI_INTERNALS__ is absent. Every folder serves the same sample files.
import type { ArchiveListing, DocText, FileProbe, SheetData, TextSlice } from "./api";

const pause = <T>(v: T, ms = 60) => new Promise<T>((r) => setTimeout(() => r(v), ms));

const svg = (body: string, w = 640, h = 400) =>
  `data:image/svg+xml;utf8,${encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"><rect width="${w}" height="${h}" fill="#1a1a1a"/>${body}</svg>`,
  )}`;

const CHECKOUT = svg(
  `<rect x="40" y="40" width="560" height="64" rx="10" fill="#2a2a2a"/><rect x="40" y="130" width="360" height="190" rx="10" fill="#2a2a2a"/><rect x="420" y="130" width="180" height="190" rx="10" fill="#333"/><text x="60" y="80" fill="#d4d4d4" font-family="sans-serif" font-size="22">Checkout (after)</text><text x="60" y="170" fill="#a3a3a3" font-family="sans-serif" font-size="16">Order total  $1,204.00</text>`,
);

/** A one second 440 Hz tone as a WAV, so the audio player has something to play. */
function tone(): string {
  const rate = 8000;
  const n = rate;
  const buf = new ArrayBuffer(44 + n * 2);
  const v = new DataView(buf);
  const w = (o: number, s: string) => [...s].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
  w(0, "RIFF");
  v.setUint32(4, 36 + n * 2, true);
  w(8, "WAVEfmt ");
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true);
  v.setUint16(22, 1, true);
  v.setUint32(24, rate, true);
  v.setUint32(28, rate * 2, true);
  v.setUint16(32, 2, true);
  v.setUint16(34, 16, true);
  w(36, "data");
  v.setUint32(40, n * 2, true);
  for (let i = 0; i < n; i++) v.setInt16(44 + i * 2, Math.sin((i / rate) * 440 * 2 * Math.PI) * 6000, true);
  let bin = "";
  new Uint8Array(buf).forEach((b) => (bin += String.fromCharCode(b)));
  return `data:audio/wav;base64,${btoa(bin)}`;
}

const MIN_PDF =
  "data:application/pdf;base64," +
  btoa(
    "%PDF-1.1\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n" +
      "3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 200]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>endobj\n" +
      "4 0 obj<</Length 44>>stream\nBT /F1 18 Tf 30 100 Td (Report: 3 pages) Tj ET\nendstream endobj\n" +
      "5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj\ntrailer<</Root 1 0 R/Size 6>>\n%%EOF",
  );

const WEBHOOKS = `import { timingSafeEqual } from "node:crypto";

export function verify(raw: Buffer, header: string | undefined): boolean {
  const sig = header ?? "";
  // Stripe signs the raw request bytes, so compare against those, never the parsed body.
  const expected = compute(raw);
  return sig.length === expected.length && timingSafeEqual(Buffer.from(sig), Buffer.from(expected));
}

function compute(raw: Buffer): string {
  return raw.toString("hex");
}
`;

const README = `# Webhooks

Notes for **invoice-api**, with a table and some code.

| Cause | Count |
| --- | ---: |
| Bad signature | 1,204 |
| Timeout | 318 |

\`\`\`ts
verify(raw, req.headers["stripe-signature"]);
\`\`\`

Links open in your browser: [Stripe docs](https://stripe.com/docs/webhooks).
`;

const CSV = `id,status,endpoint,tries,note
evt_1,timeout,https://acme-shop.example/hooks/stripe,5,"Queued, retried later"
evt_2,bad signature,https://acme-shop.example/hooks/stripe,1,
evt_3,timeout,C:\\Projects\\invoice-api\\src\\billing\\handlers\\processCheckoutSessionCompleted.ts,12,"Slow under load"
evt_4,unknown event,customer.subscription.trial_will_end_with_a_very_long_event_name_that_never_breaks,1,
${Array.from({ length: 236 }, (_, i) => `evt_${i + 5},${i % 3 ? "timeout" : "bad signature"},https://acme-shop.example/hooks/${i},${(i * 7) % 9},`).join("\n")}
`;

const JSON_SAMPLE = JSON.stringify(
  {
    name: "invoice-api",
    retries: 5,
    backoff: "exponential",
    endpoints: [
      { url: "https://acme-shop.example/hooks/stripe", enabled: true, timeoutMs: 10000 },
      { url: "https://acme-shop.example/hooks/legacy", enabled: false, timeoutMs: null },
    ],
    limits: { perMinute: 60, burst: 10 },
  },
  null,
  2,
);

const YAML_SAMPLE = `name: invoice-api
retries: 5
endpoints:
  - url: https://acme-shop.example/hooks/stripe
    enabled: true
limits:
  perMinute: 60
`;

const TOML_TREE = {
  package: { name: "invoice-api", version: "0.4.2", edition: "2024" },
  dependencies: { serde: "1", tokio: { version: "1", features: ["full"] } },
};

const HTML_SAMPLE = `<!doctype html><html><head><meta charset="utf-8"><title>Preview</title>
<style>body{font-family:sans-serif;padding:24px;background:#fff;color:#111}h1{font-size:22px}.pill{display:inline-block;padding:2px 10px;border-radius:999px;background:#e6f0ff}</style></head>
<body><h1>Invoice status</h1><p>All <span class="pill">12</span> webhooks delivered.</p><script>document.body.style.background="red"</script></body></html>`;

interface Sample {
  size: number;
  text?: string;
  url?: string;
}

const LOG = Array.from(
  { length: 600 },
  (_, i) => `2026-12-12 10:${String(i % 60).padStart(2, "0")} INFO delivered evt_${i}`,
).join("\n");

const SAMPLES: Record<string, Sample> = {
  "src/billing/webhooks.ts": { size: WEBHOOKS.length, text: WEBHOOKS },
  "docs/shots/checkout-after.png": { size: 217088, url: CHECKOUT },
  "out/report.pdf": { size: 86016, url: MIN_PDF },
  "out/failed-deliveries.csv": { size: CSV.length, text: CSV },
  "out/failed-deliveries.xlsx": { size: 18432 },
  "README.md": { size: README.length, text: README },
  "config.json": { size: JSON_SAMPLE.length, text: JSON_SAMPLE },
  "config.yaml": { size: YAML_SAMPLE.length, text: YAML_SAMPLE },
  "Cargo.toml": { size: 120, text: '[package]\nname = "invoice-api"' },
  "preview.html": { size: HTML_SAMPLE.length, text: HTML_SAMPLE },
  "out/jingle.wav": { size: 16044, url: tone() },
  "out/handoff.docx": { size: 41200 },
  "out/release.zip": { size: 120400 },
  "logs/server.log": { size: 40 * 1024 * 1024, text: LOG },
  "out/blob.bin": { size: 2048, text: "" },
  "src/billing": { size: 0 },
};

const norm = (p: string) =>
  p
    .trim()
    .replace(/^[`"']+|[`"']+$/g, "")
    .replace(/\\/g, "/")
    .replace(/^\.\//, "")
    .replace(/^[a-zA-Z]:\/Projects\/invoice-api\//i, "");

export function probe(_root: string, paths: string[]): Promise<FileProbe[]> {
  return pause(
    paths.map((input): FileProbe => {
      const p = norm(input);
      const base = { input, rel: p, size: 0, modifiedMs: Date.now() - 60_000, reason: null };
      if (/(^|\/)\.env/.test(p)) {
        return {
          ...base,
          state: "blocked",
          rel: null,
          reason: "The hub never opens secret files such as .env files, keys or credentials.",
        };
      }
      if (p.startsWith("../") || p.startsWith("/") || /^[a-z]:\//i.test(p)) {
        return {
          ...base,
          state: "outside",
          rel: null,
          reason: "This file is outside this chat's folder, so the hub doesn't open it.",
        };
      }
      const s = SAMPLES[p];
      if (!s) {
        return {
          ...base,
          state: "missing",
          reason: "This file isn't on disk any more. It may have been moved or deleted.",
        };
      }
      return { ...base, state: p === "src/billing" ? "dir" : "file", size: s.size };
    }),
  );
}

export function readText(_root: string, path: string, maxBytes?: number): Promise<TextSlice> {
  const s = SAMPLES[norm(path)];
  if (!s) return Promise.reject("That file doesn't exist.");
  if (s.text === undefined) return pause({ text: "", size: s.size, truncated: false, binary: true });
  const max = maxBytes ?? 2 * 1024 * 1024;
  const cut = s.text.length > max;
  return pause({
    text: cut ? s.text.slice(0, max) : s.text,
    size: s.size,
    truncated: cut || s.size > s.text.length,
    binary: s.text === "",
  });
}

export const serveUrl = (_root: string, path: string) => {
  const s = SAMPLES[norm(path)];
  return s?.url ? pause(s.url) : Promise.reject("That file can't be shown here.");
};

export const archiveList = (): Promise<ArchiveListing> =>
  pause({
    entries: [
      { name: "invoice-api/", size: 0, isDir: true },
      { name: "invoice-api/package.json", size: 1204, isDir: false },
      { name: "invoice-api/src/index.ts", size: 5300, isDir: false },
      { name: "invoice-api/README.md", size: 842, isDir: false },
    ],
    total: 4,
    truncated: false,
  });

export const docText = (): Promise<DocText> =>
  pause({
    kind: "docx",
    parts: [
      "Webhook handoff",
      "The signature check now reads the raw body before parsing.",
      "Open items: retry policy, alerting.",
    ],
    truncated: false,
  });

export const sheet = (): Promise<SheetData> =>
  pause({
    sheetNames: ["Failures", "Summary"],
    sheet: 0,
    rows: [
      ["id", "status", "tries"],
      ["evt_1", "timeout", "5"],
      ["evt_2", "bad signature", "1"],
    ],
    truncated: false,
  });

export const tomlJson = (): Promise<unknown> => pause(TOML_TREE);
export const reveal = () => pause(undefined);
