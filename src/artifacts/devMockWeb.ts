// Stand-ins for the web artifacts (T-066) when the UI runs in a plain browser (npm run dev):
// a sample dev server page carrying the same reporting script the real proxy adds, the sandbox
// page, and a small sample component. Sample data only.
import inject from "../../src-tauri/src/artifacts/preview_inject.js?raw";
import type { PreviewTarget } from "./api";

const pause = <T>(v: T, ms = 90) => new Promise<T>((r) => setTimeout(() => r(v), ms));

const PAGE = `<!doctype html><html><head><script>${inject}</script><meta charset="utf-8"><title>Ledgerly</title>
<style>
body{margin:0;font:14px/1.5 system-ui,sans-serif;color:#111;background:#fff}
nav{display:flex;gap:24px;align-items:center;padding:14px 24px;border-bottom:1px solid #eee}
nav b{margin-right:8px} nav a{color:#666;text-decoration:none} nav a.on{color:#111}
main{padding:24px} h1{font-size:24px;margin:0 0 16px} .tiles{display:grid;grid-template-columns:repeat(3,1fr);gap:12px;margin-bottom:16px}
.tile{border:1px solid #e5e5e5;border-radius:10px;padding:12px 14px} .tile span{color:#666;font-size:13px} .tile div{font-size:22px;font-weight:600}
table{width:100%;border-collapse:collapse;border:1px solid #e5e5e5;border-radius:10px}
td{padding:12px 14px;border-top:1px solid #eee} td.id{font-family:ui-monospace,monospace;color:#555}
td.amt{text-align:right} .pill{font-size:12px;padding:2px 8px;border-radius:99px;background:#f3f3f3}
.paid{background:#e7f8ec;color:#15803d} .over{background:#fde8e8;color:#b91c1c} .sent{background:#e8f1fd;color:#0b6bcb}
</style></head><body>
<nav><b>◆ Ledgerly</b><a href="#/invoices" class="on">Invoices</a><a href="#/clients">Clients</a><a href="#/reports">Reports</a></nav>
<main><h1 id="title">Invoices</h1>
<div class="tiles"><div class="tile"><span>Outstanding</span><div>$5,115.75</div></div><div class="tile"><span>Paid this month</span><div>$16,600.00</div></div><div class="tile"><span>Overdue</span><div>1</div></div></div>
<table><tbody>
<tr class="invoice-row"><td class="id">INV-1042</td><td>Acme Corp</td><td class="amt">$4,200.00 <span class="pill paid">Paid</span></td></tr>
<tr class="invoice-row"><td class="id">INV-1043</td><td>Globex</td><td class="amt">$1,180.50 <span class="pill over">Overdue</span></td></tr>
<tr class="invoice-row"><td class="id">INV-1044</td><td>Initech</td><td class="amt">$860.00 <span class="pill">Draft</span></td></tr>
<tr class="invoice-row"><td class="id">INV-1045</td><td>Umbrella</td><td class="amt">$12,400.00 <span class="pill paid">Paid</span></td></tr>
<tr class="invoice-row"><td class="id">INV-1046</td><td>Hooli</td><td class="amt">$3,075.25 <span class="pill sent">Sent</span></td></tr>
</tbody></table></main>
<script>
addEventListener("hashchange", function () {
  var page = (location.hash.split("/")[1] || "invoices");
  document.getElementById("title").textContent = page[0].toUpperCase() + page.slice(1);
  document.querySelectorAll("nav a").forEach(function (a) { a.className = a.hash === location.hash ? "on" : ""; });
});
console.warn("React Router: v7_startTransition future flag");
fetch("https://localhost:9/api/invoices?status=overdue").catch(function () {});
setTimeout(function () { var row = undefined; row.total; }, 300);
console.log("[vite] hot updated: /src/InvoiceRow.tsx");
</script></body></html>`;

let pageUrl: string | null = null;

export const previewOpen = (url: string): Promise<PreviewTarget> => {
  pageUrl ??= URL.createObjectURL(new Blob([PAGE], { type: "text/html" }));
  const target = url.replace(/\/+$/, "").match(/^(?:https?:\/\/)?[^/]+/)?.[0] ?? "http://localhost:5173";
  return pause({ proxy: pageUrl, path: "", target: target.startsWith("http") ? target : `http://${target}` });
};

export const previewPorts = () => pause(["http://localhost:5173"]);

const SANDBOX = `<!doctype html><html><head><meta charset="utf-8"><style>html,body{margin:0;min-height:100%;background:transparent}#root{min-height:100vh;display:grid;place-items:center;padding:24px;box-sizing:border-box}</style></head><body><div id="root"></div><script>
(function () { var booted = false;
  addEventListener("message", function (e) {
    if (e.source !== parent || booted || !e.data || e.data.type !== "hub-runtime") return;
    booted = true; (0, eval)(String(e.data.code)); });
  parent.postMessage({ type: "hub-sandbox-ready" }, "*"); })();
</script></body></html>`;

let sandbox: string | null = null;
export const sandboxUrl = () => {
  sandbox ??= URL.createObjectURL(new Blob([SANDBOX], { type: "text/html" }));
  return pause(sandbox);
};

/** Sample component files, read by devMock's readFile. */
export const WEB_FILES: Record<string, string> = {
  "web/src/components/InvoiceCard.tsx": `import { Badge } from "./Badge";
import { date, money } from "../lib/format";
import "./card.css";

type Props = {
  client: string;
  total: number;
  status: "paid" | "sent" | "draft";
  due: string;
};

export function InvoiceCard({ client, total, status, due }: Props) {
  const overdue = status !== "paid" && new Date(due).getTime() < Date.now();
  return (
    <article className="card">
      <header>
        <h3>{client}</h3>
        <Badge tone={overdue ? "danger" : status === "paid" ? "success" : "neutral"}>
          {overdue ? "Overdue" : status[0].toUpperCase() + status.slice(1)}
        </Badge>
      </header>
      <p className="amount">{money(total)}</p>
      <footer>Due {date(due)}</footer>
    </article>
  );
}

export const previews = {
  Overdue: { client: "Globex", total: 1180.5, status: "sent", due: "2026-12-01" },
  Paid: { client: "Acme Corp", total: 4200, status: "paid", due: "2026-11-20" },
  Draft: { client: "Initech", total: 860, status: "draft", due: "2027-01-15" },
  "Long name": { client: "Umbrella Pharmaceuticals International", total: 12400, status: "sent", due: "2027-02-01" },
};
`,
  "web/src/components/Badge.tsx": `export function Badge({ tone, children }: { tone: "danger" | "success" | "neutral"; children: React.ReactNode }) {
  return <span className={"badge badge-" + tone}>{children}</span>;
}
`,
  "web/src/lib/format.ts": `export const money = (n: number) =>
  n.toLocaleString("en-US", { style: "currency", currency: "USD" });
export const date = (iso: string) =>
  new Date(iso).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
`,
  "web/src/components/card.css": `.card { width: 300px; padding: 18px 20px; border-radius: 14px; background: #fff; color: #111;
  font: 14px/1.4 system-ui, sans-serif; box-shadow: 0 8px 30px rgba(0,0,0,.25) }
.card header { display: flex; justify-content: space-between; align-items: center }
.card h3 { margin: 0; font-size: 16px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap }
.amount { font-size: 30px; font-weight: 700; margin: 12px 0 8px }
.card footer { color: #666 }
.badge { font-size: 12px; padding: 2px 9px; border-radius: 99px; background: #f1f1f1 }
.badge-danger { background: #fde8e8; color: #b91c1c } .badge-success { background: #e7f8ec; color: #15803d }
`,
};
