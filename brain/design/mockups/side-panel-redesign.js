// Behaviour of side-panel-redesign.html (T-151). Sample data; layout choices are kept in this page's localStorage only.
const $ = (s, r = document) => r.querySelector(s);
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const ic = (n, s = 16, c = "") => `<svg class="${c}" width="${s}" height="${s}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${IC[n] || ""}</svg>`;
const k = (n) => (n >= 1000 ? `${Math.round(n / 1000)}k` : String(n));
const clock = (s) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));

const TOOLS = {
  overview: { label: "Overview", icon: "list", key: "Ctrl+Shift+A", w: 360 },
  changes: { label: "Changes", icon: "diff", key: "Ctrl+Shift+D", w: 560, folder: true },
  files: { label: "Files", icon: "folder", key: "Ctrl+Shift+F", w: 620, folder: true },
  terminal: { label: "Terminal", icon: "terminal", key: "Ctrl+`", w: 520, folder: true },
  browser: { label: "Browser", icon: "globe", key: "Ctrl+Shift+B", w: 640 },
};
const ORDER = Object.keys(TOOLS);
const SECTIONS = { context: "Context", now: "Now", team: "Team", result: "Result", setup: "Setup" };

/* ---------- saved layout ---------- */
const KEY = "mock.side-panel.v1";
const fresh = () => ({ layout: "rail", theme: "charcoal", open: true, tool: "overview", below: null, split: 0.55, widths: {}, full: false, small: false, hidden: {}, folded: {}, led: {}, tried: {} });
let S = fresh();
try { S = { ...S, ...JSON.parse(localStorage.getItem(KEY) || "{}"), full: false, small: false, layout: "rail" }; } catch { /* first visit */ }
const save = () => { try { localStorage.setItem(KEY, JSON.stringify(S)); } catch { /* private window */ } };

/* ---------- sample data ---------- */
const FILES = {
  "src/api/payments.ts": `import { charge } from "./gateway";\nimport { withRetry } from "../queue/retry";\n\nexport async function pay(order: Order) {\n  return withRetry(() => charge(order), {\n    attempts: 5,\n    key: order.id,\n  });\n}\n`,
  "src/api/orders.ts": `export interface Order {\n  id: string;\n  total: number;\n  state: "paid" | "retrying" | "failed";\n}\n`,
  "src/queue/backoff.ts": `// Waits longer after each failure, with jitter so clients spread out.\nexport function backoff(attempt: number, base = 250) {\n  const wait = base * 2 ** attempt;\n  return wait / 2 + Math.random() * (wait / 2);\n}\n`,
  "src/queue/retry.ts": `import { backoff } from "./backoff";\n\nexport async function withRetry<T>(run: () => Promise<T>, opts: RetryOptions) {\n  for (let attempt = 0; ; attempt++) {\n    try {\n      return await run();\n    } catch (error) {\n      if (attempt + 1 >= opts.attempts) throw error;\n      await sleep(backoff(attempt));\n    }\n  }\n}\n`,
  "src/ui/OrderRow.tsx": `export function OrderRow({ order }: { order: Order }) {\n  return (\n    <li>\n      <span>{order.id}</span>\n      <Badge>{order.state}</Badge>\n    </li>\n  );\n}\n`,
  "tests/retry.test.ts": `test("gives up after the last attempt", async () => {\n  const run = vi.fn().mockRejectedValue(new Error("down"));\n  await expect(withRetry(run, { attempts: 3 })).rejects.toThrow("down");\n  expect(run).toHaveBeenCalledTimes(3);\n});\n`,
  "docs/retries.md": `# Payment retries\n\nA failed charge is tried 5 times. Each wait doubles, with jitter.\nThe order id is the idempotency key, so nobody is charged twice.\n`,
  "package.json": `{\n  "name": "acme-shop",\n  "scripts": { "dev": "vite", "test": "vitest run" }\n}\n`,
};
const H = (at, text) => ({ at, state: null, lines: text.split("\n").map((l) => [l[0] || " ", l.slice(1)]) });
const DIFFS = [
  { path: "src/queue/retry.ts", st: "M", open: true, hunks: [
    H(1, `+import { backoff } from "./backoff";\n+\n export async function withRetry<T>(run: () => Promise<T>, opts: RetryOptions) {`),
    H(8, `     } catch (error) {\n-      if (attempt > 3) throw error;\n-      await sleep(1000);\n+      if (attempt + 1 >= opts.attempts) throw error;\n+      await sleep(backoff(attempt));\n     }`) ] },
  { path: "src/queue/backoff.ts", st: "A", hunks: [H(1, `+// Waits longer after each failure, with jitter so clients spread out.\n+export function backoff(attempt: number, base = 250) {\n+  const wait = base * 2 ** attempt;\n+  return wait / 2 + Math.random() * (wait / 2);\n+}`)] },
  { path: "src/api/payments.ts", st: "M", hunks: [H(4, ` export async function pay(order: Order) {\n-  return charge(order);\n+  return withRetry(() => charge(order), {\n+    attempts: 5,\n+    key: order.id,\n+  });\n }`)] },
  { path: "tests/retry.test.ts", st: "A", hunks: [H(1, `+test("gives up after the last attempt", async () => {\n+  const run = vi.fn().mockRejectedValue(new Error("down"));\n+  await expect(withRetry(run, { attempts: 3 })).rejects.toThrow("down");\n+  expect(run).toHaveBeenCalledTimes(3);\n+});`)] },
];
const LATE = { path: "src/ui/OrderRow.tsx", st: "M", hunks: [H(5, `       <span>{order.id}</span>\n-      <Badge>{order.state}</Badge>\n+      <Badge tone={order.state === "retrying" ? "warning" : "neutral"}>{order.state}</Badge>\n     </li>`)] };
const COMMITS = [
  ["a41c9e2", "Queue failed charges for retry", "18 min", ["src/queue/retry.ts", "src/api/payments.ts"]],
  ["7be0d13", "Show the order state on each row", "2 h", ["src/ui/OrderRow.tsx"]],
  ["e90f5a7", "Add order types", "yesterday", ["src/api/orders.ts"]],
  ["1c22b08", "Initial shop", "3 days", ["package.json"]],
];
const STEPS = [["Read", "src/api/payments.ts"], ["Read", "src/queue/retry.ts"], ["Write", "src/queue/backoff.ts"], ["Edit", "src/queue/retry.ts"], ["Edit", "src/api/payments.ts"], ["Write", "tests/retry.test.ts"], ["Bash", "npm test"]];
const chat = (o) => ({ used: 0, steps: [], plan: [], team: [], cost: 0, tok: 0, last: 0, turns: 0, bg: [], msgs: [], tool: "Claude Code", model: "Opus 5.6", logo: "claude-code.svg", folder: "acme-shop", ...o });
const CHATS = {
  retry: chat({ title: "Retry failed payments",
    bg: [{ id: "dev", name: "npm run dev", at: Date.now() - 252000, log: ["> vite", "Local: http://localhost:5173/", "page reload src/queue/retry.ts"] }, { id: "watch", name: "npm run test:watch", at: Date.now() - 95000, log: ["> vitest", "5 passed", "Waiting for file changes"] }], used: 48000, steps: STEPS.slice(), cost: 1.84, tok: 412000, last: 72, turns: 3,
    plan: [["Add backoff with jitter", 2], ["Use it in the payment call", 2], ["Test the last attempt", 2], ["Show retrying orders", 0], ["Run the checks", 0]],
    team: [{ name: "Sonnet 5.6", role: "Reviewer", mas: "claude-sonnet", state: "Done", time: "1:08", log: ["Read src/queue/retry.ts", "Read src/queue/backoff.ts", "Checked the attempt count", "Reported: no problems found"] }, { name: "qwen38-27b", role: "Writer", mas: "ollama", state: "Done", time: "0:41", log: ["Read docs", "Wrote docs/retries.md"] }],
    msgs: [["me", "Failed card payments should retry instead of dropping the order."], ["ai", "Failed charges now retry up to five times, waiting longer each time. The loop is in [[src/queue/retry.ts]] and the wait is in [[src/queue/backoff.ts]]. The order id is the idempotency key, so nobody is charged twice."]] }),
  rows: chat({ title: "Order list states", job: { title: "Filter orders by state", branch: "hub/job-142", done: 2, of: 3, agents: [["Opus 5.6", "Lead", "reviewing the filter"], ["Sonnet 5.6", "Writer", "add the state menu"]] }, used: 164000, steps: STEPS.slice(0, 3), cost: 4.12, tok: 1300000, last: 31, turns: 9, plan: [], msgs: [["me", "Show each order's state in the list."], ["ai", "Each row now shows its state as a badge, in [[src/ui/OrderRow.tsx]]."]] }),
  quick: chat({ title: "Question about jitter", used: 6100, folder: null, tool: "Ollama", model: "qwen38-27b-64k", logo: "ollama-on-dark.svg", win: 64000, last: 9, turns: 1, tok: 6100, local: true, msgs: [["me", "Why add jitter to a backoff?"], ["ai", "Without it, clients that failed together retry together and overload the server again."]] }),
};
const newChat = () => chat({ title: "New chat", isNew: true });
const R = { chat: "retry", steps: 0, chips: [], draft: "", run: null, changes: DIFFS, view: "work", comments: [], editing: null, commit: null, files: ["src/queue/retry.ts"], file: "src/queue/retry.ts", showFile: false, filter: "", only: "all", folders: { src: 1, "src/queue": 1, "src/api": 1 },
  terms: [{ id: 1, out: "PowerShell in C:\\Code\\acme-shop. Type help for the sample commands.\n", run: null }], term: 1, cmd: "", ran: false,
  pages: [{ id: 1, hist: ["/orders"], at: 0 }], page: 1, dev: "", console: false, pick: false, pop: null, agent: null, task: null, try: false, narrow: false };
