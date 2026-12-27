// What the phone itself can do, used by app.mjs and the test page: the live connection to the PC,
// notifications, and Face ID or fingerprint through a passkey.
const b64 = (buf) =>
  btoa(String.fromCharCode(...new Uint8Array(buf)))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
const unb64 = (s) => Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));

export const isApple = /iPhone|iPad|iPod/.test(navigator.userAgent) || (/Mac/.test(navigator.userAgent) && navigator.maxTouchPoints > 1);
export const isAndroid = /Android/.test(navigator.userAgent);
export const isFirefox = /Firefox\//.test(navigator.userAgent);
export const isInstalled = () => matchMedia("(display-mode: standalone)").matches || navigator.standalone === true;
export const unlockName = isApple ? "Face ID" : isAndroid ? "fingerprint" : "Windows Hello";

/** Names this phone to the PC, so it holds one notification address and one set of results for it. */
export const phoneId = localStorage.getItem("phone-test.id") ?? crypto.randomUUID();
localStorage.setItem("phone-test.id", phoneId);

export async function post(path, body = {}) {
  const res = await fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error ?? "The PC didn't answer");
  return data;
}

// ---- Live connection. Every event has a number; after a break the phone asks for what it missed. ----
export const live = { online: null, last: 0, boot: "", job: null, away: null };
const listeners = new Set();
export const onLive = (fn) => listeners.add(fn);
const tell = (type, data) => listeners.forEach((fn) => fn(type, data));
let source;
let hiddenAt = 0;
let hiddenLast = 0;
let catchUp = null; // set while checking what arrived after a break
let lastHeard = 0;

export function connect() {
  source?.close();
  source = new EventSource(`/api/events?boot=${live.boot}&since=${live.last}`);
  const mine = source;
  source.onmessage = (m) => {
    if (mine !== source) return;
    const e = JSON.parse(m.data);
    lastHeard = Date.now();
    if (e.type === "hello") {
      const restarted = live.boot && live.boot !== e.data.boot;
      if (restarted || !live.boot) live.last = e.data.lastId;
      if (restarted) catchUp = null;
      live.boot = e.data.boot;
      live.job = e.data.job;
      live.online = true;
      if (catchUp) catchUp.until = e.data.lastId;
      tell("online", true);
      finishCatchUp();
      return;
    }
    if (e.id <= live.last) return;
    if (catchUp && e.id !== live.last + 1) catchUp.missing += e.id - live.last - 1;
    live.last = e.id;
    if (e.type === "job") live.job = e.data;
    tell(e.type, e.data);
    finishCatchUp();
  };
  source.onerror = () => {
    if (mine !== source) return;
    live.online = false;
    tell("online", false);
    if (source.readyState === EventSource.CLOSED) setTimeout(() => mine === source && connect(), 3000);
  };
}

function finishCatchUp() {
  if (!catchUp || catchUp.until === undefined || live.last < catchUp.until) return;
  live.away = {
    seconds: Math.round((catchUp.at - hiddenAt) / 1000),
    updates: live.last - hiddenLast,
    missing: catchUp.missing,
    took: Date.now() - catchUp.at,
  };
  catchUp = null;
  tell("away", live.away);
}

document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    hiddenAt = Date.now();
    hiddenLast = live.last;
  } else if (hiddenAt) {
    // A phone may freeze the connection without an error, so always open a new one.
    catchUp = { at: Date.now(), missing: 0 };
    connect();
  }
});
// The PC sends something every 2 seconds; a long silence means the connection is gone.
setInterval(() => {
  if (!document.hidden && live.online && Date.now() - lastHeard > 9000) {
    live.online = false;
    tell("online", false);
    connect();
  }
}, 3000);

// ---- Notifications ----
export const pushSupported = () => "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;

/** Asks for permission (must be called from a tap) and gives the PC this phone's address. */
export async function turnOnNotifications() {
  if (!pushSupported())
    throw new Error(isApple && !isInstalled() ? "Add the app to the home screen first" : "This browser has no notifications");
  if ((await Notification.requestPermission()) !== "granted") throw new Error("Notifications are blocked for this app");
  await subscribe();
}

/**
 * Subscribes again only when the PC has a new key, which it has after every restart of the test.
 * The key is remembered here instead of read back from the subscription: Firefox on Android didn't
 * match, so each reconnect made a new address and left the PC with a dead one. One call at a time.
 */
let subscribing = null;
export const subscribe = () => (subscribing ??= subscribeOnce().finally(() => (subscribing = null)));
async function subscribeOnce() {
  // Registering again is harmless when it already runs, and retries it when the first try failed.
  await navigator.serviceWorker.register("/sw.js");
  const registration = await Promise.race([
    navigator.serviceWorker.ready,
    new Promise((_, fail) => setTimeout(() => fail(new Error("The app's background part didn't start, try again")), 15_000)),
  ]);
  const { vapid } = await (await fetch("/api/state")).json();
  let sub = await registration.pushManager.getSubscription();
  if (sub && localStorage.getItem("phone-test.vapid") !== vapid) {
    await sub.unsubscribe();
    sub = null;
  }
  sub ??= await registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: unb64(vapid) });
  localStorage.setItem("phone-test.vapid", vapid);
  await post("/api/subscribe", { phone: phoneId, subscription: sub.toJSON() });
}

// ---- Face ID or fingerprint ----
const KEY = "phone-test.passkey";
export const hasPasskey = () => !!localStorage.getItem(KEY);

export async function setUpPasskey() {
  if (!window.PublicKeyCredential) throw new Error("This browser has no passkeys");
  const { challenge } = await post("/api/passkey/challenge");
  const cred = await navigator.credentials.create({
    publicKey: {
      challenge: unb64(challenge),
      rp: { name: "Central phone test" },
      user: { id: new TextEncoder().encode("phone-test"), name: "Central phone test", displayName: "Central phone test" },
      pubKeyCredParams: [
        { type: "public-key", alg: -7 },
        { type: "public-key", alg: -257 },
      ],
      authenticatorSelection: { authenticatorAttachment: "platform", residentKey: "preferred", userVerification: "required" },
    },
  });
  const publicKey = cred.response.getPublicKey?.();
  if (!publicKey) throw new Error("This phone can't share the passkey's public key");
  await post("/api/passkey/register", {
    id: cred.id,
    clientData: b64(cred.response.clientDataJSON),
    publicKey: b64(publicKey),
  });
  localStorage.setItem(KEY, cred.id);
}

/** Asks for Face ID or fingerprint; the PC checks the signature, not the page. */
export async function confirmWithPasskey() {
  const { challenge } = await post("/api/passkey/challenge");
  const cred = await navigator.credentials.get({
    publicKey: {
      challenge: unb64(challenge),
      allowCredentials: [{ type: "public-key", id: unb64(localStorage.getItem(KEY)) }],
      userVerification: "required",
    },
  });
  await post("/api/passkey/verify", {
    id: cred.id,
    clientData: b64(cred.response.clientDataJSON),
    authData: b64(cred.response.authenticatorData),
    signature: b64(cred.response.signature),
  });
}
