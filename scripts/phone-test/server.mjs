// Phone app mockup and phone test (T-187). Serves the screens in public/ with sample data, and a
// test page that checks what a home-screen app can do on a real phone: notifications, Face ID, live
// progress and catching up after a break. It never talks to Central, its chats or its settings.
// Listens on this PC only; `tailscale serve` puts it on the owner's private network (README.md).
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createVapidKeys, isPushService, sendPush } from "./push.mjs";

const PORT = Number(process.env.PHONE_TEST_PORT) || 4180;
const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "../..");
const RESULTS = path.join(here, "results.json");
const brand = path.join(root, "brain/design/brand");
const fonts = path.join(root, "node_modules");

const FILES = {
  "/": [path.join(here, "public/index.html"), "text/html; charset=utf-8"],
  "/app.css": [path.join(here, "public/app.css"), "text/css; charset=utf-8"],
  "/app.mjs": [path.join(here, "public/app.mjs"), "text/javascript; charset=utf-8"],
  "/screens.mjs": [path.join(here, "public/screens.mjs"), "text/javascript; charset=utf-8"],
  "/phone.mjs": [path.join(here, "public/phone.mjs"), "text/javascript; charset=utf-8"],
  "/sw.js": [path.join(here, "public/sw.js"), "text/javascript; charset=utf-8"],
  "/manifest.webmanifest": [path.join(here, "public/manifest.webmanifest"), "application/manifest+json"],
  "/tokens.css": [path.join(brand, "tokens.css"), "text/css; charset=utf-8"],
  "/icon-512.png": [path.join(root, "src-tauri/icons/icon.png"), "image/png"],
  "/icon-256.png": [path.join(root, "src-tauri/icons/128x128@2x.png"), "image/png"],
  "/geist.woff2": [path.join(fonts, "@fontsource-variable/geist/files/geist-latin-wght-normal.woff2"), "font/woff2"],
  "/geist-mono.woff2": [
    path.join(fonts, "@fontsource-variable/geist-mono/files/geist-mono-latin-wght-normal.woff2"),
    "font/woff2",
  ],
  "/newsreader.woff2": [
    path.join(fonts, "@fontsource/newsreader/files/newsreader-latin-400-normal.woff2"),
    "font/woff2",
  ],
};
for (const name of fs.readdirSync(path.join(brand, "providers")).filter((f) => f.endsWith(".svg")))
  FILES[`/providers/${name}`] = [path.join(brand, "providers", name), "image/svg+xml"];

/** Central's icon set as one module: name to the drawing inside the svg. */
function iconModule() {
  const dir = path.join(brand, "icons");
  const icons = Object.fromEntries(
    fs
      .readdirSync(dir)
      .filter((f) => f.endsWith(".svg"))
      .map((f) => [f.slice(0, -4), fs.readFileSync(path.join(dir, f), "utf8").replace(/^[\s\S]*?<svg[^>]*>|<\/svg>\s*$/g, "")]),
  );
  return `export default ${JSON.stringify(icons)};`;
}

// ---- Live events: a numbered stream the phone can rejoin with the last number it saw ----
const boot = crypto.randomUUID();
const events = [];
const clients = new Set();
let lastId = 0;
function publish(type, data) {
  const event = { id: ++lastId, type, data };
  events.push(event);
  if (events.length > 3000) events.shift();
  for (const res of clients) writeEvent(res, event);
}
const writeEvent = (res, e) => res.write(`id: ${e.id}\ndata: ${JSON.stringify(e)}\n\n`);
// A tick every 2 seconds, so the test can count what a phone missed while it was locked.
setInterval(() => publish("tick", { at: Date.now() }), 2000);

function openStream(res, url) {
  res.writeHead(200, { "Content-Type": "text/event-stream", "Cache-Control": "no-store", "X-Accel-Buffering": "no" });
  const since = url.searchParams.get("boot") === boot ? Number(url.searchParams.get("since")) || 0 : lastId;
  res.write(`data: ${JSON.stringify({ type: "hello", data: { boot, lastId, job } })}\n\n`);
  for (const e of events) if (e.id > since) writeEvent(res, e);
  clients.add(res);
  res.on("close", () => clients.delete(res));
}

const isPhoneId = (id) => typeof id === "string" && /^[\w-]{8,64}$/.test(id);

