// Notifications on this phone (T-190): registers the background worker (public/phone-sw.js) and gives
// the PC this browser's push address. Used by main.tsx at start and by PhoneScreen's switches.
import { isAppleDevice, isInstalledApp } from "./passkey";
import { fromBase64Url, toBase64Url } from "./transport";

export interface PushState {
  /** The PC's signing key, which the browser subscribes with. */
  key: string;
  on: boolean;
  progress: boolean;
}

const KEY = "central-phone.push-key";
const WORKER = "/phone-sw.js";

/** Why this browser can't show notifications, in words; null when it can. */
export function pushProblem(): string | null {
  if ("serviceWorker" in navigator && "PushManager" in window && "Notification" in window)
    return Notification.permission === "denied"
      ? "Notifications are blocked for Central in this phone's settings."
      : null;
  return isAppleDevice() && !isInstalledApp()
    ? "Add Central to your home screen first, then open it from there."
    : "This browser doesn't support notifications.";
}

/** Starts the worker, and removes the one the phone test (T-187) left on this address. */
export async function startWorker(): Promise<void> {
  if (!("serviceWorker" in navigator)) return;
  for (const old of await navigator.serviceWorker.getRegistrations()) {
    const script = (old.active ?? old.waiting ?? old.installing)?.scriptURL;
    if (script && new URL(script).pathname !== WORKER) await old.unregister();
  }
  await navigator.serviceWorker.register(WORKER);
  navigator.serviceWorker.addEventListener("message", (e: MessageEvent<{ ask?: string; open?: string }>) => {
    if (e.data.ask === "app") e.ports[0]?.postMessage(isInstalledApp());
    if (e.data.open?.startsWith("#/")) window.location.hash = e.data.open;
  });
}

async function api<T>(path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/phone/api/${path}`, {
    method: body === undefined ? "GET" : "POST",
    headers: body === undefined ? {} : { "Content-Type": "application/json" },
    credentials: "same-origin",
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const data = (await res.json().catch(() => ({}))) as T & { error?: string };
  if (!res.ok) throw new Error(data.error ?? "Your PC didn't answer.");
  return data;
}

export const readPush = () => api<PushState>("push");

/** Asks for permission (call it from a tap) and turns notifications on, or changes `progress`. */
export async function turnOnPush(progress: boolean): Promise<void> {
  const problem = pushProblem();
  if (problem) throw new Error(problem);
  if ((await Notification.requestPermission()) !== "granted")
    throw new Error("Notifications weren't allowed, so nothing changed.");
  await subscribe((await readPush()).key, progress);
}

async function subscribe(key: string, progress: boolean): Promise<void> {
  const worker = await Promise.race([
    navigator.serviceWorker.register(WORKER).then(() => navigator.serviceWorker.ready),
    new Promise<never>((_, fail) =>
      window.setTimeout(() => fail(new Error("The app's background part didn't start. Try again.")), 15_000),
    ),
  ]);
  let sub = await worker.pushManager.getSubscription();
  // The key is remembered here: Firefox on Android doesn't give it back reliably (T-187).
  if (sub && localStorage.getItem(KEY) !== key) {
    await sub.unsubscribe();
    sub = null;
  }
  sub ??= await worker.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: fromBase64Url(key) });
  localStorage.setItem(KEY, key);
  const part = (name: PushEncryptionKeyName) => toBase64Url(sub.getKey(name) ?? new ArrayBuffer(0));
  await api("push", {
    subscription: { endpoint: sub.endpoint, p256dh: part("p256dh"), auth: part("auth"), progress },
  });
}

export async function turnOffPush(): Promise<void> {
  await api("push", { subscription: null });
  const worker = await navigator.serviceWorker.getRegistration();
  await (await worker?.pushManager.getSubscription())?.unsubscribe();
}

/** Browsers change a push address now and then: give the PC the current one at each start. */
export async function renewPush(): Promise<void> {
  if (pushProblem() || Notification.permission !== "granted") return;
  const state = await readPush();
  if (state.on) await subscribe(state.key, state.progress);
}

export const testPush = () => api("push/test", {});
