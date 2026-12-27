// Runs in the background on the phone (T-190): shows notifications, answers their buttons, and keeps
// the page itself, so it opens and says so when the PC is off. Registered by src/phone/push.ts;
// messages come from src-tauri/src/phone/push.rs.
const CACHE = "central-phone-1";

self.addEventListener("install", (e) => {
  self.skipWaiting();
  // A file that fails to load must not stop the worker: notifications depend on it.
  e.waitUntil(caches.open(CACHE).then((cache) => cache.add("/")).catch(() => {}));
});

self.addEventListener("activate", (e) =>
  e.waitUntil(
    (async () => {
      for (const name of await caches.keys()) if (name !== CACHE) await caches.delete(name);
      await self.clients.claim();
    })(),
  ),
);

self.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== "GET" || url.origin !== location.origin || url.pathname.startsWith("/phone/api/")) return;
  // Built files have their content's hash in the name, so a kept one is always right.
  if (url.pathname.startsWith("/assets/")) return e.respondWith(kept(e.request));
  e.respondWith(fresh(e.request));
});

async function kept(request) {
  const cache = await caches.open(CACHE);
  const hit = await cache.match(request);
  if (hit) return hit;
  const res = await fetch(request);
  if (res.ok) await cache.put(request, res.clone());
  return res;
}

// The PC's version first, so the phone always matches it; the kept one only when the PC is away.
async function fresh(request) {
  const cache = await caches.open(CACHE);
  try {
    const res = await fetch(request, { signal: AbortSignal.timeout(5000) });
    if (res.ok) await cache.put(request, res.clone());
    return res;
  } catch {
    return (await cache.match(request, { ignoreSearch: true })) ?? Response.error();
  }
}

self.addEventListener("push", (e) => {
  let m = { title: "Central", body: "", tag: "central", open: "#/needs" };
  try {
    m = { ...m, ...e.data.json() };
  } catch {
    // An unreadable message still has to show something: phones require it.
  }
  e.waitUntil(
    self.registration.showNotification(m.title, {
      body: m.body,
      tag: m.tag || "central",
      renotify: !m.quiet,
      silent: !!m.quiet,
      icon: "/phone/icon-256.png",
      data: { open: m.open, approval: m.approval },
      actions: m.approval
        ? [
            { action: "allow", title: "Allow once" },
            { action: "deny", title: "Deny" },
          ]
        : [],
    }),
  );
});

self.addEventListener("notificationclick", (e) => {
  const { open, approval } = e.notification.data ?? {};
  e.notification.close();
  e.waitUntil(approval && e.action ? answer(approval, e.action) : show(open ?? "#/home"));
});

/** Allow or Deny on the notification: answered without opening the app, or said why it wasn't. */
async function answer(id, action) {
  const reply = action === "allow" ? { kind: "allowOnce" } : { kind: "deny", reason: null };
  let failed = "Can't reach your PC. Open Central to answer.";
  try {
    const res = await fetch("/phone/api/invoke", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ cmd: "answer_approval", args: { id, answer: reply } }),
    });
    if (res.ok) return;
    const { error } = await res.json();
    if (typeof error === "string") failed = error;
  } catch {
    // Said below.
  }
  await self.registration.showNotification("Your answer didn't go through", {
    body: failed,
    tag: `failed-${id}`,
    icon: "/phone/icon-256.png",
    data: { open: "#/needs" },
  });
}

/** Opens a screen: in the app when it is open somewhere, before any browser tab. */
async function show(hash) {
  const all = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
  const pages = all.filter((c) => new URL(c.url).origin === location.origin);
  const kinds = await Promise.all(pages.map(isApp));
  const page = pages.find((_, i) => kinds[i]);
  if (!page) {
    const opened = await self.clients.openWindow(`/${hash}`);
    if (opened || !pages.length) return;
  }
  const target = page ?? pages[0];
  target.postMessage({ open: hash });
  await target.focus().catch(() => {});
}

/** Asks a page whether it is the home-screen app; a sleeping one doesn't answer. */
function isApp(client) {
  return new Promise((done) => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = (m) => done(m.data === true);
    setTimeout(() => done(false), 300);
    client.postMessage({ ask: "app" }, [port2]);
  });
}