// ---- Notifications ----
const vapid = createVapidKeys(); // new on every start and never written to disk; the phone re-subscribes
const phones = new Map(); // phone id -> its newest subscription
async function pushAll(message, options) {
  const sent = [];
  for (const [id, sub] of phones) {
    try {
      const r = await sendPush(sub, message, vapid, options);
      if (r.status === 404 || r.status === 410) phones.delete(id);
      sent.push(r);
    } catch (e) {
      sent.push({ status: 0, detail: String(e.message ?? e) });
    }
  }
  for (const r of sent) if (r.status !== 201) console.log(`push: ${r.status} ${r.detail}`);
  publish("push-sent", { title: message.title, sent });
  return sent;
}
const PUSHES = {
  hello: { title: "Job finished", body: "Checkout redesign: 8 of 8 tasks merged.", tag: "hello", url: "/#/job", badge: 1 },
  approval: {
    title: "Claude Code wants to run a command",
    body: "npm install zod (in acme-shop)",
    tag: "approval",
    url: "/#/needs",
    badge: 2,
    actions: [
      { action: "allow", title: "Allow" },
      { action: "deny", title: "Deny" },
    ],
  },
};

// ---- A pretend job, so live progress has something to show ----
const TASKS = [
  "Read the checkout page",
  "Move the form into its own component",
  "Add the address fields",
  "Check the card number while typing",
  "Write the tests",
  "Fix the narrow layout",
  "Review the changes",
  "Merge into the job branch",
];
let job = { running: false, done: 0, total: TASKS.length, current: "" };
function startJob() {
  if (job.running) return;
  job = { running: true, done: 0, total: TASKS.length, current: TASKS[0] };
  const report = () => {
    publish("job", job);
    if (job.done % 2 === 0)
      void pushAll(
        {
          title: job.running ? `Job running: ${job.done} of ${job.total} tasks done` : "Job finished: 8 of 8 tasks done",
          body: job.running ? `Now: ${job.current}` : "Ready for your review.",
          tag: "job",
          quiet: job.running && job.done > 0,
          url: "/#/job",
        },
        { topic: "job" },
      );
  };
  report();
  const timer = setInterval(() => {
    const done = job.done + 1;
    job = { ...job, done, running: done < job.total, current: TASKS[done] ?? "" };
    if (!job.running) clearInterval(timer);
    report();
  }, 6000);
}

// ---- Face ID or fingerprint: a passkey made on the phone, whose signature is checked here ----
const passkeys = new Map(); // credential id -> public key
const challenges = new Map(); // challenge -> expiry
function newChallenge() {
  for (const [c, until] of challenges) if (until < Date.now()) challenges.delete(c);
  const challenge = crypto.randomBytes(32).toString("base64url");
  challenges.set(challenge, Date.now() + 120_000);
  return challenge;
}
function checkClientData(encoded, type, host) {
  const raw = Buffer.from(encoded, "base64url");
  const client = JSON.parse(raw);
  const until = challenges.get(client.challenge);
  challenges.delete(client.challenge); // each one works once
  if (!until || until < Date.now()) throw new Error("The request expired, try again");
  if (client.type !== type) throw new Error("Wrong kind of answer");
  if (new URL(client.origin).host !== host) throw new Error("Wrong address");
  return raw;
}
function verifyPasskey(body, host) {
  const key = passkeys.get(body.id);
  if (!key) throw new Error("This PC doesn't know the passkey, set it up again");
  const client = checkClientData(body.clientData, "webauthn.get", host);
  const authData = Buffer.from(body.authData, "base64url");
  const rp = crypto.createHash("sha256").update(host.split(":")[0]).digest();
  if (authData.length < 37 || !authData.subarray(0, 32).equals(rp)) throw new Error("Wrong address");
  if ((authData[32] & 0x05) !== 0x05) throw new Error("The phone didn't check that it was you");
  const signed = Buffer.concat([authData, crypto.createHash("sha256").update(client).digest()]);
  if (!crypto.verify("sha256", signed, key, Buffer.from(body.signature, "base64url"))) throw new Error("Wrong signature");
}

// ---- Results, one entry per phone, kept beside this file so the lead can read them ----
function saveResults(body) {
  let all = {};
  try {
    all = JSON.parse(fs.readFileSync(RESULTS, "utf8"));
  } catch {
    // First result, or an unreadable file: start again.
  }
  const text = (v) => String(v ?? "").slice(0, 300);
  if (!isPhoneId(body.phone)) throw new Error("Bad phone id");
  all[body.phone] = {
    at: new Date().toISOString(),
    browser: text(body.browser),
    results: Object.fromEntries(Object.entries(body.results ?? {}).slice(0, 30).map(([k, v]) => [text(k), text(v)])),
  };
  fs.writeFileSync(RESULTS, JSON.stringify(all, null, 2) + "\n");
}