const cur = () => CHATS[R.chat];
const win = (c = cur()) => c.win || 200000;
const pct = (c = cur()) => Math.round((c.used / win(c)) * 100);
const tone = (p) => (p >= 90 ? "bad" : p >= 75 ? "warn" : "");
const term = () => R.terms.find((t) => t.id === R.term);
const page = () => R.pages.find((p) => p.id === R.page);
const live = () => R.run && R.run.chat === R.chat;
const visible = (t) => S.open && (S.tool === t || S.below === t);
const hunks = () => R.changes.flatMap((f) => f.hunks);
const count = (f, sign) => f.hunks.filter((h) => h.state !== "rejected").reduce((n, h) => n + h.lines.filter((l) => l[0] === sign).length, 0);
const files = () => R.changes.filter((f) => f.hunks.some((h) => h.state !== "rejected"));
const total = (sign) => files().reduce((n, f) => n + count(f, sign), 0);
const delta = (p, m) => `<span class="mono">${p ? `<span class="ok">+${p}</span>` : ""}${p && m ? " " : ""}${m ? `<span class="bad">−${m}</span>` : ""}</span>`;

const TRY = { split: "Drag a tool from the rail onto the lower half of the panel", width: "Drag the panel's left edge, then switch tools: each keeps its width", glance: "Open Changes, then click a part of the status bar at the bottom", send: "Send a message and watch the rail while it works", comment: "Hover a changed line, add a comment and send it to the chat", undo: "Reject a change, then undo it", term: "Run npm test in Terminal", pick: "In Browser, pick an element for the chat", chat: "Start a new chat: the panel stays as it was", card: "Drag Context used at the top and watch the card" };
function tried(id) { if (!S.tried[id]) { S.tried[id] = 1; } }

