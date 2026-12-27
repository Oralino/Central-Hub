// Tauri IPC and event bridge for the phone web app (T-188). Installs window.__TAURI_INTERNALS__
// and __TAURI_EVENT_PLUGIN_INTERNALS__ so existing client.ts modules talk to the PC over HTTP and
// SSE. Pure logic is in createPhoneTransport so Node tests can run it without React or a browser.

export interface PasskeyProof {
  challenge: string;
  id: string;
  clientData: string;
  authData: string;
  signature: string;
}

export interface ConfirmChallenge {
  challenge: string;
  credentialId: string | null;
}

export interface ConfirmRequest {
  cmd: string;
  args: Record<string, unknown>;
  confirm?: ConfirmChallenge;
  setup?: boolean;
}

export type ConfirmHandler = (req: ConfirmRequest) => Promise<PasskeyProof | null>;

export interface EventSourceLike {
  onmessage: ((ev: { data: string }) => void) | null;
  onerror: ((ev: unknown) => void) | null;
  readyState: number;
  close(): void;
}

export interface TauriEventMessage {
  event: string;
  id: number;
  payload: unknown;
}

export type InvokeInput = Record<string, unknown> | number[] | ArrayBuffer | Uint8Array;

interface RawInput {
  raw: string;
  headers: Record<string, string>;
}

