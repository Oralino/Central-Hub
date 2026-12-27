// Runs in the background on the phone: shows notifications, answers taps on them, and keeps the
// app's own files so it still opens (and says so) when the PC is off.
const CACHE = "phone-test-1";
// Kept from the first visit, so the app opens without the PC even if it was opened only once.
const FILES = [
  "/",
  "/app.css",
  "/tokens.css",
  "/app.mjs",
  "/screens.mjs",
  "/phone.mjs",
  "/icons.mjs",
  "/geist.woff2",
  "/geist-mono.woff2",
  "/newsreader.woff2",
  ...["claude-code", "antigravity", "strata", "codex-on-dark", "codex-on-light"].map((name) => `/providers/${name}.svg`),
];

self.addEventListener("install", (e) => {
  self.skipWaiting();
  // A file that fails to load must not stop the worker: notifications depend on it (seen in Chrome
  // on Android). The fetch handler keeps the missing one the next time it loads.
  e.waitUntil(caches.open(CACHE).then((cache) => Promise.allSettled(FILES.map((file) => cache.add(file)))));
});
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));

self.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== "GET" || url.origin !== location.origin || url.pathname.startsWith("/api/")) return;
  // The PC's version first, so the phone always matches it; the kept copy only when it is away.
  e.respondWith(
    (async () => {
      const cache = await caches.open(CACHE);
      try {
        const res = await fetch(e.request, { signal: AbortSignal.timeout(4000) });
        if (res.ok) await cache.put(e.request, res.clone());
        return res;
      } catch {
        return (await cache.match(e.request, { ignoreSearch: true })) ?? Response.error();
      }
    })(),
  );
});

self.addEventListener("push", (e) => {
  const m = e.data?.json() ?? { title: "Central", body: "" };
  e.waitUntil(
    Promise.all([
      self.registration.showNotification(m.title, {
        body: m.body,
        tag: m.tag,
        renotify: !!m.tag && !m.quiet,
        silent: !!m.quiet,
        icon: "/icon-256.png",
        data: { url: m.url },
        actions: m.actions ?? [],
      }),
      m.badge && self.navigator.setAppBadge ? self.navigator.setAppBadge(m.badge).catch(() => {}) : null,
    ]),
  );
});

self.addEventListener("notificationclick", (e) => {
  e.notification.close();
  if (e.action) {
    // Allow or Deny on the notification itself: answered without opening the app.
    e.waitUntil(
      fetch("/api/answer", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ answer: e.action }),
      }),
    );
    return;
  }
  const target = e.notification.data?.url ?? "/";
  e.waitUntil(
    (async () => {
      const [open] = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
      if (!open) return self.clients.openWindow(target);
      await open.focus();
      open.postMessage({ open: target });
    })(),
  );
});
