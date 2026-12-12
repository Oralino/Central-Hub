// Stand-ins for the web artifacts (T-066) when the UI runs in a plain browser (npm run dev):
// the sandbox page, and a small sample component. Sample data only.

const pause = <T>(v: T, ms = 90) => new Promise<T>((r) => setTimeout(() => r(v), ms));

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