/* ---------- code colours ---------- */
const TOK = /(\/\/.*|^#.*)|("(?:[^"\\]|\\.)*"|'[^']*')|\b(import|from|export|async|await|function|return|const|let|for|try|catch|if|throw|new|interface|expect|test)\b|\b(\d+)\b|\b([a-zA-Z_]+)(?=\()/g;
function paint(line) {
  let out = "", at = 0;
  for (const m of line.matchAll(TOK)) {
    out += esc(line.slice(at, m.index)) + `<span class="${m[1] ? "cmt" : m[2] ? "str" : m[3] ? "k" : m[4] ? "num" : "fn"}">${esc(m[0])}</span>`;
    at = m.index + m[0].length;
  }
  return out + esc(line.slice(at));
}

/* ---------- small parts ---------- */
const btn = (act, icon, label, x = "") => `<button class="btn gh ico" data-act="${act}" aria-label="${label}" title="${label}" ${x}>${ic(icon, 14)}</button>`;
const meter = (v, max, cls, label) => `<div class="meter ${cls}" role="meter" aria-label="${label}" aria-valuemin="0" aria-valuemax="${max}" aria-valuenow="${v}"><i style="width:${max ? (v / max) * 100 : 0}%"></i></div>`;
function ring(p, s = 18) {
  const c = 2 * Math.PI * 7;
  return `<svg width="${s}" height="${s}" viewBox="0 0 18 18" aria-hidden="true"><circle cx="9" cy="9" r="7" fill="none" stroke="var(--line-strong)" stroke-width="2.4"/><circle cx="9" cy="9" r="7" fill="none" stroke="${p >= 90 ? "var(--danger)" : p >= 75 ? "var(--warning)" : "currentColor"}" stroke-width="2.4" stroke-linecap="round" stroke-dasharray="${(p / 100) * c} ${c}" transform="rotate(-90 9 9)"/></svg>`;
}
const empty = (icon, title, text, more = "") => `<div class="empty">${ic(icon, 22)}<b>${title}</b><span class="s12">${text}</span>${more}</div>`;

/* ---------- Overview ---------- */
/* The parts Claude Code reports, grouped into four. Fixed parts come first, so Messages grows into the free space.
 * The inks are chart colours in an order whose neighbours stay apart for colour-blind readers in every theme. */
function parts(c = cur()) {
  const fixed = c.local ? [["sys", "System and tools", 1200, 4]] : [["sys", "System and tools", 11500, 4], ["con", "Connectors", 2900, 2], ["rul", "Rules and skills", c.folder ? 5600 : 900, 3]];
  const sum = fixed.reduce((n, x) => n + x[2], 0), f = c.used < sum ? c.used / sum : 1;
  return [...fixed.map(([id, label, t, ink]) => ({ id, label, tokens: Math.round(t * f), ink })), { id: "msg", label: "Messages", tokens: Math.max(0, c.used - sum), ink: 6 }].filter((x) => x.tokens > 0);
}
const share = (t) => { const v = (t / win()) * 100; return v < 0.5 ? "<1%" : `${Math.round(v)}%`; };
const tip = (x) => `${x.label} ${k(x.tokens)} tok · ${share(x.tokens)}`;
const bar = (ps) => `<div class="cbar" role="img" aria-label="${ps.map(tip).join(", ")}">${ps.map((x) => `<i data-part="${x.id}" data-tip="${x.label} ${share(x.tokens)}" style="flex:0 0 calc(${(x.tokens / win()) * 100}% - 2px);background:var(--chart-${x.ink})"></i>`).join("")}</div>`;
/* The context card. Used by Overview and by the status bar's popover. */
function contextBody(details) {
  const c = cur(), p = pct(), ps = parts();
  if (!c.used) return `<div class="s12 mut">Empty. ${k(win())} tok of room for this chat.</div>`;
  const busy = c.compacting, no = live() || busy ? "disabled" : "", hot = p >= 75;
  const compact = c.local ? "" : `<button class="btn ${hot ? "pri" : ""}" data-act="compact" ${no || (c.used < 25000 ? "disabled" : "")}>${ic("collapse", 13)}${busy ? "Compacting" : "Compact chat"}</button>`;
  return `<div class="ctx"><div class="row" style="align-items:baseline;gap:6px"><span class="big ${tone(p)}">${p}%</span><span class="s12 mut">used</span>${p >= 90 ? `<span class="badge bad">${ic("alert", 12)}${p >= 100 ? "Full" : "Nearly full"}</span>` : hot ? `<span class="badge warn">${ic("alert", 12)}High</span>` : ""}<span class="grow"></span><span class="s12 mut tr ctip" data-rest="${k(win() - c.used)} tok left">${k(win() - c.used)} tok left</span></div>
    <div style="padding:12px 0 ${details ? 10 : 12}px">${bar(ps)}</div>
    ${details ? `<ul class="cparts">${ps.slice().sort((x, y) => y.tokens - x.tokens).map((x) => `<li data-part="${x.id}"><i style="background:var(--chart-${x.ink})"></i><span class="grow">${x.label}</span><span class="mono mut">${k(x.tokens)}</span><span class="mono mut pc">${share(x.tokens)}</span></li>`).join("")}</ul>` : ""}
    ${c.was ? `<div class="row s12 ok" style="padding-bottom:10px;gap:5px">${ic("check", 13)}Compacted from ${k(c.was)} tok</div>` : ""}
    <div class="row" style="gap:4px">${compact}<button class="btn ${c.local ? (hot ? "pri" : "") : "gh"}" data-act="handoff" ${no || (c.used < (c.local ? 1 : 20000) ? "disabled" : "")}>Reset with handoff</button></div></div>`;
}
function planBody() {
  const c = cur(), d = c.plan.filter((s) => s[1] === 2).length;
  if (!c.plan.length) return "";
  return `<div class="col" style="gap:3px"><div class="row s12"><span class="sec2">Plan</span><span class="grow">${meter(d, c.plan.length, d === c.plan.length ? "okm" : "", "Plan steps done")}</span><span class="mono mut">${d} of ${c.plan.length}</span></div><ul>${c.plan.map(([t, s]) => `<li class="row" style="min-height:26px"><span class="tick ${s === 2 ? "d" : s === 1 ? "n" : ""}" role="img" aria-label="${["Not started", "In progress", "Done"][s]}">${s === 2 ? ic("check", 9) : ""}</span><span class="${s === 2 ? "mut" : ""}">${t}</span></li>`).join("")}</ul></div>`;
}
function stepsBody() {
  const c = cur(), all = R.steps, list = all ? c.steps : c.steps.slice(-3);
  const head = live() ? `<span class="dot live"></span><b style="font-weight:500">Working</b><span class="mono mut">${clock(R.run.t)}</span>` : `<span class="dot ${c.turns ? "done" : ""}"></span><b style="font-weight:500">${c.turns ? "Finished" : "Nothing sent yet"}</b>${c.turns ? `<span class="mono mut">${clock(c.last)}</span>` : ""}`;
  return `<div class="col" style="gap:4px"><div class="row" aria-live="polite">${head}<span class="grow"></span>${c.steps.length > 3 ? `<button class="btn gh" data-act="steps">${all ? "Show last 3" : `All ${c.steps.length} steps`}</button>` : ""}</div>
    ${list.map(([a, b], i) => `<div class="row s12" style="padding-left:15px"><span class="${live() && i === list.length - 1 ? "run" : "sec2"}" style="width:34px">${a}</span><span class="mono mut tr">${esc(b)}</span></div>`).join("")}</div>`;
}
/* What the last reply left running (T-055): each with its age and its own Stop. Shown only while there is something. */
const age = (t) => { const n = Math.floor((Date.now() - t) / 1000); return n < 60 ? `${n} s` : `${Math.floor(n / 60)} min`; };
function bgBody() {
  const b = cur().bg;
  if (!b.length) return "";
  return `<div class="col"><div class="row s12" style="padding-bottom:3px"><span class="sec2 grow">In the background</span><span class="dot live"></span><span class="mut">${b.length} running</span></div>${b.map((x) => `<div class="row" style="min-height:32px"><button class="li grow" style="margin:0 0 0 -8px;width:auto" data-act="task" data-id="${x.id}" title="Show its output">${ic("terminal", 14, "mut")}<span class="mono tr">${x.name}</span></button><span class="s12 mut">${age(x.at)}</span><button class="btn gh dan" data-act="stoptask" data-id="${x.id}" aria-label="Stop ${x.name}" ${x.stopping ? "disabled" : ""}>${x.stopping ? "Stopping" : "Stop"}</button></div>`).join("")}<div class="s11 mut">They keep running when you send a message.</div></div>`;
}
function section(id, meta, body) {
  if (S.hidden[id] || !body) return "";
  const open = !S.folded[id];
  return `<section class="box" aria-label="${SECTIONS[id]}"><button class="boxh" data-act="fold" data-id="${id}" aria-expanded="${open}"><span class="grow">${SECTIONS[id]}</span><span class="s12 mut">${meta}</span>${ic("chev-r", 12, "chev")}</button>${open ? `<div class="col" style="gap:14px;padding-bottom:12px">${body}</div>` : ""}</section>`;
}
function led(id, icon, label, value, body) {
  const open = !!S.led[id];
  return `<div class="led"><button class="li" data-act="led" data-id="${id}" aria-expanded="${open}">${ic(icon, 15, "mut")}<span class="grow">${label}</span><span class="s12 mut tr">${value}</span>${ic("chev-r", 12, "chev")}</button>${open ? `<div class="in">${body}</div>` : ""}</div>`;
}
function overview() {
  const c = cur();
  if (R.agent !== null && c.team[R.agent]) {
    const a = c.team[R.agent];
    return `<div class="sub"><button class="btn gh" data-act="agentback">${ic("arrow-left", 14)}Overview</button><span class="grow"></span><span class="s12 mut">Read only</span></div><div class="scr"><div class="ov" style="gap:12px"><div class="row"><img class="mas" src="mascots/${a.mas}-${a.state === "Done" ? "happy" : "work"}.png" alt=""><span class="col grow"><b style="font-weight:500">${a.name}</b><span class="s11 mut">${a.role} · ${a.state} · ${a.time}</span></span></div><div class="out" style="padding:0">${a.log.map(esc).join("\n")}</div></div></div>`;
  }
  const job = c.bg.find((x) => x.id === R.task);
  if (job) return `<div class="sub"><button class="btn gh" data-act="agentback">${ic("arrow-left", 14)}Overview</button><span class="grow"></span><span class="s12 mut">Running for ${age(job.at)}</span><button class="btn dan" data-act="stoptask" data-id="${job.id}" ${job.stopping ? "disabled" : ""}>${job.stopping ? "Stopping" : "Stop"}</button></div><div class="scr"><div class="out"><b style="color:var(--text)">${job.name}</b>\n${job.log.map(esc).join("\n")}</div></div>`;
  const f = files();
  const spent = c.team.length * 38000, busy = c.team.filter((a) => a.state !== "Done").length;
  const names = c.local ? "" : `<div class="row"><span class="col grow" style="line-height:1.35"><span>Default team</span><span class="s11 mut">Led by ${c.model}</span></span><button class="btn gh" data-act="na" aria-label="Edit teams in the Roster">Edit</button></div>`;
  const jobs = c.job ? `<div class="col" style="gap:5px"><div class="row"><span class="grow tr">${c.job.title}</span><span class="mono mut">${c.job.branch}</span></div><div class="row s12"><span class="grow">${meter(c.job.done, c.job.of, "", "Build job tasks done")}</span><span class="mono mut">${c.job.done} of ${c.job.of} tasks</span></div>${c.job.agents.map(([n, ro, what]) => `<button class="li" data-act="na"><span class="dot live" role="img" aria-label="Working"></span><span class="col grow" style="line-height:1.35"><span>${n}</span><span class="s11 mut tr">${ro} · ${what}</span></span>${ic("chev-r", 12, "mut")}</button>`).join("")}<div><button class="btn" data-act="na">Open in Jobs</button></div></div>` : "";
  const team = names + (c.team.length ? `<div class="col" style="gap:6px"><div class="row s12"><span class="sec2">Budget</span><span class="grow">${meter(spent, 500000, tone((spent / 500000) * 100), "Team budget used")}</span><span class="mono mut">${k(spent)} / 500k tok</span></div><div class="col">${c.team.map((a, i) => `<button class="li" data-act="agent" data-id="${i}" title="Show its log"><img class="mas" src="mascots/${a.mas}-${a.state === "Done" ? "happy" : "work"}.png" alt=""><span class="col grow" style="line-height:1.35"><span>${a.name}</span><span class="s11 mut">${a.role}</span></span><span class="dot ${a.state === "Done" ? "done" : "live"}"></span><span class="s12 mut">${a.state} <span class="mono">${a.time}</span></span></button>`).join("")}</div></div>` : c.job ? "" : `<span class="s12 mut">Nobody has been given work in this chat yet.</span>`) + jobs;
  const plans = c.isNew ? `<div class="col" style="gap:8px"><div class="s12 sec2">Plan limits</div>${[["claude-code.svg", "Claude Code", 51, "resets 16:00"], ["codex-on-dark.svg", "Codex", 12, "resets 18:30"]].map(([l, n, v, r]) => `<div class="col" style="gap:5px"><div class="row s12"><img class="prov" src="../brand/providers/${logo(l)}" alt=""><span class="grow">${n}</span><span class="mut">${v}% used · ${r}</span></div>${meter(v, 100, tone(v), n + " used")}</div>`).join("")}</div>` : "";
  const pc = c.local ? `<div class="col" style="gap:7px"><div class="row s12"><span class="sec2 grow">This computer</span><span class="dot ${c.unloaded ? "" : "done"}"></span><span class="mut">${c.unloaded ? "Not loaded" : "Loaded"}</span></div><div class="kv"><span>Graphics memory</span><span>${c.unloaded ? "1.2" : "13.8"} / 15.9 GB</span></div>${meter(c.unloaded ? 1.2 : 13.8, 15.9, "", "Graphics memory used")}<div><button class="btn" data-act="load">${c.unloaded ? "Load model" : "Unload model"}</button></div></div>` : "";
  return `<div class="scr" data-scroll="overview"><div class="ov">
    ${S.hidden.context ? "" : `<section class="card" aria-label="Context"><button class="row" style="width:100%;margin-bottom:8px" data-act="led" data-id="ctxShut" aria-expanded="${!S.led.ctxShut}" title="${S.led.ctxShut ? "Show" : "Hide"} what fills the context"><span class="sec2 grow">Context</span><span class="s11 mut">${c.model}</span>${ic("chev-r", 12, "chev")}</button>${contextBody(!S.led.ctxShut)}</section>`}
    ${section("now", live() ? "Working" : c.bg.length ? `${c.bg.length} in background` : c.turns ? "Idle" : "", stepsBody() + bgBody() + planBody() + pc + plans)}
    ${section("team", c.team.length ? (busy ? `${busy} working` : `${c.team.length} done`) : c.job ? "1 build job" : "None yet", team)}
    ${section("result", c.folder && f.length ? `${f.length} files` : "None", c.folder && f.length ? `<div class="col"><button class="li" data-act="open" data-id="changes">${ic("diff", 15, "mut")}<span class="grow">Review changes</span>${delta(total("+"), total("-"))}${ic("chev-r", 12, "mut")}</button>${f.map((x) => `<button class="li" data-act="gofile" data-id="${x.path}" style="min-height:27px" title="${x.path}"><span class="st ${x.st}" aria-label="${x.st === "A" ? "New" : "Edited"}">${x.st}</span><span class="mono grow tr sec2">${x.path.split("/").pop()}</span>${delta(count(x, "+"), count(x, "-"))}</button>`).join("")}<button class="li" data-act="view" data-id="docs/retries.md">${ic("document", 15, "mut")}<span class="grow">retries.md</span><span class="s12 mut">Document</span></button></div>` : `<span class="s12 mut">Files this chat writes appear here.</span>`)}
    ${section("setup", "", `<div>${led("cost", "dollar", "This chat", c.local ? "Free, local" : `$${c.cost.toFixed(2)}`, `<div class="kv"><span>Tokens</span><span>${k(c.tok)} tok</span></div><div class="kv"><span>Subagents</span><span>${k(c.team.length * 38000)} tok</span></div><div class="kv"><span>Replies</span><span>${c.turns}</span></div>`)}${c.local ? "" : led("plan", "gauge", "Plan limits", "51% used", `<div class="kv"><span>5 hours, resets 16:00</span><span>51%</span></div>${meter(51, 100, "", "5-hour limit used")}<div class="kv" style="padding-top:8px"><span>Week, resets Monday</span><span>38%</span></div>${meter(38, 100, "", "Weekly limit used")}`)}${led("env", "folder", "Environment", c.folder || "No folder", c.folder ? `<div class="mono">C:\\Code\\acme-shop</div><div class="row mono" style="padding-top:4px">${ic("branch", 13)}feat/payment-retry</div>` : "This chat runs without a folder.")}${led("rules", "document", "Rules", c.folder ? "2 files" : "None", c.folder ? `<div class="mono">CLAUDE.md</div><div class="mono">AGENTS.md</div>` : "Rules come from the chat's folder.")}${led("conn", "plug", "Connectors", "2 of 3 on", `<div class="kv"><span>GitHub</span><span>on</span></div><div class="kv"><span>Figma</span><span>on</span></div><div class="kv"><span>Render</span><span>off</span></div>`)}</div>`)}
  </div></div>`;
}

/* ---------- Changes ---------- */
function changes() {
  const seg = `<div class="segm" role="group" aria-label="What to show"><button data-act="cview" data-id="work" aria-pressed="${R.view === "work"}">Uncommitted</button><button data-act="cview" data-id="hist" aria-pressed="${R.view === "hist"}">History</button></div>`;
  if (R.view === "hist") return `<div class="sub">${seg}</div><div class="scr" data-scroll="hist">${COMMITS.map(([h, t, w, fs]) => `<button class="commit" data-act="commit" data-id="${h}" aria-expanded="${R.commit === h}"><i></i><span class="tr">${t}</span><span class="s12 mut">${w}</span><span></span><span class="mono mut">${h}</span></button>${R.commit === h ? `<div style="padding:2px 16px 10px 40px">${fs.map((x) => `<button class="li" data-act="view" data-id="${x}"><span class="st M">M</span><span class="mono tr">${x}</span></button>`).join("")}</div>` : ""}`).join("")}</div>`;
  const all = hunks().filter((h) => h.state !== "rejected"), done = all.filter((h) => h.state).length;
  if (!all.length) return `<div class="sub">${seg}</div>${empty("check", "No changes left", "Every change was accepted into the tree or rejected.")}`;
  return `<div class="sub">${seg}<span class="grow"></span><span class="s12 mut wide">${done} of ${all.length} reviewed</span><button class="btn" data-act="acceptall" ${done === all.length ? "disabled" : ""}>Accept all</button></div>
  <div class="scr" data-scroll="changes">${R.changes.map((f, fi) => {
    const hs = f.hunks.map((h, hi) => ({ h, hi })).filter((x) => x.h.state !== "rejected");
    if (!hs.length) return "";
    const ok = hs.every((x) => x.h.state);
    return `<div data-file="${f.path}"><div class="fh"><button data-act="ftoggle" data-id="${fi}" aria-expanded="${!!f.open}">${ic("chev-r", 12, "chev")}<span class="st ${f.st}">${f.st}</span><span class="mono tr grow" title="${f.path}">${f.path}</span>${ok ? `<span class="row s11 ok" style="gap:3px">${ic("check", 12)}Reviewed</span>` : ""}${delta(count(f, "+"), count(f, "-"))}</button>${btn("view", "file", "Open the file", `data-id="${f.path}"`)}</div>
    ${f.open ? hs.map(({ h, hi }) => {
      let no = h.at, old = h.at;
      return `<div class="hh"><span class="grow">Line ${h.at}</span>${h.state ? `<span class="row ok s11" style="gap:3px">${ic("check", 12)}Accepted</span>` : `<button class="btn gh dan" data-act="reject" data-id="${fi}.${hi}">Reject</button><button class="btn" data-act="accept" data-id="${fi}.${hi}">Accept</button>`}</div>${h.lines.map(([s, t], li) => {
        const n = s === "-" ? old++ : (s === " " && old++, no++), id = `${fi}.${hi}.${li}`, cs = R.comments.filter((c) => c.at === id);
        return `<div class="dl ${s === "+" ? "p" : s === "-" ? "m" : ""}"><span>${n}</span><span class="${s === "+" ? "ok" : "bad"}">${s === "-" ? "−" : s}</span><code>${paint(t) || " "}</code><button class="add" data-act="comment" data-id="${id}" aria-label="Comment on line ${n}">${ic("plus", 12)}</button></div>${cs.map((c) => `<div class="cm row"><span class="grow">${esc(c.text)}</span>${btn("uncomment", "x", "Delete comment", `data-id="${c.n}"`)}</div>`).join("")}${R.editing === id ? `<div class="cm"><textarea id="cmt" data-key="cmt" aria-label="Comment for the agent" placeholder="What should change here?"></textarea><div class="row" style="justify-content:flex-end;padding-top:6px"><button class="btn gh" data-act="cancelcomment">Cancel</button><button class="btn" data-act="addcomment" data-id="${id}" data-line="${f.path}:${n}">Add comment</button></div></div>` : ""}`;
      }).join("")}`;
    }).join("") : ""}</div>`;
  }).join("")}</div>${R.comments.length ? `<div class="foot"><span class="grow s12">${R.comments.length} comment${R.comments.length > 1 ? "s" : ""} for the agent</span><button class="btn pri" data-act="sendcomments">Add to message</button></div>` : ""}`;
}

/* ---------- Files ---------- */
function tree() {
  const q = R.filter.toLowerCase(), ch = Object.fromEntries(files().map((f) => [f.path, f.st]));
  const list = Object.keys(FILES).filter((p) => (!q || p.toLowerCase().includes(q)) && (R.only === "all" || ch[p])).sort((a, b) => (b.includes("/") - a.includes("/")) || a.localeCompare(b));
  let out = "", seen = new Set();
  for (const p of list) {
    const parts = p.split("/"); let shown = true, path = "";
    parts.slice(0, -1).forEach((d, i) => {
      path = path ? `${path}/${d}` : d;
      const open = q || R.only !== "all" || R.folders[path];
      if (shown && !seen.has(path)) { seen.add(path); out += `<button class="tn" data-act="folder" data-id="${path}" aria-expanded="${!!open}" style="padding-left:${10 + i * 14}px">${ic("chev-r", 11, "chev")}${ic("folder", 14)}<span class="tr">${d}</span></button>`; }
      if (!open) shown = false;
    });
    if (shown) out += `<button class="tn" data-act="view" data-id="${p}" aria-current="${R.file === p}" style="padding-left:${28 + (parts.length - 1) * 14 - 10}px">${ic("file", 13)}<span class="tr grow">${parts.at(-1)}</span>${ch[p] ? `<span class="st ${ch[p]}" title="${ch[p] === "A" ? "New" : "Edited"}">${ch[p]}</span>` : ""}</button>`;
  }
  return out || `<div class="s12 mut" style="padding:12px 14px">No file matches.</div>`;
}
function filesTool() {
  const f = R.file, changed = files().some((x) => x.path === f);
  return `<div class="fs ${R.showFile ? "f" : ""}"><div class="tree"><div class="sub" style="padding:8px"><input class="field grow" data-key="filter" data-in="filter" placeholder="Filter files" aria-label="Filter files" value="${esc(R.filter)}">${btn("only", "diff", "Only changed files", `aria-pressed="${R.only !== "all"}"`)}</div><div class="scr" data-scroll="tree" style="padding:6px 0">${tree()}</div></div>
  <div class="view col" style="min-height:0">${f ? `<div class="dt" role="group" aria-label="Open files">${R.files.map((x) => `<div class="${x === f ? "on" : ""}"><button data-act="view" data-id="${x}" aria-current="${x === f}" title="${x}">${x.split("/").pop()}</button><button class="x" data-act="closefile" data-id="${x}" aria-label="Close ${x.split("/").pop()}">${ic("x", 10)}</button></div>`).join("")}</div>
  <div class="sub" style="padding:6px 10px"><button class="btn gh back" data-act="filesback">${ic("arrow-left", 14)}Files</button><span class="mono mut tr grow" title="${f}">${f}</span>${changed ? `<button class="btn gh" data-act="gofile" data-id="${f}">Show changes</button>` : ""}${btn("copy", "copy", "Copy the file")}</div>
  <div class="scr" data-scroll="file:${f}" style="padding:8px 0">${FILES[f].replace(/\n$/, "").split("\n").map((l, i) => `<div class="dl"><span>${i + 1}</span><span></span><code>${paint(l) || " "}</code></div>`).join("")}</div>` : empty("file", "No file open", "Pick a file on the left.")}</div></div>`;
}

/* ---------- Terminal ---------- */
function terminal() {
  const t = term();
  if (!t) return empty("terminal", "No terminal open", "Each one is a shell in this chat's folder.", `<button class="btn" data-act="newterm">New terminal</button>`);
  return `<div class="dt" role="group" aria-label="Open terminals">${R.terms.map((x) => `<div class="${x.id === R.term ? "on" : ""}"><button data-act="term" data-id="${x.id}" class="row" aria-current="${x.id === R.term}">${x.run ? `<span class="dot live" role="img" aria-label="Running"></span>` : ""}PowerShell ${x.id}</button><button class="x" data-act="closeterm" data-id="${x.id}" aria-label="Close PowerShell ${x.id}">${ic("x", 10)}</button></div>`).join("")}<button data-act="newterm" aria-label="New terminal" title="New terminal">${ic("plus", 13)}</button></div>
  ${R.ran ? `<div style="padding:8px 16px;border-bottom:1px solid var(--line)"><div class="s11 mut" style="padding-bottom:4px">The agent ran</div>${["npm test", "git status"].map((c) => `<div class="row"><span class="mono grow tr">${c}</span><button class="btn gh" data-act="typecmd" data-id="${c}">Type</button><button class="btn gh" data-act="runcmd" data-id="${c}">Run</button></div>`).join("")}</div>` : ""}
  <div class="scr" data-scroll="term${t.id}" data-stick="1"><div class="out" aria-live="polite">${esc(t.out)}</div></div>
  <div class="prompt"><span class="mono mut">PS&gt;</span><input data-key="cmd" data-in="cmd" aria-label="Command" placeholder="${t.run ? "Running" : "Type a command and press Enter"}" value="${esc(R.cmd)}" ${t.run ? "disabled" : ""} autocomplete="off" spellcheck="false">${t.run ? `<button class="btn dan" data-act="stop">${ic("stop", 12)}Stop</button>` : ""}</div>`;
}
const CMD = {
  help: ["dir, git status, npm test, npm run dev, cls"], dir: ["docs  src  tests  package.json"],
  "npm test": ["> vitest run", "  ✓ tests/retry.test.ts (3)", "  ✓ tests/backoff.test.ts (2)", "", "  5 passed in 0.8 s"],
  "npm run dev": ["> vite", "  Local: http://localhost:5173/", "  Ready. Press Stop to end it."],
};
function runCmd(raw) {
  const t = term(), c = raw.trim(); R.cmd = "";
  if (!c) return render();
  if (c === "cls" || c === "clear") { t.out = ""; return render(); }
  t.out += `PS> ${c}\n`;
  const lines = c === "git status" ? files().map((f) => `  ${f.st === "A" ? "new file" : "modified"}: ${f.path}`) : CMD[c];
  if (!lines) { t.out += `Not in this mockup: ${c}. Type help for the sample commands.\n`; return render(); }
  if (!c.startsWith("npm")) { t.out += lines.join("\n") + "\n"; return render(); }
  let i = 0;
  if (c === "npm test") tried("term");
  t.run = setInterval(() => { if (i < lines.length) t.out += lines[i++] + "\n"; else if (c !== "npm run dev") { clearInterval(t.run); t.run = null; } liveRender(); }, 380);
  render();
}

/* ---------- Browser ---------- */
const WEB = {
  "/": `<section><h3 data-el="h1 Shop">Everything for your desk</h3><p data-el="p.intro">Lamps, stands and cables that ship today.</p><p style="padding-top:14px"><a class="b" data-go="/checkout" data-el="a.button Buy the lamp" style="color:#fff">Buy the lamp, $48</a></p></section>`,
  "/orders": `<section><h3 data-el="h1 Orders">Orders</h3>${[["#1042", "$48.00", "Paid"], ["#1041", "$112.00", "Retrying, attempt 2 of 5"], ["#1040", "$19.00", "Paid"]].map(([a, b, c]) => `<div class="ord" data-el="li.order ${a}"><span>${a}</span><span>${b}</span><span class="${c[0] === "R" ? "tag" : ""}">${c}</span></div>`).join("")}</section>`,
  "/checkout": `<section><h3 data-el="h1 Checkout">Checkout</h3><p data-el="p.total">Desk lamp, $48.00</p><p style="padding-top:14px"><a class="b" data-go="/orders" data-el="button Pay $48.00" style="color:#fff">Pay $48.00</a></p></section>`,
};
function browser() {
  const p = page();
  if (!p) return empty("globe", "No page open", "Your chat's agent can use the same pages.", `<button class="btn" data-act="newpage">Open a page</button>`);
  const at = p.hist[p.at];
  return `<div class="dt" role="group" aria-label="Open pages">${R.pages.map((x) => `<div class="${x.id === R.page ? "on" : ""}"><button data-act="page" data-id="${x.id}" aria-current="${x.id === R.page}">${{ "/": "Shop", "/orders": "Orders", "/checkout": "Checkout" }[x.hist[x.at]] || "Not found"}</button><button class="x" data-act="closepage" data-id="${x.id}" aria-label="Close the page">${ic("x", 10)}</button></div>`).join("")}<button data-act="newpage" aria-label="New page" title="New page">${ic("plus", 13)}</button></div>
  <div class="sub" style="padding:6px 8px;gap:2px">${btn("wback", "arrow-left", "Back", p.at ? "" : "disabled")}${btn("wfwd", "arrow-right", "Forward", p.at < p.hist.length - 1 ? "" : "disabled")}${btn("wreload", "refresh", "Reload")}<input class="field mono grow" data-key="addr" aria-label="Address" value="localhost:5173${esc(at)}" spellcheck="false" style="margin:0 4px">${btn("pick", "pointer", "Pick an element for the chat", `aria-pressed="${R.pick}"`)}${btn("device", { "": "monitor", t: "tablet", p: "phone" }[R.dev], "Page size")}${btn("console", "code", "Console", `aria-pressed="${R.console}"`)}</div>
  ${R.pick ? `<div class="sub s12" style="padding:6px 16px"><span class="grow">Click a part of the page to add it to your message.</span><button class="btn gh" data-act="pick">Cancel</button></div>` : ""}
  <div class="stage ${R.pick ? "pick" : ""}" data-scroll="web"><div class="web ${R.dev}"><header><b>Acme Shop</b><a data-go="/">Shop</a><a data-go="/orders">Orders</a></header>${WEB[at] || `<section><h3>404</h3><p>No page at ${esc(at)}. Try /, /orders or /checkout.</p></section>`}</div></div>
  ${R.console ? `<div class="out" style="border-top:1px solid var(--line);flex:none;max-height:130px;overflow:auto"><span class="mut">[vite] connected.</span>\n<span class="warn">Warning: order #1041 is retrying (attempt 2 of 5)</span></div>` : ""}`;
}

/* ---------- panel frame ---------- */
const BODY = { overview, changes, files: filesTool, terminal, browser };
const META = { overview: () => "", changes: () => (cur().folder && files().length ? delta(total("+"), total("-")) : ""), files: () => (cur().folder ? `<span class="mono mut">${cur().folder}</span>` : ""), terminal: () => "", browser: () => "" };
const ACTS = { overview: () => btn("customize", "settings", "Choose what Overview shows"), changes: () => "", files: () => "", terminal: () => btn("ran", "robot", "The agent ran", `aria-pressed="${R.ran}"`) + btn("cls", "trash", "Clear screen"), browser: () => "" };
function header(tool, slot) {
  const top = slot === "A", tabs = S.layout === "tabs" && top;
  const name = tabs ? "" : `<button class="title" data-act="titlemenu" data-id="${slot}" aria-haspopup="menu" title="Show another tool here">${TOOLS[tool].label}${ic("chev-d", 12)}</button>`;
  const frame = top ? (tabs ? "" : frameBtns()) : btn("swap", "chev-u", "Move to the top half") + btn("closebelow", "x", "Close this half");
  return `${name}<span class="grow tr" style="padding-left:4px">${META[tool]()}</span>${ACTS[tool]()}${frame}`;
}
const frameBtns = () => `${S.below ? "" : `<span class="turn">${btn("splitmenu", "panel", "Show a second tool below", 'aria-haspopup="menu"')}</span>`}${btn("full", S.full ? "minimize" : "maximize", S.full ? "Back to the side (Esc)" : "Fill the window")}`;
const noFolder = (t) => empty(TOOLS[t].icon, "This chat has no folder", `${TOOLS[t].label} works in a chat's folder.`, `<button class="btn" data-act="pickfolder">Choose a folder</button>`);
const state = (t) => ({ changes: cur().folder ? files().length : 0, live: t === "terminal" ? R.terms.some((x) => x.run) || (live() && /^Bash/.test(cur().steps.at(-1)?.[0])) : t === "overview" && (live() || cur().bg.length > 0) });
function badge(t) {
  const s = state(t);
  if (t === "changes" && s.changes) return `<span class="cnt">${s.changes}</span>`;
  return s.live ? `<span class="dot live"></span>` : "";
}
const words = (t) => { const s = state(t); return t === "changes" && s.changes ? `, ${s.changes} files changed` : t === "overview" ? `, context ${pct()}% used${live() ? ", working" : ""}${cur().bg.length ? `, ${cur().bg.length} in the background` : ""}` : s.live ? ", running" : ""; };
const toolIcon = (t) => (t === "overview" ? ring(pct()) : ic(TOOLS[t].icon, 18));

function set(id, html) {
  const el = typeof id === "string" ? $(id) : id;
  if (el._h === html) return;
  const a = document.activeElement, key = el.contains(a) ? a.dataset.key || null : null, sel = key && a.selectionStart !== undefined ? [a.selectionStart, a.selectionEnd, a.value] : null;
  const act = el.contains(a) && !key && a.dataset.act ? `[data-act="${a.dataset.act}"]${a.dataset.id !== undefined ? `[data-id="${CSS.escape(a.dataset.id)}"]` : ""}` : null;
  const sc = {}; el.querySelectorAll("[data-scroll]").forEach((x) => (sc[x.dataset.scroll] = x.scrollTop));
  el._h = html; el.innerHTML = html;
  el.querySelectorAll("[data-scroll]").forEach((x) => { x.scrollTop = x.dataset.stick ? 1e6 : sc[x.dataset.scroll] || 0; });
  if (key) { const n = $(`[data-key="${key}"]`, el); if (n) { if (key === "cmt" || key === "addr") n.value = sel[2]; n.focus({ preventScroll: true }); try { n.setSelectionRange(sel[0], sel[1]); } catch { /* not a text field */ } } }
  else if (act) $(act, el)?.focus({ preventScroll: true });
}
const logo = (f) => (S.theme === "light" ? f.replace("on-dark", "on-light") : f);

function width() {
  const app = $("#app"), key = S.below ? "split" : S.layout === "tabs" ? "tabs" : S.tool;
  const want = S.widths[key] || (key === "split" ? Math.max(TOOLS[S.tool].w, TOOLS[S.below].w) : key === "tabs" ? 600 : TOOLS[key].w);
  const rail = S.layout === "rail" ? 64 : 0;
  const max = R.narrow ? app.clientWidth - rail - 40 : app.clientWidth - 208 - rail - 380;
  return { key, w: clamp(want, 320, Math.max(320, max)), max: Math.max(320, max), rail };
}
function render() {
  const c = cur(), app = $("#app");
  document.documentElement.className = { charcoal: "dark charcoal", dark: "dark", light: "" }[S.theme];
  app.classList.toggle("small", S.small);
  R.narrow = app.clientWidth < 1100;
  const { w, rail } = width(), over = R.narrow && S.open;
  app.classList.toggle("over", R.narrow); app.classList.toggle("closed", !S.open); app.classList.toggle("full", S.full && S.open);
  app.style.setProperty("--rw", rail + "px"); app.style.setProperty("--pw", S.open && !R.narrow ? w + "px" : "0px"); app.style.setProperty("--pin", w + "px");
  $("#scrim").hidden = !over || S.full;
  $("#grip").setAttribute("aria-valuenow", w);

  set("#strip", `<b style="font-weight:600;color:var(--text)">Mockup</b><span class="mut">Sample data</span><label class="row">Context used<input type="range" id="used" min="0" max="100" data-in="used" aria-label="Context used in the open chat, percent" style="width:110px;accent-color:var(--text-secondary)"></label><span class="row">Theme<span class="segm">${["charcoal", "dark", "light"].map((v) => `<button data-act="theme" data-id="${v}" aria-pressed="${S.theme === v}">${v[0].toUpperCase() + v.slice(1)}</button>`).join("")}</span></span><button class="btn gh" data-act="small" aria-pressed="${S.small}">Narrow window</button><span class="grow"></span><button class="btn gh" data-act="reset">Start over</button><button class="btn" data-act="try" aria-expanded="${R.try}">What to try <span class="mono mut">${Object.keys(TRY).filter((t) => S.tried[t]).length}/${Object.keys(TRY).length}</span></button>`);
  set("#side", `<div class="name">Central</div><button class="nav" data-act="newchat" style="border:1px solid var(--line-strong)">${ic("plus", 15)}New chat</button><div style="height:8px"></div>${[["jobs", "Jobs"], ["roster", "Roster"], ["extensions", "Extensions"], ["usage", "Usage"]].map(([i, l]) => `<button class="nav" data-act="na">${ic(i)}${l}</button>`).join("")}<div class="cap">acme-shop</div>${Object.entries(CHATS).filter(([, x]) => x.folder).map(chatRow).join("")}<div class="cap">Chats</div>${Object.entries(CHATS).filter(([, x]) => !x.folder).map(chatRow).join("")}`);
  const closedTabs = S.layout === "tabs" && !S.open;
  set("#chatbar", `<span class="col grow"><b class="tr" style="font-size:14px;font-weight:600">${c.title}</b><span class="s11 mut tr">${c.folder ? `acme-shop / feat/payment-retry` : "No folder"}</span></span><span class="badge" style="height:28px;border-radius:8px"><img class="prov" src="../brand/providers/${logo(c.logo)}" alt="">${c.tool}</span>${closedTabs ? `<button class="btn" data-act="toggle" aria-label="Show side panel${words("overview")}${words("changes")}" title="Show side panel">${live() ? '<span class="dot live"></span>' : ""}${ring(pct(), 16)}<span class="mono">${pct()}%</span>${files().length && c.folder ? delta(total("+"), total("-")) : ""}${ic("panel", 14)}</button>` : ""}`);
  set("#log", `<div>${c.msgs.length ? c.msgs.map(([who, t]) => (who === "me" ? `<div class="me">${esc(t)}</div>` : `<div class="ai">${esc(t).replace(/\[\[(.+?)\]\]/g, (_, f) => `<button data-act="gofile" data-id="${f}" title="Show in the side panel">${f.split("/").pop()}</button>`)}</div>`)).join("") : `<div class="empty" style="padding-top:18vh"><b style="font-size:20px">What should we build?</b><span>acme-shop · feat/payment-retry</span></div>`}${live() ? `<div class="row mut s12" aria-live="polite"><span class="dot live"></span>Working <span class="mono">${clock(R.run.t)}</span></div>` : ""}</div>`);
  set("#comp", `${R.chips.length ? `<div class="chips">${R.chips.map((x, i) => `<span class="chip">${ic(x.icon, 13)}<span class="tr">${esc(x.text)}</span><button data-act="unchip" data-id="${i}" aria-label="Remove" style="border-radius:5px;padding:3px">${ic("x", 10)}</button></span>`).join("")}</div>` : ""}<textarea rows="2" data-key="draft" data-in="draft" aria-label="Message" placeholder="Message ${c.tool}">${esc(R.draft)}</textarea><div class="row"><span class="s12 mut">${c.model}</span><span class="grow"></span>${live() ? `<button class="btn dan" data-act="stopreply">${ic("stop", 12)}Stop</button>` : `<button class="btn pri" data-act="send" ${R.draft.trim() || R.chips.length ? "" : "disabled"}>${ic("send", 13)}Send</button>`}</div>`);

  set("#rail", S.layout === "rail" ? `<div class="top">${btn("toggle", "panel", S.open ? "Hide side panel (Ctrl+\\)" : "Show side panel (Ctrl+\\)", `aria-pressed="${S.open}"`)}</div>${ORDER.map((t) => `<button class="rb" data-act="tool" data-id="${t}" data-tool="${t}" aria-pressed="${!!visible(t)}" aria-label="${TOOLS[t].label}${words(t)}" title="${TOOLS[t].label}${words(t)} (${TOOLS[t].key})">${toolIcon(t)}<span>${TOOLS[t].label}</span>${badge(t)}</button>`).join("")}` : "");
  $("#rail").hidden = S.layout !== "rail";
  set("#tabsrow", S.layout === "tabs" ? `<div class="tabsrow"><div role="tablist" aria-label="Side panel tools" style="display:flex">${ORDER.map((t) => `<button class="tb" role="tab" data-act="tool" data-id="${t}" data-tool="${t}" aria-selected="${S.tool === t}" tabindex="${S.tool === t ? 0 : -1}" aria-label="${TOOLS[t].label}${words(t)}" title="${TOOLS[t].label} (${TOOLS[t].key})">${toolIcon(t).replace(/width="18" height="18"/, 'width="15" height="15"')}<span class="lb">${TOOLS[t].label}</span>${badge(t)}</button>`).join("")}</div><div class="end">${frameBtns()}${btn("toggle", "panel", "Hide side panel (Ctrl+\\)", 'aria-pressed="true"')}</div></div>` : "");
  $("#panes").classList.toggle("tabs", S.layout === "tabs");
  const B = $("#paneB"), A = $("#paneA");
  B.hidden = $("#hgrip").hidden = !S.below;
  A.style.flex = S.below ? `${S.split} 1 0` : ""; B.style.flex = S.below ? `${1 - S.split} 1 0` : "";
  for (const [el, t, slot] of [[A, S.tool, "A"], [B, S.below, "B"]]) if (t) {
    el.setAttribute("aria-label", TOOLS[t].label);
    $(".ph", el).hidden = S.layout === "tabs" && slot === "A" && !ACTS[t]();
    set($(".ph", el), header(t, slot)); set($(".pb", el), TOOLS[t].folder && !c.folder ? noFolder(t) : BODY[t]());
  }
  const g = S.open && S.tool !== "overview" && S.below !== "overview", d = c.plan.filter((x) => x[1] === 2).length;
  $("#glance").hidden = !g; if (!g) R.pop = null;
  if (R.pop === "bg" && !c.bg.length) R.pop = null;
  if (g) set("#glance", `${[["now", live() ? `<span class="dot live"></span><span class="tr">Working <span class="mono">${clock(R.run.t)}</span></span>` : `<span class="dot ${c.turns ? "done" : ""}"></span>${c.turns ? "Finished" : "Nothing sent"}`], c.bg.length ? ["bg", `<span class="dot live"></span>${c.bg.length} in background`] : null, c.plan.length ? ["plan", `Plan <span class="mono">${d}/${c.plan.length}</span>`] : null, ["context", `<span class="${tone(pct())}">Context <span class="mono">${pct()}%</span></span>`]].filter(Boolean).map(([id, h]) => `<button data-act="pop" data-id="${id}" aria-expanded="${R.pop === id}">${h}</button>`).join("")}<span class="grow"></span><button data-act="open" data-id="overview" title="Open Overview">${c.local ? "Free" : `<span class="mono">$${c.cost.toFixed(2)}</span>`}</button>${R.pop ? `<div class="pop" role="dialog" aria-label="${R.pop}">${{ now: stepsBody, bg: bgBody, plan: planBody, context: () => contextBody(true) }[R.pop]()}</div>` : ""}`);

  set("#layer", R.try ? `<div class="try" role="dialog" aria-label="What to try"><div class="row" style="padding-bottom:6px"><b class="grow">What to try</b>${btn("try", "x", "Close")}</div><ul>${Object.entries(TRY).map(([id, t]) => `<li class="${S.tried[id] ? "d" : ""}"><span class="tick ${S.tried[id] ? "d" : ""}">${S.tried[id] ? ic("check", 9) : ""}</span><span>${t}</span></li>`).join("")}</ul></div>` : "");
  $("#used").value = pct();
  save();
}
const chatRow = ([id, x]) => `<button class="nav" data-act="chat" data-id="${id}" aria-current="${R.chat === id}"><span class="tr grow">${x.title}</span>${R.run?.chat === id ? '<span class="dot live" role="img" aria-label="Working"></span>' : ""}</button>`;

// Live updates wait while a button is held: redrawing it mid-press would lose the click.
let held = false, waiting = false;
const liveRender = () => { if (held) waiting = true; else render(); };
document.addEventListener("pointerdown", () => { held = true; }, true);
for (const n of ["pointerup", "pointercancel"]) document.addEventListener(n, () => { held = false; setTimeout(() => { if (waiting) { waiting = false; render(); } }); }, true);

/* ---------- opening tools ---------- */
function show(t) { S.open = true; if (S.below !== t) S.tool = t; if (t === "overview") R.agent = R.task = null; }
function hide(t) {
  if (S.below === t) S.below = null;
  else if (S.below) { S.tool = S.below; S.below = null; }
  else { S.open = false; S.full = false; }
}
function below(t) {
  S.open = true; if (t === S.below) return;
  if (t === S.tool) S.tool = S.below || (t === "overview" ? "changes" : "overview");
  S.below = t; tried("split");
}
function goFile(p) {
  const f = R.changes.find((x) => x.path === p);
  if (!f) return view(p);
  R.view = "work"; f.open = true; show("changes"); render();
  $(`[data-file="${CSS.escape(p)}"]`)?.scrollIntoView({ block: "start" });
}
function view(p) { if (!FILES[p]) return; if (!R.files.includes(p)) R.files.push(p); R.file = p; R.showFile = true; p.split("/").slice(0, -1).reduce((a, d) => { const n = a ? `${a}/${d}` : d; R.folders[n] = 1; return n; }, ""); show("files"); render(); }

/* ---------- a reply ---------- */
const SCRIPT = [["Read", "src/ui/OrderRow.tsx"], ["Edit", "src/ui/OrderRow.tsx"], ["Bash", "npm test"], ["Bash", "npm run typecheck"]];
function send() {
  const c = cur(), text = [...R.chips.map((x) => x.text), R.draft.trim()].filter(Boolean).join("\n");
  if (!text || R.run || c.compacting) return;
  if (c.isNew) { c.isNew = false; c.title = (R.draft.trim() || "New chat").slice(0, 34); }
  c.msgs.push(["me", text]); c.was = 0;  R.draft = ""; R.chips = []; tried("send");
  if (c.folder && !c.plan.length) c.plan = [["Read the order row", 0], ["Mark retrying orders", 0], ["Run the checks", 0]];
  R.run = { chat: R.chat, t: 0, id: setInterval(tick, 1000) };
  render(); $("#log").scrollTop = 1e6;
}
function tick() {
  const r = R.run, c = CHATS[r.chat]; r.t++; c.used = Math.min(win(c), c.used + 1100); c.tok += 9000; if (!c.local) c.cost += 0.03;
  if (c.folder && r.t % 3 === 1) {
    const i = (r.t - 1) / 3;
    if (SCRIPT[i]) { c.steps.push(SCRIPT[i]); const n = c.plan.findIndex((s) => s[1] < 2); if (n >= 0) { if (c.plan[n][1]) { c.plan[n][1] = 2; if (c.plan[n + 1]) c.plan[n + 1][1] = 1; } else c.plan[n][1] = 1; } }
    if (i === 2 && !R.changes.includes(LATE)) R.changes.push(LATE);
  }
  if (r.t >= (c.folder ? 13 : 4)) return endReply(false);
  liveRender();
}
function endReply(stopped) {
  const r = R.run, c = CHATS[r.chat]; clearInterval(r.id); R.run = null; c.last = r.t; c.turns++;
  if (!stopped) { c.plan.forEach((s) => (s[1] = 2)); c.msgs.push(["ai", c.folder ? "Retrying orders now stand out in the list, in [[src/ui/OrderRow.tsx]]. The tests and the type check pass." : "Short answer: it spreads the retries out."]); }
  else { c.plan.forEach((s) => { if (s[1] === 1) s[1] = 0; }); c.msgs.push(["ai", "Stopped."]); }
  liveRender(); $("#log").scrollTop = 1e6;
}

/* ---------- menus, toast, dialog ---------- */
let menuEl = null, menuFrom = null;
function closeMenu(focus) { menuEl?.remove(); menuEl = null; if (focus) menuFrom?.focus(); }
function menu(at, items) {
  closeMenu(); menuFrom = at.nodeType ? at : document.activeElement;
  const b = at.nodeType ? at.getBoundingClientRect() : { left: at.x, bottom: at.y, right: at.x + 210 };
  menuEl = document.createElement("div"); menuEl.className = "menu"; menuEl.setAttribute("role", "menu");
  menuEl.innerHTML = items.map((x, i) => (x.head ? `<div class="h">${x.head}</div>` : `<button role="${x.on === undefined ? "menuitem" : "menuitemcheckbox"}" ${x.on === undefined ? "" : `aria-checked="${x.on}"`} data-i="${i}" ${x.off ? "disabled" : ""}>${x.on === undefined ? ic(x.icon, 14) : x.on ? ic("check", 14) : '<span style="width:14px"></span>'}${x.label}${x.key ? `<kbd>${x.key}</kbd>` : ""}</button>`)).join("");
  document.body.append(menuEl);
  menuEl.style.left = clamp(b.left, 8, innerWidth - menuEl.offsetWidth - 8) + "px"; menuEl.style.top = clamp(b.bottom + 4, 8, innerHeight - menuEl.offsetHeight - 8) + "px";
  menuEl.addEventListener("click", (e) => { const el = e.target.closest("[data-i]"); if (!el) return; e.stopPropagation(); closeMenu(true); items[el.dataset.i].do(); render(); });
  $("button:not(:disabled)", menuEl)?.focus();
}
let toastId;
function toast(text, label, fn) {
  const t = $("#toast"); clearTimeout(toastId); t.innerHTML = `<span>${text}</span>${label ? `<button class="btn">${label}</button>` : ""}`; t.hidden = false;
  if (label) $("button", t).onclick = () => { t.hidden = true; fn(); render(); };
  toastId = setTimeout(() => (t.hidden = true), label ? 7000 : 2800);
}
function ask(title, text, ok, fn) {
  const d = $("#dlg"); d.innerHTML = `<h2>${title}</h2><p class="sec2">${text}</p><div class="row" style="justify-content:flex-end;padding-top:16px"><button class="btn gh">Cancel</button><button class="btn pri">${ok}</button></div>`;
  const [no, yes] = d.querySelectorAll("button"); no.onclick = () => d.close(); yes.onclick = () => { d.close(); fn(); render(); }; d.showModal();
}
const pickTool = (slot) => ORDER.map((t) => ({ label: TOOLS[t].label, icon: TOOLS[t].icon, key: TOOLS[t].key, off: slot === "A" ? S.tool === t : S.below === t, do: () => { if (slot === "B") return below(t); if (S.below === t) { S.below = S.tool; } S.tool = t; } }));

/* ---------- actions ---------- */
const hunk = (id) => { const [f, h] = id.split(".").map(Number); return R.changes[f].hunks[h]; };
const go = (path) => { const p = page(); p.hist = p.hist.slice(0, p.at + 1).concat(path); p.at++; };
const ACT = {
  toggle: () => { S.open = !S.open; if (!S.open) S.full = false; },
  tool: (id) => (S.layout === "rail" && visible(id) ? hide(id) : S.layout === "tabs" && S.below === id ? (S.below = S.tool, S.tool = id) : show(id)),
  open: show, gofile: goFile, view, full: () => { S.full = !S.full; }, layout: (id) => { S.layout = id; if (id === "tabs") tried("tabs"); }, theme: (id) => { S.theme = id; }, small: () => { S.small = !S.small; }, try: () => { R.try = !R.try; },
  reset: () => { localStorage.removeItem(KEY); S = fresh(); save(); location.reload(); }, na: () => toast("Only the side panel works in this mockup."), pickfolder: () => toast("Opens the folder picker in Central."),
  titlemenu: (id, el) => menu(el, pickTool(id)), splitmenu: (_, el) => menu(el, [{ head: "Show below" }, ...pickTool("B").filter((x) => x.label !== TOOLS[S.tool].label)]),
  swap: () => { [S.tool, S.below] = [S.below, S.tool]; }, closebelow: () => { S.below = null; },
  customize: (_, el) => menu(el, [{ head: "Show in Overview" }, ...Object.entries(SECTIONS).map(([id, label]) => ({ label, on: !S.hidden[id], do: () => { S.hidden[id] = !S.hidden[id]; } }))]),
  fold: (id) => { S.folded[id] = !S.folded[id]; }, led: (id) => { S.led[id] = !S.led[id]; }, steps: () => { R.steps = !R.steps; }, agent: (id) => { R.agent = +id; }, agentback: () => { R.agent = null; R.task = null; }, task: (id) => { show("overview"); R.pop = null; R.task = id; },
  stoptask: (id) => { const c = cur(), t = c.bg.find((x) => x.id === id); t.stopping = true; setTimeout(() => { c.bg = c.bg.filter((x) => x !== t); if (R.task === id) R.task = null; liveRender(); }, 700); },
  load: () => { cur().unloaded = !cur().unloaded; },
  compact: () => { const c = cur(); c.compacting = true; setTimeout(() => { c.compacting = false; c.was = c.used; c.used = Math.max(22000, Math.round(c.used * 0.3)); liveRender(); }, 1200); },
  handoff: () => ask("Reset this chat with a handoff?", "The agent writes a short brief, then the chat continues with an empty context.", "Reset chat", () => { const c = cur(); c.used = c.local ? 2400 : 24000; c.was = 0; toast("Context reset. The handoff brief is loaded."); }),
  pop: (id) => { R.pop = R.pop === id ? null : id; tried("glance"); },
  cview: (id) => { R.view = id; }, commit: (id) => { R.commit = R.commit === id ? null : id; }, ftoggle: (id) => { R.changes[id].open = !R.changes[id].open; },
  accept: (id) => { hunk(id).state = "accepted"; }, acceptall: () => { const l = hunks().filter((h) => !h.state); l.forEach((h) => (h.state = "accepted")); toast(`${l.length} changes accepted.`, "Undo", () => l.forEach((h) => (h.state = null))); },
  reject: (id) => { const h = hunk(id); h.state = "rejected"; toast("Change taken out of the file.", "Undo", () => { h.state = null; tried("undo"); }); },
  comment: (id) => { R.editing = id; render(); $("#cmt")?.focus(); }, cancelcomment: () => { R.editing = null; },
  addcomment: (id, el) => { const text = $("#cmt").value.trim(); if (!text) return $("#cmt").focus(); R.comments.push({ n: Date.now(), at: id, line: el.dataset.line, text }); R.editing = null; }, uncomment: (id) => { R.comments = R.comments.filter((c) => c.n !== +id); },
  sendcomments: () => { R.chips.push(...R.comments.map((c) => ({ icon: "comment", text: `${c.line.split("/").pop()}: ${c.text}` }))); R.comments = []; tried("comment"); focusDraft(); },
  unchip: (id) => { R.chips.splice(+id, 1); },
  folder: (id) => { R.folders[id] = !R.folders[id]; }, only: () => { R.only = R.only === "all" ? "changed" : "all"; }, filesback: () => { R.showFile = false; }, copy: () => { navigator.clipboard?.writeText(FILES[R.file]).catch(() => {}); toast("File copied."); },
  closefile: (id) => { const i = R.files.indexOf(id); R.files.splice(i, 1); if (R.file === id) R.file = R.files[Math.max(0, i - 1)] || null; if (!R.file) R.showFile = false; },
  term: (id) => { R.term = +id; }, newterm: () => { const id = Math.max(0, ...R.terms.map((t) => t.id)) + 1; R.terms.push({ id, out: "PowerShell in C:\\Code\\acme-shop.\n", run: null }); R.term = id; }, closeterm: (id) => { const t = R.terms.find((x) => x.id === +id); clearInterval(t.run); R.terms = R.terms.filter((x) => x !== t); if (R.term === +id) R.term = R.terms.at(-1)?.id; },
  stop: () => { const t = term(); clearInterval(t.run); t.run = null; t.out += "^C\n"; }, ran: () => { R.ran = !R.ran; }, cls: () => { if (term()) term().out = ""; }, typecmd: (id) => { R.cmd = id; render(); $('[data-key="cmd"]')?.focus(); }, runcmd: (id) => { if (!term().run) runCmd(id); },
  page: (id) => { R.page = +id; }, newpage: () => { const id = Math.max(0, ...R.pages.map((p) => p.id)) + 1; R.pages.push({ id, hist: ["/"], at: 0 }); R.page = id; }, closepage: (id) => { R.pages = R.pages.filter((p) => p.id !== +id); if (R.page === +id) R.page = R.pages.at(-1)?.id; },
  wback: () => { page().at--; }, wfwd: () => { page().at++; }, wreload: () => toast("Page reloaded."), console: () => { R.console = !R.console; }, pick: () => { R.pick = !R.pick; },
  device: (_, el) => menu(el, [["", "Fill the panel", "monitor"], ["t", "Tablet, 768 px", "tablet"], ["p", "Phone, 390 px", "phone"]].map(([v, label]) => ({ label, on: R.dev === v, do: () => { R.dev = v; } }))),
  chat: (id) => { R.chat = id; R.agent = null; R.task = null; R.pop = null; }, newchat: () => { const id = Object.keys(CHATS).find((x) => CHATS[x].isNew) || `n${Date.now()}`; CHATS[id] ||= newChat(); R.chat = id; R.agent = null; R.task = null; R.pop = null; tried("chat"); focusDraft(); },
  send, stopreply: () => endReply(true),
};
const focusDraft = () => setTimeout(() => $('[data-key="draft"]').focus());

let justDragged = false;
document.addEventListener("click", (e) => {
  if (justDragged) { justDragged = false; return; }
  if (menuEl && !menuEl.contains(e.target)) closeMenu();
  const web = e.target.closest(".web");
  if (web) {
    const el = e.target.closest("[data-el]"), link = e.target.closest("[data-go]");
    if (R.pick) { if (el) { R.chips.push({ icon: "pointer", text: el.dataset.el }); R.pick = false; tried("pick"); focusDraft(); render(); } }
    else if (link) { go(link.dataset.go); render(); }
    return;
  }
  const el = e.target.closest("[data-act]");
  if (R.pop && !e.target.closest(".glance")) { R.pop = null; if (!el) render(); }
  if (!el || el.disabled) return;
  ACT[el.dataset.act]?.(el.dataset.id, el); render();
});
document.addEventListener("input", (e) => { const f = e.target.dataset.in; if (f === "used") { tried("card"); const c = cur(); c.used = Math.round((win(c) * e.target.value) / 100); c.was = 0; return render(); } if (f) { R[f] = e.target.value; render(); } });
document.addEventListener("contextmenu", (e) => {
  const el = e.target.closest("[data-tool]"); if (!el) return; e.preventDefault();
  const t = el.dataset.tool;
  menu({ x: e.clientX, y: e.clientY }, [{ label: "Show", icon: "panel", off: visible(t), do: () => show(t) }, { label: "Show below", icon: "layers", off: S.below === t, do: () => below(t) }, { label: "Fill the window", icon: "maximize", do: () => { show(t); S.full = true; } }, { label: "Hide", icon: "x", off: !visible(t), do: () => hide(t) }]);
});
document.addEventListener("keydown", (e) => {
  if (menuEl) {
    const all = [...menuEl.querySelectorAll("button:not(:disabled)")], i = all.indexOf(document.activeElement);
    if (e.key === "Escape") { closeMenu(true); return; }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); all[(i + (e.key === "ArrowDown" ? 1 : -1) + all.length) % all.length]?.focus(); }
    return;
  }
  if ($("#dlg").open) return;
  const key = e.target.dataset?.key;
  if (e.key === "Enter" && key === "draft" && !e.shiftKey) { e.preventDefault(); return send(); }
  if (e.key === "Enter" && key === "cmd") return runCmd(e.target.value);
  if (e.key === "Enter" && key === "addr") { const m = e.target.value.trim().replace(/^https?:\/\//, "").match(/^(?:localhost:5173)?(\/.*)?$/); if (!m) return toast("The mockup only opens localhost:5173."); go(m[1] || "/"); e.target.blur(); return render(); }
  if (e.key === "Escape") { if (R.pop) R.pop = null; else if (R.pick) R.pick = false; else if (R.editing) R.editing = null; else if (R.try) R.try = false; else if (S.full) S.full = false; else if (R.narrow && S.open) S.open = false; else return; return render(); }
  if (e.target.role === "tab" && /^Arrow(Left|Right)$/.test(e.key)) { e.preventDefault(); show(ORDER[(ORDER.indexOf(S.tool) + (e.key === "ArrowRight" ? 1 : -1) + 5) % 5]); render(); return $(`[role=tab][data-id="${S.tool}"]`).focus(); }
  if (e.ctrlKey && !e.altKey) {
    const t = e.shiftKey ? { KeyA: "overview", KeyD: "changes", KeyF: "files", KeyB: "browser" }[e.code] : e.code === "Backquote" ? "terminal" : null;
    if (t) { e.preventDefault(); ACT.tool(t); return render(); }
    if (!e.shiftKey && e.code === "Backslash") { e.preventDefault(); ACT.toggle(); render(); }
  }
});

// Pointing at a part, on the plot or in the list, dims the others and names it beside the total.
document.addEventListener("pointerover", (e) => {
  document.querySelectorAll(".ctx").forEach((box) => {
    const el = box.contains(e.target) ? e.target.closest("[data-part], [data-tip]") : null, id = el?.dataset.part, out = $(".ctip", box);
    box.querySelectorAll("[data-part]").forEach((x) => x.classList.toggle("dim", !!id && x.dataset.part !== id));
    out.textContent = el?.dataset.tip || out.dataset.rest;
  });
});

/* ---------- dragging: width, split, and a tool onto the panel ---------- */
function drag(el, move, reset, keys) {
  el.addEventListener("pointerdown", (e) => {
    e.preventDefault(); el.focus(); $("#app").classList.add("drag");
    const on = (ev) => { move(ev); render(); };
    const off = () => { for (const n of ["pointerup", "pointercancel"]) document.removeEventListener(n, off); document.removeEventListener("pointermove", on); $("#app").classList.remove("drag"); };
    // On the document, not the handle: dragging the panel shut hides the handle mid-drag.
    document.addEventListener("pointermove", on); for (const n of ["pointerup", "pointercancel"]) document.addEventListener(n, off);
  });
  el.addEventListener("dblclick", () => { reset(); render(); });
  el.addEventListener("keydown", (e) => { if (keys(e.key)) { e.preventDefault(); render(); } });
}
const setW = (w) => { const { key, max } = width(); S.widths[key] = clamp(Math.round(w), 320, max); tried("width"); };
drag($("#grip"), (e) => { const w = $("#app").getBoundingClientRect().right - width().rail - e.clientX; S.open = w > 200; if (S.open) setW(w); }, () => { delete S.widths[width().key]; },
  (key) => { const d = { ArrowLeft: 16, ArrowRight: -16 }[key]; if (d) setW(width().w + d); else if (key === "Home") delete S.widths[width().key]; else return false; return true; });
drag($("#hgrip"), (e) => { const b = $("#panes").getBoundingClientRect(); S.split = clamp((e.clientY - b.top) / b.height, 0.2, 0.8); }, () => { S.split = 0.55; },
  (key) => { const d = { ArrowUp: -0.04, ArrowDown: 0.04 }[key]; if (!d) return false; S.split = clamp(S.split + d, 0.2, 0.8); return true; });
document.addEventListener("pointerdown", (e) => {
  justDragged = false;
  const el = e.target.closest("[data-tool]"); if (!el || e.button) return;
  const t = el.dataset.tool, x = e.clientX, y = e.clientY; let ghost = null, zone = null;
  const on = (ev) => {
    if (!ghost) {
      if (Math.hypot(ev.clientX - x, ev.clientY - y) < 7) return;
      ghost = document.createElement("div"); ghost.className = "ghost"; ghost.innerHTML = ic(TOOLS[t].icon, 15) + TOOLS[t].label; document.body.append(ghost);
      if (!S.open) { S.open = true; render(); }
      $("#drop").hidden = false; document.body.style.userSelect = "none";
    }
    ghost.style.left = ev.clientX + 10 + "px"; ghost.style.top = ev.clientY + 10 + "px";
    const b = $("#panes").getBoundingClientRect(), inside = ev.clientX > b.left && ev.clientX < b.right && ev.clientY > b.top && ev.clientY < b.bottom;
    zone = inside ? (ev.clientY < b.top + b.height / 2 ? "a" : "b") : null;
    $("#drop").querySelectorAll("div").forEach((d) => d.classList.toggle("on", d.dataset.z === zone));
  };
  const off = () => {
    document.removeEventListener("pointermove", on); document.removeEventListener("pointerup", off); document.removeEventListener("pointercancel", off);
    if (!ghost) return;
    ghost.remove(); $("#drop").hidden = true; document.body.style.userSelect = ""; justDragged = true; setTimeout(() => (justDragged = false));
    if (zone === "b") below(t); else if (zone === "a") { if (S.below === t) S.below = S.tool; S.tool = t; }
    render();
  };
  document.addEventListener("pointermove", on); document.addEventListener("pointerup", off); document.addEventListener("pointercancel", off);
});
setInterval(() => { if (cur().bg.length && !R.run) liveRender(); }, 1000); // keeps the ages of background tasks current
new ResizeObserver(() => { const n = $("#app").clientWidth < 1100; if (n !== R.narrow || S.open) render(); }).observe($("#app"));
render();