/** base64url without padding, in pieces: a photo is too long for one call. */
function toBase64(bytes: Uint8Array): string {
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function fromBase64(text: string): Uint8Array {
  return Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
}

export interface TauriInternals {
  invoke(cmd: string, args?: InvokeInput, options?: unknown): Promise<unknown>;
  transformCallback(callback?: (response: unknown) => void, once?: boolean): number;
  unregisterCallback(id: number): void;
  convertFileSrc(filePath: string, protocol?: string): string;
}

export interface TauriEventPluginInternals {
  unregisterListener(event: string, eventId: number): void;
}

export interface TransportOptions {
  fetchFn?: typeof fetch;
  createEventSource?: (url: string) => EventSourceLike;
  now?: () => number;
  setTimer?: (fn: () => void, ms: number) => ReturnType<typeof setTimeout>;
  clearTimer?: (id: ReturnType<typeof setTimeout>) => void;
  onGap?: () => void;
  onUnpaired?: () => void;
  onOnline?: (online: boolean) => void;
  silenceMs?: number;
  baseBackoffMs?: number;
  maxBackoffMs?: number;
}

export interface PhoneTransport {
  tauriInternals: TauriInternals;
  eventInternals: TauriEventPluginInternals;
  setConfirmHandler(handler: ConfirmHandler | null): void;
  connect(): void;
  disconnect(): void;
  handleMessage(raw: string): void;
  checkSilence(): void;
  onVisible(): void;
  getState(): { boot: string; lastId: number; online: boolean };
}

interface StoredCallback {
  fn: (response: unknown) => void;
  once: boolean;
}

interface EventListenerEntry {
  eventId: number;
  handlerId: number;
}

/** The error of a command whose confirmation the owner cancelled. */
export const NOT_CONFIRMED = "Not confirmed, nothing changed";

/** Command errors are strings on the desktop, so they are here too. */
const asText = (e: unknown) => (e instanceof Error ? e.message : e);

const DEFAULT_SILENCE_MS = 25_000;
const DEFAULT_BASE_BACKOFF_MS = 1_000;
const DEFAULT_MAX_BACKOFF_MS = 30_000;

/**
 * Builds the phone transport instance; called by installPhoneTransport in the browser and directly
 * by Node unit tests. Holds callbacks, local event listeners, invoke retry logic and SSE state.
 */
export function createPhoneTransport(options: TransportOptions = {}): PhoneTransport {
  const fetchFn = options.fetchFn ?? ((input, init) => globalThis.fetch(input, init));
  const createEventSource =
    options.createEventSource ?? ((url: string) => new EventSource(url) as unknown as EventSourceLike);
  const now = options.now ?? (() => Date.now());
  const setTimer = options.setTimer ?? ((fn, ms) => globalThis.setTimeout(fn, ms));
  const clearTimer = options.clearTimer ?? ((id) => globalThis.clearTimeout(id));
  const onGap = options.onGap ?? (() => {});
  const onUnpaired = options.onUnpaired ?? (() => {});
  const onOnline = options.onOnline ?? (() => {});
  const silenceMs = options.silenceMs ?? DEFAULT_SILENCE_MS;
  const baseBackoffMs = options.baseBackoffMs ?? DEFAULT_BASE_BACKOFF_MS;
  const maxBackoffMs = options.maxBackoffMs ?? DEFAULT_MAX_BACKOFF_MS;

  let nextCallbackId = 1;
  let nextEventId = 1;
  const callbacks = new Map<number, StoredCallback>();
  const listeners = new Map<string, EventListenerEntry[]>();
  let confirmHandler: ConfirmHandler | null = null;

  let boot = "";
  let lastId = 0;
  let online = false;
  let connected = false;
  let source: EventSourceLike | null = null;
  let heardOnCurrentSource = false;
  let lastHeard = 0;
  let backoffMs = baseBackoffMs;
  let reconnectTimer: ReturnType<typeof setTimeout> | null = null;

  function transformCallback(callback?: (response: unknown) => void, once = false): number {
    const id = nextCallbackId++;
    if (callback) callbacks.set(id, { fn: callback, once });
    return id;
  }

  function unregisterCallback(id: number): void {
    callbacks.delete(id);
  }

  function unregisterListener(event: string, eventId: number): void {
    const list = listeners.get(event);
    if (!list) return;
    const index = list.findIndex((entry) => entry.eventId === eventId);
    if (index === -1) return;
    const [removed] = list.splice(index, 1);
    if (list.length === 0) listeners.delete(event);
    callbacks.delete(removed.handlerId);
  }

  function dispatchEvent(name: string, payload: unknown): void {
    const list = listeners.get(name);
    if (!list || list.length === 0) return;
    // Copy before iterating so once() listeners can unregister themselves safely.
    for (const entry of [...list]) {
      const cb = callbacks.get(entry.handlerId);
      if (!cb) continue;
      if (cb.once) callbacks.delete(entry.handlerId);
      const message: TauriEventMessage = { event: name, id: entry.eventId, payload };
      cb.fn(message);
    }
  }

  /** Sends one command to POST /phone/api/invoke and handles 401, 428 confirmation and raw errors. */
  async function sendInvoke(
    cmd: string,
    args: Record<string, unknown>,
    raw: RawInput | null,
    proof?: PasskeyProof,
    didConfirm = false,
    didSetup = false,
  ): Promise<unknown> {
    const body = { cmd, args, ...raw, ...(proof ? { proof } : {}) };
    const res = await fetchFn("/phone/api/invoke", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      credentials: "same-origin",
      body: JSON.stringify(body),
    }).catch(() => {
      throw "Can't reach your PC, so nothing changed.";
    });
    const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;

    if (res.status === 200) return typeof data.raw === "string" ? fromBase64(data.raw).buffer : data.result;

    if (res.status === 401) {
      onUnpaired();
      throw "error" in data ? data.error : "This phone is no longer paired.";
    }

    if (res.status === 428) {
      if (!confirmHandler) {
        throw "Confirmation is required for this action.";
      }
      if (data.setup === true && !didSetup) {
        const setupProof = await confirmHandler({ cmd, args, setup: true }).catch((e) => {
          throw asText(e);
        });
        return sendInvoke(cmd, args, raw, setupProof ?? undefined, Boolean(setupProof), true);
      }
      const confirm = data.confirm as ConfirmChallenge | undefined;
      if (confirm && typeof confirm.challenge === "string" && !didConfirm) {
        const nextProof = await confirmHandler({ cmd, args, confirm }).catch((e) => {
          throw asText(e);
        });
        if (!nextProof) throw NOT_CONFIRMED;
        return sendInvoke(cmd, args, raw, nextProof, true, didSetup);
      }
    }

    if ("error" in data) throw data.error;
    throw `Request failed (${res.status})`;
  }

  async function invoke(cmd: string, input: InvokeInput = {}, options?: unknown): Promise<unknown> {
    // Tauri takes bytes as the whole input, with what they are in the headers (attachments).
    if (input instanceof ArrayBuffer || ArrayBuffer.isView(input) || Array.isArray(input)) {
      const bytes = ArrayBuffer.isView(input)
        ? new Uint8Array(input.buffer, input.byteOffset, input.byteLength)
        : new Uint8Array(input);
      const headers = Object.fromEntries(new Headers((options as { headers?: HeadersInit } | undefined)?.headers));
      return sendInvoke(cmd, {}, { raw: toBase64(bytes), headers });
    }
    const args = input;
    if (cmd === "plugin:event|listen") {
      const event = String(args.event ?? "");
      const handlerId = Number(args.handler);
      const eventId = nextEventId++;
      const list = listeners.get(event) ?? [];
      list.push({ eventId, handlerId });
      listeners.set(event, list);
      return eventId;
    }
    if (cmd === "plugin:event|unlisten") {
      unregisterListener(String(args.event ?? ""), Number(args.eventId));
      return null;
    }
    return sendInvoke(cmd, args, null);
  }

  function clearReconnect(): void {
    if (reconnectTimer !== null) {
      clearTimer(reconnectTimer);
      reconnectTimer = null;
    }
  }

  function setOnline(next: boolean): void {
    if (online === next) return;
    online = next;
    onOnline(next);
  }

  /** Processes one SSE JSON message: hello handshake, duplicate id filtering and event dispatch. */
  function handleMessage(raw: string): void {
    let msg: Record<string, unknown>;
    try {
      msg = JSON.parse(raw) as Record<string, unknown>;
    } catch {
      return;
    }
    if (!msg || typeof msg !== "object") return;
    lastHeard = now();
    heardOnCurrentSource = true;

    if (msg.type === "hello") {
      const nextBoot = typeof msg.boot === "string" ? msg.boot : "";
      const nextLast = typeof msg.lastId === "number" ? msg.lastId : 0;
      const gap = msg.gap === true;
      const restarted = boot !== "" && boot !== nextBoot;
      // Keep lastId on a normal same-boot reconnect so replayed missed events are not skipped.
      if (!boot || restarted || gap) lastId = nextLast;
      boot = nextBoot;
      backoffMs = baseBackoffMs;
      setOnline(true);
      if (gap) onGap();
      return;
    }

    const id = msg.id;
    const name = msg.name;
    if (typeof id !== "number" || typeof name !== "string") return;
    if (id <= lastId) return;
    lastId = id;
    dispatchEvent(name, msg.payload);
  }

  function connect(): void {
    connected = true;
    clearReconnect();
    source?.close();
    const url = `/phone/api/events?boot=${encodeURIComponent(boot)}&since=${lastId}`;
    const mine = createEventSource(url);
    source = mine;
    heardOnCurrentSource = false;
    lastHeard = now();

    mine.onmessage = (ev) => {
      if (mine !== source) return;
      handleMessage(ev.data);
    };
    mine.onerror = () => {
      if (mine !== source || !connected) return;
      mine.close();
      source = null;
      setOnline(false);
      const delay = backoffMs;
      backoffMs = Math.min(maxBackoffMs, backoffMs * 2);
      clearReconnect();
      reconnectTimer = setTimer(() => {
        reconnectTimer = null;
        if (connected) connect();
      }, delay);
    };
  }

  function disconnect(): void {
    connected = false;
    clearReconnect();
    source?.close();
    source = null;
    setOnline(false);
  }

  function onVisible(): void {
    if (!connected) return;
    backoffMs = baseBackoffMs;
    connect();
  }

  function checkSilence(): void {
    if (!connected) return;
    if (now() - lastHeard < silenceMs) return;
    if (!heardOnCurrentSource) setOnline(false);
    connect();
  }

  return {
    tauriInternals: {
      invoke,
      transformCallback,
      unregisterCallback,
      // The PC only sends files a viewer asked for with `file_serve`.
      convertFileSrc: (path) => `/phone/api/file?path=${toBase64(new TextEncoder().encode(path))}`,
    },
    eventInternals: {
      unregisterListener,
    },
    setConfirmHandler(handler) {
      confirmHandler = handler;
    },
    connect,
    disconnect,
    handleMessage,
    checkSilence,
    onVisible,
    getState: () => ({ boot, lastId, online }),
  };
}