const actions = {
  "/api/subscribe": ({ phone, subscription: s }) => {
    if (!isPhoneId(phone)) throw new Error("Bad phone id");
    if (!isPushService(s?.endpoint) || !s.keys?.p256dh || !s.keys?.auth) throw new Error("Not a phone subscription");
    if (!phones.has(phone) && phones.size >= 10) phones.delete(phones.keys().next().value);
    phones.set(phone, { endpoint: s.endpoint, keys: s.keys });
  },
  "/api/push": async ({ kind, delay }) => {
    if (!Object.hasOwn(PUSHES, kind)) throw new Error("Unknown notification");
    if (!phones.size) throw new Error("No phone has notifications on yet");
    await new Promise((done) => setTimeout(done, Math.min(Number(delay) || 0, 30) * 1000));
    return { sent: await pushAll(PUSHES[kind]) };
  },
  "/api/job": () => startJob(),
  "/api/answer": ({ answer }) => publish("answer", { answer: answer === "allow" ? "allow" : "deny" }),
  "/api/passkey/challenge": () => ({ challenge: newChallenge() }),
  "/api/passkey/register": (body, host) => {
    checkClientData(body.clientData, "webauthn.create", host);
    const key = crypto.createPublicKey({ key: Buffer.from(body.publicKey, "base64url"), format: "der", type: "spki" });
    passkeys.set(String(body.id), key);
  },
  "/api/passkey/verify": (body, host) => verifyPasskey(body, host),
  "/api/results": (body) => saveResults(body),
};

async function readJson(req) {
  let size = 0;
  const parts = [];
  for await (const part of req) {
    size += part.length;
    if (size > 64 * 1024) throw new Error("Too large");
    parts.push(part);
  }
  return JSON.parse(Buffer.concat(parts).toString() || "{}");
}

const send = (res, status, body) => {
  res.writeHead(status, { "Content-Type": "application/json", "Cache-Control": "no-store" });
  res.end(JSON.stringify(body));
};

const server = http.createServer(async (req, res) => {
  const host = req.headers.host ?? "";
  // Only this PC's own address and the owner's Tailscale name, so another website can't reach it
  // by pointing its own name here.
  if (!/^(localhost|127\.0\.0\.1)(:\d+)?$|^[\w.-]+\.ts\.net(:\d+)?$/.test(host)) return send(res, 403, { error: "Unknown address" });
  const url = new URL(req.url, "http://localhost");
  if (req.method === "GET") {
    if (url.pathname === "/api/state") return send(res, 200, { vapid: vapid.publicKey });
    if (url.pathname === "/api/events") return openStream(res, url);
    if (url.pathname === "/icons.mjs") {
      res.writeHead(200, { "Content-Type": "text/javascript; charset=utf-8", "Cache-Control": "no-cache" });
      return res.end(iconModule());
    }
    const file = Object.hasOwn(FILES, url.pathname) && FILES[url.pathname];
    if (!file) return send(res, 404, { error: "Not found" });
    try {
      const data = fs.readFileSync(file[0]);
      res.writeHead(200, { "Content-Type": file[1], "Cache-Control": "no-cache" });
      return res.end(data);
    } catch {
      return send(res, 500, { error: "File missing: run npm install first" });
    }
  }
  const action = req.method === "POST" && Object.hasOwn(actions, url.pathname) && actions[url.pathname];
  if (!action) return send(res, 404, { error: "Not found" });
  const from = req.headers["sec-fetch-site"];
  if ((from && from !== "same-origin") || !/^application\/json/.test(req.headers["content-type"] ?? ""))
    return send(res, 403, { error: "Only this app can do that" });
  try {
    send(res, 200, { ok: true, ...(await action(await readJson(req), host)) });
  } catch (e) {
    send(res, 400, { error: String(e.message ?? e) });
  }
});

server.on("error", (e) => {
  console.error(e.code === "EADDRINUSE" ? `Port ${PORT} is in use. Set PHONE_TEST_PORT to another one.` : e.message);
  process.exit(1);
});
server.listen(PORT, "127.0.0.1", () => {
  console.log(`Phone test: http://localhost:${PORT}`);
  console.log(`For your phone: tailscale serve ${PORT}   (see scripts/phone-test/README.md)`);
});
