// External session store for the phone web app (T-188), read via useSyncExternalStore.
// Tracks loading, unpaired, paired and online states, and wraps pair, unpair and session refresh.
import { useSyncExternalStore } from "react";
import { getPhoneTransport } from "./transport";

export type SessionStatus = "loading" | "unpaired" | "paired";

export interface ServerSession {
  paired: boolean;
  name?: string;
  confirm?: boolean;
  passkey?: boolean;
  version?: string;
}

export interface PhoneSession {
  status: SessionStatus;
  name: string;
  confirm: boolean;
  passkey: boolean;
  version: string;
  online: boolean;
  devPreview: boolean;
}

let state: PhoneSession = {
  status: "loading",
  name: "",
  confirm: true,
  passkey: false,
  version: "",
  online: false,
  devPreview: false,
};

const listeners = new Set<() => void>();

function update(next: PhoneSession): void {
  state = next;
  for (const listener of listeners) listener();
}

export function getSession(): PhoneSession {
  return state;
}

export function subscribeSession(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Subscribes a React component to the phone session store. */
export function useSession(): PhoneSession {
  return useSyncExternalStore(subscribeSession, getSession);
}

/** Applies a parsed GET /phone/api/session payload to the store. */
export function setSessionFromServer(data: ServerSession): void {
  if (!data.paired) {
    update({
      status: "unpaired",
      name: "",
      confirm: true,
      passkey: false,
      version: data.version ?? "",
      online: true,
      devPreview: false,
    });
    return;
  }
  update({
    status: "paired",
    name: data.name ?? "This phone",
    confirm: data.confirm ?? true,
    passkey: data.passkey ?? false,
    version: data.version ?? "",
    online: true,
    devPreview: false,
  });
}

/** Marks the phone unpaired (called on 401 from transport or after explicit unpair). */
export function setSessionUnpaired(): void {
  update({
    ...state,
    status: "unpaired",
    name: "",
    passkey: false,
    online: false,
  });
}

/** Updates whether the SSE connection to the PC is live. */
export function setSessionOnline(online: boolean): void {
  if (state.online === online) return;
  update({ ...state, online });
}

/** Puts the store in browser dev preview mode when `npm run dev` serves phone.html without a PC. */
export function setSessionDevPreview(paired: boolean): void {
  update({
    status: paired ? "paired" : "unpaired",
    name: paired ? "Dev preview" : "",
    confirm: true,
    passkey: false,
    version: "dev",
    online: true,
    devPreview: true,
  });
}

/** Re-reads GET /phone/api/session from the PC and updates the store. */
export async function refreshSession(): Promise<PhoneSession> {
  if (state.devPreview) return state;
  const res = await fetch("/phone/api/session", { credentials: "same-origin" });
  const data = (await res.json()) as ServerSession;
  setSessionFromServer(data);
  return state;
}

/** Pairs this phone with the 8-character code and device name, then connects the event stream. */
export async function pairPhone(code: string, name: string): Promise<void> {
  if (state.devPreview) {
    setSessionDevPreview(true);
    return;
  }
  const res = await fetch("/phone/api/pair", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    credentials: "same-origin",
    body: JSON.stringify({ code: code.trim().toUpperCase(), name: name.trim() }),
  });
  const data = (await res.json().catch(() => ({}))) as { error?: string };
  if (!res.ok) throw new Error(data.error ?? "Could not pair this phone.");
  await refreshSession();
  getPhoneTransport()?.connect();
}

/** Forgets this phone on the PC, clears its cookie and stops the event stream. */
export async function unpairPhone(): Promise<void> {
  if (state.devPreview) {
    setSessionDevPreview(false);
    return;
  }
  const res = await fetch("/phone/api/unpair", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    credentials: "same-origin",
    body: JSON.stringify({}),
  });
  if (!res.ok && res.status !== 401) {
    const data = (await res.json().catch(() => ({}))) as { error?: string };
    throw new Error(data.error ?? "Could not unpair this phone.");
  }
  getPhoneTransport()?.disconnect();
  setSessionUnpaired();
}