let activeTransport: PhoneTransport | null = null;
let pendingConfirmHandler: ConfirmHandler | null = null;

/**
 * Installs the phone transport onto window globals and attaches visibility and silence timers.
 * Called once by src/phone/main.tsx before any client.ts module is dynamically imported.
 */
export function installPhoneTransport(options: TransportOptions = {}): PhoneTransport {
  const transport = createPhoneTransport({
    onGap: () => window.dispatchEvent(new Event("central-phone-reload")),
    ...options,
  });
  if (pendingConfirmHandler) transport.setConfirmHandler(pendingConfirmHandler);
  const win = window as unknown as {
    __TAURI_INTERNALS__: TauriInternals;
    __TAURI_EVENT_PLUGIN_INTERNALS__: TauriEventPluginInternals;
  };
  win.__TAURI_INTERNALS__ = transport.tauriInternals;
  win.__TAURI_EVENT_PLUGIN_INTERNALS__ = transport.eventInternals;

  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") transport.onVisible();
  });
  window.setInterval(() => {
    if (!document.hidden) transport.checkSilence();
  }, 5_000);

  activeTransport = transport;
  return transport;
}

/** Returns the installed browser transport, or null when running in dev preview without a PC. */
export function getPhoneTransport(): PhoneTransport | null {
  return activeTransport;
}

/** Registers the UI confirm handler (ConfirmSheet) for 428 passkey challenges. */
export function setConfirmHandler(handler: ConfirmHandler | null): void {
  pendingConfirmHandler = handler;
  activeTransport?.setConfirmHandler(handler);
}
